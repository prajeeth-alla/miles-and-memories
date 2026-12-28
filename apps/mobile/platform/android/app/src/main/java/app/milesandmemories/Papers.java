package app.milesandmemories;

import android.content.Context;
import android.database.Cursor;
import android.graphics.Bitmap;
import android.graphics.BitmapFactory;
import android.graphics.Color;
import android.graphics.ImageDecoder;
import android.graphics.Matrix;
import android.graphics.pdf.PdfRenderer;
import android.media.ExifInterface;
import android.net.Uri;
import android.os.Build;
import android.os.ParcelFileDescriptor;
import android.provider.OpenableColumns;
import android.util.Log;
import java.io.ByteArrayInputStream;
import java.io.ByteArrayOutputStream;
import java.io.File;
import java.io.FileOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.nio.ByteBuffer;
import java.nio.file.Files;
import java.util.UUID;

/** Takes chosen photos and documents into the app, and turns them into pixels. Android's own decoders do it, so the app needs none. */
final class Papers {
    private static final String TAG = "MilesAndMemories";
    private static final int LARGEST_DOCUMENT = 30 << 20;
    private static final int LARGEST_PHOTO = 100 << 20;
    private static final int PHOTO = 2048;
    private static final int SMALL = 800;

    private Papers() {}

    private static final class TooLarge extends IOException {}

    /**
     * Copies a chosen file into the app. Returns "id, name, kind, bytes, day" with tabs between them, or "!" and why not.
     *
     * <p>The new file has no place in it: a photo is made anew without what the camera wrote, and a document is encrypted.
     */
    static String take(Context context, Uri uri, boolean photo) {
        String id = UUID.randomUUID().toString();
        File directory = new File(context.getFilesDir(), photo ? "photos" : "documents");
        try {
            byte[] bytes = read(context, uri, photo ? LARGEST_PHOTO : LARGEST_DOCUMENT);
            if (photo) {
                String day = day(bytes);
                Bitmap large = decode(bytes, PHOTO);
                if (large == null) {
                    return "!type";
                }
                long size = write(large, new File(directory, id + ".jpg"), 85);
                write(scale(large, SMALL), new File(directory, id + ".small.jpg"), 80);
                return String.join("\t", id, "", "picture", Long.toString(size), day);
            }
            String kind = isPdf(bytes) ? "pdf" : isPicture(bytes) ? "picture" : null;
            if (kind == null) {
                return "!type";
            }
            if (kind.equals("pdf")) {
                try (PdfRenderer pdf = open(context.getCacheDir(), bytes)) {
                    // One that is damaged or has a password would only take up room.
                    if (pdf.getPageCount() == 0) {
                        return "!type";
                    }
                } catch (IOException | SecurityException error) {
                    return "!type";
                }
            }
            write(Vault.sealFile(bytes), new File(directory, id));
            return String.join("\t", id, name(context, uri), kind, Integer.toString(bytes.length), "");
        } catch (TooLarge error) {
            return "!large";
        } catch (Exception | OutOfMemoryError error) {
            Log.w(TAG, "can't take a file", error);
            return "!failed";
        }
    }

    /** Width, height and the number of pages, each in four bytes, and then the pixels. */
    static byte[] picture(File cache, String path, boolean sealed, int page, int limit) throws Exception {
        byte[] bytes = Files.readAllBytes(new File(path).toPath());
        if (sealed) {
            bytes = Vault.unsealFile(bytes);
        }
        int pages = 1;
        Bitmap bitmap;
        if (isPdf(bytes)) {
            try (PdfRenderer renderer = open(cache, bytes)) {
                pages = renderer.getPageCount();
                try (PdfRenderer.Page sheet = renderer.openPage(Math.max(0, Math.min(page, pages - 1)))) {
                    float scale = (float) limit / Math.max(sheet.getWidth(), sheet.getHeight());
                    int width = Math.max(1, Math.round(sheet.getWidth() * scale));
                    int height = Math.max(1, Math.round(sheet.getHeight() * scale));
                    bitmap = Bitmap.createBitmap(width, height, Bitmap.Config.ARGB_8888);
                    bitmap.eraseColor(Color.WHITE);
                    sheet.render(bitmap, null, null, PdfRenderer.Page.RENDER_MODE_FOR_DISPLAY);
                }
            }
        } else {
            bitmap = decode(bytes, limit);
        }
        if (bitmap == null) {
            throw new IOException("no picture");
        }
        ByteBuffer pixels = ByteBuffer.allocate(12 + bitmap.getWidth() * bitmap.getHeight() * 4);
        pixels.putInt(bitmap.getWidth()).putInt(bitmap.getHeight()).putInt(pages);
        bitmap.copyPixelsToBuffer(pixels);
        bitmap.recycle();
        return pixels.array();
    }

    /** The renderer needs a file. This one is deleted before it is read, so it can't stay behind. */
    private static PdfRenderer open(File cache, byte[] bytes) throws IOException {
        File file = File.createTempFile("page", null, cache);
        ParcelFileDescriptor descriptor;
        try {
            write(bytes, file);
            descriptor = ParcelFileDescriptor.open(file, ParcelFileDescriptor.MODE_READ_ONLY);
        } finally {
            Files.deleteIfExists(file.toPath());
        }
        try {
            return new PdfRenderer(descriptor);
        } catch (IOException | RuntimeException error) {
            descriptor.close();
            throw error;
        }
    }

