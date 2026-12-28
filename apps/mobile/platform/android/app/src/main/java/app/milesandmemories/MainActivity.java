package app.milesandmemories;

import android.app.KeyguardManager;
import android.app.NativeActivity;
import android.content.ActivityNotFoundException;
import android.content.ClipData;
import android.content.Intent;
import android.net.Uri;
import android.os.Build;
import android.os.Bundle;
import android.os.ParcelFileDescriptor;
import android.provider.CalendarContract;
import android.provider.MediaStore;
import android.provider.Settings;
import android.speech.RecognizerIntent;
import android.util.Log;
import android.view.WindowManager;
import java.util.ArrayList;
import java.util.List;

/** What Android tells only to Java: the answers of its file picker, its voice input and its question for the location. The rest of the app is Rust. */
public final class MainActivity extends NativeActivity {
    // The same numbers are in android.rs.
    private static final int SAVE = 1;
    private static final int OPEN = 2;
    private static final int FAILED = -1;
    // 3 is Locator.PERMISSION.
    private static final int LISTEN = 4;
    private static final int PHOTOS = 5;
    private static final int DOCUMENTS = 6;
    private static final int UNLOCK = 7;
    private static final int MOST_PHOTOS = 20;

    private Compass compass;
    private Locator locator;
    private Speaker speaker;
    private volatile String heard = "";
    private String taken = "";

    static {
        // Android loads it for the activity too, but finds fileChosen only so.
        System.loadLibrary("miles_and_memories");
    }

    @Override
    protected void onCreate(Bundle state) {
        // Before Rust starts, which asks for it.
        compass = new Compass(this);
        locator = new Locator(this, compass);
        speaker = new Speaker(this);
        super.onCreate(state);
    }

    @Override
    protected void onDestroy() {
        locator.stop();
        compass.follow(false);
        speaker.stop();
        super.onDestroy();
    }

    // Called by Rust, from its own thread.

    void followLocation(boolean ask) {
        runOnUiThread(() -> locator.follow(ask));
    }

    void stopLocation() {
        runOnUiThread(locator::stop);
    }

    void openLocationSettings(boolean permission) {
        runOnUiThread(() -> locator.openSettings(permission));
    }

