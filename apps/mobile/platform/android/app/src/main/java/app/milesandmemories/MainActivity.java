package app.milesandmemories;

import android.app.NativeActivity;
import android.content.ActivityNotFoundException;
import android.content.Intent;
import android.net.Uri;
import android.os.Bundle;
import android.os.ParcelFileDescriptor;
import android.provider.Settings;
import android.util.Log;

/** What Android tells only to Java: the answers of its file picker and of its question for the location. The rest of the app is Rust. */
public final class MainActivity extends NativeActivity {
    // The same numbers are in android.rs.
    private static final int SAVE = 1;
    private static final int OPEN = 2;
    private static final int FAILED = -1;

    private Locator locator;

    static {
        // Android loads it for the activity too, but finds fileChosen only so.
        System.loadLibrary("miles_and_memories");
    }

    @Override
    protected void onCreate(Bundle state) {
        // Before Rust starts, which asks for it.
        locator = new Locator(this);
        super.onCreate(state);
    }

    @Override
    protected void onDestroy() {
        locator.stop();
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
                Log.w("MilesAndMemories", "can't open the chosen file", error);
            }
            fileChosen(request, descriptor);
        }).start();
    }
}
