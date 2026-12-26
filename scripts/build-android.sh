#!/usr/bin/env bash
# Builds the Android app. Run it from anywhere.
#
#   scripts/build-android.sh debug [abi...]     a test APK, signed with the debug key
#   scripts/build-android.sh release [abi...]   the release APK and AAB, signed when MM_KEYSTORE is set
#
# A test APK is optimised like the release, so it is as small and as fast. While
# working, MM_PROFILE=preview builds sooner and larger, and checks more.
#
# An abi is arm64-v8a (the default) or x86_64 (for the emulator on a PC).
set -euo pipefail
cd "$(dirname "$0")/.."
# shellcheck source=scripts/env.sh
. scripts/env.sh

kind="${1:-debug}"
shift || true
abis=("${@:-arm64-v8a}")

case "$kind" in
debug) profile="${MM_PROFILE:-release}" tasks=(assembleDebug) ;;
release) profile=release tasks=(assembleRelease bundleRelease) ;;
*)
    echo "usage: $0 debug|release [abi...]" >&2
    exit 2
    ;;
esac

export MM_GIT_SHA="${MM_GIT_SHA:-$(git rev-parse --short=12 HEAD 2>/dev/null || echo local)}"
export MM_VERSION="${MM_VERSION:-$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)}"

libraries=apps/mobile/platform/android/app/src/main/jniLibs
build=apps/mobile/platform/android/app/build
# An ABI of an earlier build must not slip into this one, and Gradle leaves the
# old library's space in an APK that it updates in place.
rm -rf "$libraries" "$build/outputs" "$build/intermediates/apk" "$build/intermediates/incremental"

ICU4X_DATA_DIR="$(scripts/icu-data.sh)"
export ICU4X_DATA_DIR
# A panic ends the app at once, so nothing reads the tables for unwinding.
export RUSTFLAGS="${RUSTFLAGS:-} -C force-unwind-tables=no"

targets=()
for abi in "${abis[@]}"; do targets+=(-t "$abi"); done
# 26 is minSdk. A target directory of its own keeps host builds warm.
CARGO_TARGET_DIR=target/android cargo ndk "${targets[@]}" -P 26 -o "$libraries" \
    build --locked --profile "$profile" -p miles-and-memories --lib

apps/mobile/platform/android/gradlew -p apps/mobile/platform/android --console=plain "${tasks[@]}"

mkdir -p dist
output="$build/outputs"
installable=
if [[ "$kind" == debug ]]; then
    cp "$output/apk/debug/app-debug.apk" dist/miles-and-memories-debug.apk
    installable=dist/miles-and-memories-debug.apk
else
    # Gradle names an unsigned APK app-release-unsigned.apk.
    if [[ -f "$output/apk/release/app-release.apk" && -n "${MM_KEYSTORE:-}" ]]; then
        cp "$output/apk/release/app-release.apk" dist/miles-and-memories-release.apk
        installable=dist/miles-and-memories-release.apk
    else
        cp "$output/apk/release/app-release-unsigned.apk" dist/miles-and-memories-release-unsigned.apk
    fi
    cp "$output/bundle/release/app-release.aab" dist/miles-and-memories-release.aab
fi
ls -l dist

# A program of the developer's own, such as one that sends the APK to their
# phone. It gets the file and its version. The build counts without it too.
hook="$HOME/.config/miles-and-memories/after-apk"
if [[ -x "$hook" && -n "$installable" && "${abis[*]}" == arm64-v8a ]]; then
    "$hook" "$PWD/$installable" "$MM_VERSION $kind, $MM_GIT_SHA" || echo "warning: $hook failed; the APK is in dist" >&2
fi