    private static byte[] read(Context context, Uri uri, int most) throws IOException {
        ByteArrayOutputStream bytes = new ByteArrayOutputStream();
        try (InputStream in = context.getContentResolver().openInputStream(uri)) {
            if (in == null) {
                throw new IOException("nothing to read");
            }
            byte[] part = new byte[64 * 1024];
            for (int count; (count = in.read(part)) > 0; ) {
                bytes.write(part, 0, count);
                if (bytes.size() > most) {
                    throw new TooLarge();
                }
            }
        }
        return bytes.toByteArray();
    }

    private static String name(Context context, Uri uri) {
        String name = null;
        try (Cursor row = context.getContentResolver().query(uri, new String[] {OpenableColumns.DISPLAY_NAME}, null, null, null)) {
            if (row != null && row.moveToFirst()) {
                name = row.getString(0);
            }
        } catch (RuntimeException error) {
            Log.w(TAG, "a file has no name", error);
        }
        name = name == null ? "" : name.replaceAll("\\p{Cntrl}", " ").trim();
        return name.length() > 100 ? name.substring(0, name.offsetByCodePoints(0, name.codePointCount(0, 100))) : name;
    }

    private static boolean isPdf(byte[] bytes) {
        return bytes.length > 4 && bytes[0] == '%' && bytes[1] == 'P' && bytes[2] == 'D' && bytes[3] == 'F';
    }

    private static boolean isPicture(byte[] bytes) {
        return bounds(bytes).outWidth > 0;
    }

    private static BitmapFactory.Options bounds(byte[] bytes) {
        BitmapFactory.Options options = new BitmapFactory.Options();
        options.inJustDecodeBounds = true;
        BitmapFactory.decodeByteArray(bytes, 0, bytes.length, options);
        options.inJustDecodeBounds = false;
        return options;
    }

    /** Upright, and no larger than the limit. */
    private static Bitmap decode(byte[] bytes, int limit) throws IOException {
        if (Build.VERSION.SDK_INT >= 28) {
            if (!isPicture(bytes)) {
                return null;
            }
            return ImageDecoder.decodeBitmap(ImageDecoder.createSource(ByteBuffer.wrap(bytes)), (decoder, info, source) -> {
                int width = info.getSize().getWidth();
                int height = info.getSize().getHeight();
                float scale = Math.min(1, (float) limit / Math.max(width, height));
                decoder.setTargetSize(Math.max(1, Math.round(width * scale)), Math.max(1, Math.round(height * scale)));
                // Its pixels are read, which the graphics processor's own can't be.
                decoder.setAllocator(ImageDecoder.ALLOCATOR_SOFTWARE);
            });
        }
        BitmapFactory.Options options = bounds(bytes);
        options.inSampleSize = Math.max(1, Integer.highestOneBit(Math.max(options.outWidth, options.outHeight) / limit));
        Bitmap bitmap = BitmapFactory.decodeByteArray(bytes, 0, bytes.length, options);
        int turn = bitmap == null ? 0 : turn(bytes);
        if (turn != 0) {
            Matrix matrix = new Matrix();
            matrix.setRotate(turn);
            bitmap = Bitmap.createBitmap(bitmap, 0, 0, bitmap.getWidth(), bitmap.getHeight(), matrix, true);
        }
        return bitmap == null ? null : scale(bitmap, limit);
    }

    private static int turn(byte[] bytes) throws IOException {
        int orientation = new ExifInterface(new ByteArrayInputStream(bytes))
                .getAttributeInt(ExifInterface.TAG_ORIENTATION, ExifInterface.ORIENTATION_NORMAL);
        switch (orientation) {
            case ExifInterface.ORIENTATION_ROTATE_90:
                return 90;
            case ExifInterface.ORIENTATION_ROTATE_180:
                return 180;
            case ExifInterface.ORIENTATION_ROTATE_270:
                return 270;
            default:
                return 0;
        }
    }

    private static Bitmap scale(Bitmap bitmap, int limit) {
        float scale = (float) limit / Math.max(bitmap.getWidth(), bitmap.getHeight());
        if (scale >= 1) {
            return bitmap;
        }
        int width = Math.max(1, Math.round(bitmap.getWidth() * scale));
        int height = Math.max(1, Math.round(bitmap.getHeight() * scale));
        return Bitmap.createScaledBitmap(bitmap, width, height, true);
    }

    /** The day that the camera wrote into the photo, as 2027-02-28, or nothing. */
    private static String day(byte[] bytes) {
        try {
            String time = new ExifInterface(new ByteArrayInputStream(bytes)).getAttribute(ExifInterface.TAG_DATETIME_ORIGINAL);
            if (time != null && time.length() >= 10) {
                return time.substring(0, 10).replace(':', '-');
            }
        } catch (IOException | RuntimeException error) {
            Log.i(TAG, "a photo doesn't say when it was taken");
        }
        return "";
    }

    private static long write(Bitmap bitmap, File file, int quality) throws IOException {
        try (OutputStream out = new FileOutputStream(file)) {
            if (!bitmap.compress(Bitmap.CompressFormat.JPEG, quality, out)) {
                throw new IOException("can't write a photo");
            }
        }
        return file.length();
    }

    private static void write(byte[] bytes, File file) throws IOException {
        try (OutputStream out = new FileOutputStream(file)) {
            out.write(bytes);
        }
    }
}
