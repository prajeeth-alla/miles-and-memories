# Setup, build and test

## Needed

| For | What |
|---|---|
| Everything | [rustup](https://rustup.rs). `rust-toolchain.toml` picks Rust 1.98.0 and the targets |
| Linux desktop | `sudo apt install build-essential pkg-config libfontconfig-dev libegl1 libgles2` |
| Android | JDK 21, and the Android SDK with `platform-tools`, `platforms;android-36`, `build-tools;36.0.0`, `ndk;30.0.16248370`; `cargo install cargo-ndk --version 4.1.2 --locked` |
| iOS | A Mac with Xcode 26 and `brew install xcodegen` |

`scripts/env.sh` looks for the SDK in `~/Android/Sdk` unless `ANDROID_HOME` says otherwise. About 15 GB of disk covers the SDK and the builds.

## Test

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo audit && cargo deny check bans licenses sources
```

## Build

```sh
scripts/build-android.sh debug              # for a phone
scripts/build-android.sh debug x86_64       # for an emulator on a PC
adb install -r dist/miles-and-memories-debug.apk
```

The debug app has its own ID and installs beside a release.

| Variable | Meaning |
|---|---|
| `MM_API_URL` | The server the app asks. Without it the app has none. From an emulator, the PC is `http://10.0.2.2:8080` |
| `MM_BUILD_NUMBER` | Android's version code |
| `MM_API_ADDRESS` | Where the server listens, `127.0.0.1:8080` unless set |

In an emulator without a GPU use `-gpu swiftshader_indirect`. It is slow, and its frame rates say nothing about a phone.

iOS, on a Mac: `cd apps/mobile/platform/ios && xcodegen && open MilesAndMemories.xcodeproj`.