    /** While someone is guided, the screen stays on. */
    void guide(boolean on) {
        runOnUiThread(() -> {
            if (on) {
                getWindow().addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON);
            } else {
                getWindow().clearFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON);
            }
        });
    }

    boolean followCompass(boolean on) {
        return compass.follow(on);
    }

    void loadVoices() {
        runOnUiThread(speaker::load);
    }

    String voices() {
        return speaker.voices();
    }

    void say(String text, String voice) {
        runOnUiThread(() -> speaker.say(text, voice));
    }

    void hush() {
        runOnUiThread(speaker::hush);
    }

    void openVoiceSettings() {
        runOnUiThread(speaker::openSettings);
    }

    private static Intent listening() {
        return new Intent(RecognizerIntent.ACTION_RECOGNIZE_SPEECH)
                .putExtra(RecognizerIntent.EXTRA_LANGUAGE_MODEL, RecognizerIntent.LANGUAGE_MODEL_FREE_FORM)
                .putExtra(RecognizerIntent.EXTRA_MAX_RESULTS, 1);
    }

    /** Whether the phone has an app for voice input. */
    boolean canListen() {
        return listening().resolveActivity(getPackageManager()) != null;
    }

    /** That app listens, in its own window, so this one needs no microphone. */
    void listen(String prompt) {
        runOnUiThread(() -> {
            try {
                startActivityForResult(listening().putExtra(RecognizerIntent.EXTRA_PROMPT, prompt), LISTEN);
            } catch (ActivityNotFoundException error) {
                Log.w("MilesAndMemories", "there is no voice input");
            }
        });
    }

    /** Words were heard: Rust takes them from heard(). */
    private static native void wordsHeard();

    String heard() {
        return heard;
    }

    void openLink(String url) {
        runOnUiThread(() -> {
            try {
                startActivity(new Intent(Intent.ACTION_VIEW, Uri.parse(url)));
            } catch (ActivityNotFoundException noBrowser) {
                Log.w("mm", "there is no browser");
            }
        });
    }

    /** Whether the system's animations are turned off. */
    boolean wantsStillness() {
        return Settings.Global.getFloat(getContentResolver(), Settings.Global.ANIMATOR_DURATION_SCALE, 1) == 0;
    }

    byte[] seal(byte[] secret) throws Exception {
        return Vault.seal(secret);
    }

    byte[] unseal(byte[] sealed) throws Exception {
        return Vault.unseal(sealed);
    }

    // MARK: Photos and documents

    /** Opens the system's picker, which gives the app only what is chosen there. */
    void takeFiles(boolean photos) {
        Intent intent;
        if (photos && Build.VERSION.SDK_INT >= 33) {
            intent = new Intent(MediaStore.ACTION_PICK_IMAGES)
                    .putExtra(MediaStore.EXTRA_PICK_IMAGES_MAX, Math.min(MOST_PHOTOS, MediaStore.getPickImagesMaxLimit()));
        } else {
            intent = new Intent(Intent.ACTION_OPEN_DOCUMENT)
                    .addCategory(Intent.CATEGORY_OPENABLE)
                    .putExtra(Intent.EXTRA_ALLOW_MULTIPLE, true);
        }
        if (photos) {
            intent.setType("image/*");
        } else {
            intent.setType("*/*").putExtra(Intent.EXTRA_MIME_TYPES, new String[] {"application/pdf", "image/*"});
        }
        int request = photos ? PHOTOS : DOCUMENTS;
        runOnUiThread(() -> {
            try {
                startActivityForResult(intent, request);
            } catch (ActivityNotFoundException error) {
                filesTaken(photos, "!failed");
            }
        });
    }

    /** Files were taken, or none: Rust gets them from taken(). */
    private static native void filesTaken();

    private void filesTaken(boolean photos, String lines) {
        synchronized (this) {
            taken = (photos ? "photos" : "documents") + "\n" + lines;
        }
        filesTaken();
    }

    /** What was taken since the last time, only once. */
    synchronized String taken() {
        String lines = taken;
        taken = "";
        return lines;
    }

    private void take(boolean photos, Intent data) {
        List<Uri> uris = new ArrayList<>();
        ClipData several = data == null ? null : data.getClipData();
        for (int i = 0; several != null && i < several.getItemCount() && i < MOST_PHOTOS; i++) {
            uris.add(several.getItemAt(i).getUri());
        }
        if (uris.isEmpty() && data != null && data.getData() != null) {
            uris.add(data.getData());
        }
        new Thread(() -> {
            List<String> lines = new ArrayList<>();
            for (Uri uri : uris) {
                lines.add(Papers.take(this, uri, photos));
            }
            filesTaken(photos, String.join("\n", lines));
        }).start();
    }

    byte[] picture(String path, boolean sealed, int page, int limit) throws Exception {
        return Papers.picture(getCacheDir(), path, sealed, page, limit);
    }

    // MARK: The screen lock

    boolean hasScreenLock() {
        return getSystemService(KeyguardManager.class).isDeviceSecure();
    }

    /** Asks for the phone's own fingerprint, pattern or PIN, in the system's window. */
    @SuppressWarnings("deprecation") // Its successor needs a permission.
    void askForScreenLock(String title) {
        runOnUiThread(() -> {
            Intent question = getSystemService(KeyguardManager.class).createConfirmDeviceCredentialIntent(title, null);
            if (question == null) {
                unlocked(!hasScreenLock());
                return;
            }
            startActivityForResult(question, UNLOCK);
        });
    }

    private static native void unlocked(boolean yes);

    /** Keeps what is on screen out of the list of recent apps. */
    void hideInRecents(boolean hide) {
        runOnUiThread(() -> {
            if (Build.VERSION.SDK_INT >= 33) {
                setRecentsScreenshotEnabled(!hide);
            } else if (hide) {
                getWindow().addFlags(WindowManager.LayoutParams.FLAG_SECURE);
            } else {
                getWindow().clearFlags(WindowManager.LayoutParams.FLAG_SECURE);
            }
        });
    }

    /** Opens the calendar with a day filled in. The person saves it there, or doesn't. */
    boolean addToCalendar(String title, long day) {
        try {
            startActivity(new Intent(Intent.ACTION_INSERT, CalendarContract.Events.CONTENT_URI)
                    .putExtra(CalendarContract.Events.TITLE, title)
                    .putExtra(CalendarContract.EXTRA_EVENT_ALL_DAY, true)
                    .putExtra(CalendarContract.EXTRA_EVENT_BEGIN_TIME, day)
                    .putExtra(CalendarContract.EXTRA_EVENT_END_TIME, day));
            return true;
        } catch (ActivityNotFoundException error) {
            return false;
        }
    }

    @Override
    public void onRequestPermissionsResult(int request, String[] permissions, int[] results) {
        super.onRequestPermissionsResult(request, permissions, results);
        // Without results the question was cut short, by a turn of the phone for example.
        if (request == Locator.PERMISSION && results.length > 0) {
            locator.answered();
        }
    }

    /** Takes over the file descriptor, or gets FAILED. */
    private static native void fileChosen(int request, int descriptor);

    /** Called by Rust, from its own thread. */
    void chooseFile(int request, String name) {
        Intent intent = new Intent(request == SAVE ? Intent.ACTION_CREATE_DOCUMENT : Intent.ACTION_OPEN_DOCUMENT);
        intent.addCategory(Intent.CATEGORY_OPENABLE);
        if (request == SAVE) {
            intent.setType("application/octet-stream");
            intent.putExtra(Intent.EXTRA_TITLE, name);
        } else {
            // Apps that pass files on often lose their type.
            intent.setType("*/*");
        }
        runOnUiThread(() -> {
            try {
                startActivityForResult(intent, request);
            } catch (ActivityNotFoundException error) {
                fileChosen(request, FAILED);
            }
        });
    }

    @Override
    protected void onActivityResult(int request, int result, Intent data) {
        super.onActivityResult(request, result, data);
        if (request == LISTEN) {
            List<String> words = data == null ? null : data.getStringArrayListExtra(RecognizerIntent.EXTRA_RESULTS);
            if (result == RESULT_OK && words != null && !words.isEmpty()) {
                heard = words.get(0);
                wordsHeard();
            }
            return;
        }
        if (request == PHOTOS || request == DOCUMENTS) {
            take(request == PHOTOS, result == RESULT_OK ? data : null);
            return;
        }
        if (request == UNLOCK) {
            unlocked(result == RESULT_OK);
            return;
        }
        Uri uri = data == null ? null : data.getData();
        if ((request != SAVE && request != OPEN) || result != RESULT_OK || uri == null) {
            return;
        }
        // A file in a cloud may have to be downloaded first.
        new Thread(() -> {
            int descriptor = FAILED;
            try {
                // "t" empties a file that is being replaced.
                ParcelFileDescriptor file = getContentResolver().openFileDescriptor(uri, request == SAVE ? "wt" : "r");
                if (file != null) {
                    descriptor = file.detachFd();
                }
            } catch (Exception error) {
                Log.w("MilesAndMemories", "can't open the chosen file", error);
            }
            fileChosen(request, descriptor);
        }).start();
    }
}
