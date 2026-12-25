# Plan and acceptance of the proof of concept

| Step | Accepted when | Tested by |
|---|---|---|
| Start and navigation | Three tabs open without an error | Emulator |
| Polished screen, animation | Home matches the design; the sun rises, sheets slide | Emulator, by eye |
| Online map | OpenFreeMap draws; pan, pinch and buttons move it | Emulator |
| Offline download | An area downloads with progress, and can be deleted | Emulator; `crates/map-core/tests/offline.rs` |
| Offline drawing | In airplane mode, after a restart, the area draws | Emulator; the same test, which also proves that no request is made |
| Persistence | A saved place survives the process being killed | Emulator; `mm-offline-storage` tests |
| Server | The app shows the server's status and tells failures apart | Emulator; `mm-api` and `mm-api-client` tests |
| Life cycle | Background, resume and rotation keep the app's state | Emulator |
| CI | Formatting, lints and tests run on GitHub; its APK downloads and installs | GitHub, **a physical phone** |
| iOS | The unsigned app builds and starts in a simulator | GitHub |

Speed and battery count only on a physical phone. An emulator draws in software. The targets there:

| | Target |
|---|---|
| Cold start to a usable Home | under 1.5 s |
| Map movement, 95th percentile between frames | under 20 ms |
| Memory with the map open | under 300 MB |
| Battery, 30 minutes of map use | measured, no target yet |

The state of each is in [results.md](results.md). Phase 1 starts when all have passed.
