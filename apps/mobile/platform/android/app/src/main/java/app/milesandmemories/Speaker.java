package app.milesandmemories;

import android.app.Activity;
import android.content.ActivityNotFoundException;
import android.content.Intent;
import android.media.AudioAttributes;
import android.media.AudioFocusRequest;
import android.media.AudioManager;
import android.os.Bundle;
import android.speech.tts.TextToSpeech;
import android.speech.tts.UtteranceProgressListener;
import android.speech.tts.Voice;
import android.util.Log;
import java.util.ArrayList;
import java.util.Comparator;
import java.util.List;
import java.util.Locale;
import java.util.Set;

/** Reads directions out with a voice of the phone's. All of it runs on the UI thread. */
final class Speaker {
    /** What the app's texts are written in. Another language's voice would read them wrongly. */
    private static final String LANGUAGE = "en";

    private static final AudioAttributes GUIDANCE = new AudioAttributes.Builder()
            .setUsage(AudioAttributes.USAGE_ASSISTANCE_NAVIGATION_GUIDANCE)
            .setContentType(AudioAttributes.CONTENT_TYPE_SPEECH)
            .build();

    private final Activity activity;
    private final AudioManager audio;
    private final AudioFocusRequest focus;
    private TextToSpeech speech;
    private boolean ready;
    private String waiting;
    private String waitingVoice;
    /** A line for each voice: its name, its country, and whether it needs the internet, with tabs between. */
    private volatile String voices = "";

    Speaker(Activity activity) {
        this.activity = activity;
        audio = activity.getSystemService(AudioManager.class);
        // Music gets quieter for a moment, and doesn't stop.
        focus = new AudioFocusRequest.Builder(AudioManager.AUDIOFOCUS_GAIN_TRANSIENT_MAY_DUCK)
                .setAudioAttributes(GUIDANCE)
                .build();
    }

    /** The list is there: Rust takes it from voices(). */
    private static native void voicesReady();

    String voices() {
        return voices;
    }

    /** Starting it takes a moment, so it starts when it is first needed. */
    void load() {
        if (ready) {
            list();
        } else if (speech == null) {
            speech = new TextToSpeech(activity, this::started);
        }
    }

    private void started(int status) {
        if (speech == null) {
            return;
        }
        if (status != TextToSpeech.SUCCESS) {
            Log.w("MilesAndMemories", "no speech: " + status);
            speech.shutdown();
            speech = null;
            waiting = null;
            voicesReady();
            return;
        }
        ready = true;
        speech.setAudioAttributes(GUIDANCE);
        speech.setOnUtteranceProgressListener(new UtteranceProgressListener() {
            @Override
            public void onStart(String id) {}

            @Override
            public void onDone(String id) {
                audio.abandonAudioFocusRequest(focus);
            }

            @Override
            public void onError(String id) {
                Log.w("MilesAndMemories", "a text wasn't spoken");
                audio.abandonAudioFocusRequest(focus);
            }
        });
        list();
        if (waiting != null) {
            say(waiting, waitingVoice);
            waiting = null;
        }
    }

    private List<Voice> usable() {
        List<Voice> usable = new ArrayList<>();
        Set<Voice> all = speech.getVoices();
        if (all != null) {
            for (Voice voice : all) {
                boolean here = !voice.getFeatures().contains(TextToSpeech.Engine.KEY_FEATURE_NOT_INSTALLED);
                // "en-US-language" is the same voice as another in the list.
                if (here && voice.getLocale().getLanguage().equals(LANGUAGE) && !voice.getName().endsWith("-language")) {
                    usable.add(voice);
                }
            }
        }
        usable.sort(Comparator.comparing((Voice voice) -> voice.getLocale().getDisplayCountry())
                .thenComparing(Voice::isNetworkConnectionRequired)
                .thenComparing(Voice::getName));
        return usable;
    }

    private void list() {
        StringBuilder lines = new StringBuilder();
        for (Voice voice : usable()) {
            lines.append(voice.getName()).append('\t')
                    .append(voice.getLocale().getDisplayCountry()).append('\t')
                    .append(voice.isNetworkConnectionRequired()).append('\n');
        }
        voices = lines.toString();
        voicesReady();
    }

    /** What is still being said gives way: the newest direction is the one that counts. */
    void say(String text, String name) {
        if (!ready) {
            waiting = text;
            waitingVoice = name;
            load();
            return;
        }
        Voice chosen = null;
        for (Voice voice : usable()) {
            if (voice.getName().equals(name)) {
                chosen = voice;
            }
        }
        if (chosen != null) {
            speech.setVoice(chosen);
        } else {
            Locale own = Locale.getDefault();
            speech.setLanguage(own.getLanguage().equals(LANGUAGE) ? own : Locale.US);
        }
        audio.requestAudioFocus(focus);
        if (speech.speak(text, TextToSpeech.QUEUE_FLUSH, new Bundle(), "direction") != TextToSpeech.SUCCESS) {
            audio.abandonAudioFocusRequest(focus);
        }
    }

    void hush() {
        waiting = null;
        if (ready) {
            speech.stop();
            audio.abandonAudioFocusRequest(focus);
        }
    }

    /** Where voices are installed. */
    void openSettings() {
        try {
            activity.startActivity(new Intent("com.android.settings.TTS_SETTINGS"));
        } catch (ActivityNotFoundException error) {
            Log.w("MilesAndMemories", "there are no settings for speech");
        }
    }

    void stop() {
        if (speech != null) {
            hush();
            speech.shutdown();
            speech = null;
            ready = false;
        }
    }
}
