#!/usr/bin/env bash
# Xcode's build phase: builds the app with cargo and puts it where Xcode expects
# the executable. After the script in Slint's guide for iOS.
set -euo pipefail

# Xcode's PATH has no cargo, and its SDK's linker breaks build scripts
# (rust-lang/rust#80817).
export PATH="/usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin:$PATH:$HOME/.cargo/bin"
export CARGO_TARGET_DIR="$DERIVED_FILE_DIR/cargo"

if [[ "$CONFIGURATION" == Debug ]]; then profile=preview; else profile=release; fi

# Assigned apart, so that a failure stops the build.
ICU4X_DATA_DIR="$("$SRCROOT/../../../../scripts/icu-data.sh")"
export ICU4X_DATA_DIR

executables=()
for arch in $ARCHS; do
    case "$arch${LLVM_TARGET_TRIPLE_SUFFIX-}" in
    arm64) target=aarch64-apple-ios ;;
    arm64-simulator) target=aarch64-apple-ios-sim ;;
    *)
        echo "error: no Rust target for $arch${LLVM_TARGET_TRIPLE_SUFFIX-}" >&2
        exit 1
        ;;
    esac
    cargo build --locked --profile "$profile" --target "$target" -p miles-and-memories --bin miles-and-memories
    executables+=("$CARGO_TARGET_DIR/$target/$profile/miles-and-memories")
done
lipo -create -output "$TARGET_BUILD_DIR/$EXECUTABLE_PATH" "${executables[@]}"

# Xcode signs what it compiles, which this is not.
if [[ -z "${LLVM_TARGET_TRIPLE_SUFFIX-}" && "${CODE_SIGNING_ALLOWED:-YES}" != NO && -n "${EXPANDED_CODE_SIGN_IDENTITY:-}" ]]; then
    codesign --force --sign "$EXPANDED_CODE_SIGN_IDENTITY" "$TARGET_BUILD_DIR/$EXECUTABLE_PATH"
fi
