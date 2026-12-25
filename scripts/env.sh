# Source this before an Android build: `. scripts/env.sh`
export ANDROID_HOME="${ANDROID_HOME:-$HOME/Android/Sdk}"
export ANDROID_NDK_HOME="${ANDROID_NDK_HOME:-$ANDROID_HOME/ndk/30.0.16248370}"
export PATH="$ANDROID_HOME/platform-tools:$PATH"
# cargo-ndk names the minimum API level in ANDROID_PLATFORM, which Slint's build
# script would take for the platform to compile its Java helper against.
export ANDROID_JAR="${ANDROID_JAR:-$ANDROID_HOME/platforms/android-36/android.jar}"
