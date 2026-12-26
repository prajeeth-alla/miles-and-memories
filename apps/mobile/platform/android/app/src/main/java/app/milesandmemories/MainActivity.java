package app.milesandmemories;

import android.app.NativeActivity;
import android.content.ActivityNotFoundException;
import android.content.Intent;
import android.net.Uri;
import android.os.ParcelFileDescriptor;

/** Lets the person choose a file, whose answer Android gives to Java only. The rest of the app is Rust. */
public final class MainActivity extends NativeActivity {
    // The same numbers are in android.rs.
    private static final int SAVE = 1;
    private static final int OPEN = 2;
    private static final int FAILED = -1;

    static {
        // Android loads it for the activity too, but finds fileChosen only so.
        System.loadLibrary("miles_and_memories");
    }

    /** Takes over the file descriptor, or gets FAILED. */
    private static native void fileChosen(int request, int descriptor);

    /** Called by Rust, from its own thread. */
    void chooseFile(int request, String name) {
        Intent intent = new Intent(request == SAVE ? Intent.ACTION_CREATE_DOCUMENT : Intent.ACTION_OPEN_DOCUMENT);
        intent.addCategory(Intent.CATEGORY_OPENABLE);
        if (request == SAVE) {
            intent.setType("application/json");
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
                android.util.Log.w("MilesAndMemories", "can't open the chosen file", error);
            }
            fileChosen(request, descriptor);
        }).start();
    }
}
