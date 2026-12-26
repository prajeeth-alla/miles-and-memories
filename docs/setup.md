# Setup, build and test

## Needed

| For | What |
|---|---|
| Everything | [rustup](https://rustup.rs). `rust-toolchain.toml` picks Rust 1.98.0 and the targets |
| Linux desktop | `sudo apt install build-essential pkg-config libfontconfig-dev libegl1 libgles2` |
| Android | JDK 21, and the Android SDK with `platform-tools`, `platforms;android-36`, `build-tools;36.0.0`, `ndk;30.0.16248370`; `cargo install cargo-ndk --version 4.1.2 --locked` |
| Server and its tests | Docker, or a PostgreSQL 18 of your own |
| iOS | A Mac with Xcode 26 and `brew install xcodegen` |

`scripts/env.sh` looks for the SDK in `~/Android/Sdk` unless `ANDROID_HOME` says otherwise. About 15 GB of disk covers the SDK and the builds.

## Test

The server's tests need a PostgreSQL in which they may create databases:

```sh
docker run -d --name mm-postgres -p 127.0.0.1:5544:5432 \
    -e POSTGRES_USER=mm -e POSTGRES_PASSWORD=mm-dev-only -e POSTGRES_DB=mm postgres:18-alpine
export DATABASE_URL=postgres://mm:mm-dev-only@127.0.0.1:5544/mm
```

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo audit && cargo deny check bans licenses sources
```

## Run the server

```sh
MM_MAIL=log cargo run -p mm-api    # with DATABASE_URL from above
```

It brings the database up to date by itself. With `MM_MAIL=log` no e-mail is sent: the sign-in code is in the log.

## Build

```sh
scripts/build-android.sh debug              # for a phone
scripts/build-android.sh debug x86_64       # for an emulator on a PC
adb install -r dist/miles-and-memories-debug.apk
```

The debug app has its own ID and installs beside a release.

| Variable | Meaning |
|---|---|
| `MM_API_URL` | The server the app asks, with `https`. Without it the app has none, and nobody can sign in. From an emulator, the PC is `http://10.0.2.2:8080` |
| `MM_SEARCH_URL`, `MM_ROUTE_URL` | Photon and OSRM servers. Without them the public ones, which are [for few people only](adr/0008-search-and-routes.md) |
| `MM_BUILD_NUMBER` | Android's version code |
| `MM_API_ADDRESS` | Where the server listens, `127.0.0.1:8080` unless set |
| `MM_BEHIND_PROXY` | `1` if a proxy in front of the server writes `X-Forwarded-For`. The limit by connection reads it then |
| `DATABASE_URL` | The server's PostgreSQL |
| `MM_MAIL` | `log`, or the mail server: `smtps://user:password@host` |
| `MM_MAIL_FROM` | The sender: `Miles & Memories <trips@example.com>`. Not needed with `log` |

In an emulator without a GPU use `-gpu swiftshader_indirect`. It is slow, and its frame rates say nothing about a phone.

iOS, on a Mac: `cd apps/mobile/platform/ios && xcodegen && open MilesAndMemories.xcodeproj`.
