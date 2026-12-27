package app.milesandmemories;

import android.app.NativeActivity;
import android.content.ActivityNotFoundException;
import android.content.Intent;
import android.net.Uri;
import android.os.Bundle;
import android.os.ParcelFileDescriptor;
import android.provider.Settings;
import android.speech.RecognizerIntent;
import android.util.Log;
import android.view.WindowManager;
import java.util.List;

/** What Android tells only to Java: the answers of its file picker, its voice input and its question for the location. The rest of the app is Rust. */
public final class MainActivity extends NativeActivity {
    // The same numbers are in android.rs.
    private static final int SAVE = 1;
    private static final int OPEN = 2;
    private static final int FAILED = -1;
    // 3 is Locator.PERMISSION.
    private static final int LISTEN = 4;

    private Compass compass;
    private Locator locator;
    private Speaker speaker;
    private volatile String heard = "";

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
        if (request == LISTEN) {
            List<String> words = data == null ? null : data.getStringArrayListExtra(RecognizerIntent.EXTRA_RESULTS);
            if (result == RESULT_OK && words != null && !words.isEmpty()) {
                heard = words.get(0);
                wordsHeard();
            }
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
