# Phase 0 results

**Phase 0 is finished, with some measurements still open.** The proof of concept works in an Android emulator and, as its owner reports, on an Android phone. GitHub builds it for Android and iOS. Still open: frame rates and battery on a phone, and any physical iPhone.

State of 2026-12-25. Emulator: Android 15, x86_64, 1080 × 2400, **drawing in software**.

## Acceptance

| | State | Evidence |
|---|---|---|
| Start, navigation, polished screen, animation | **Works** | [Home](screenshots/home.png), [Diagnostics](screenshots/diagnostics.png) |
| Online map, dragging, long press | **Works** | |
| Zoom buttons, offline switch | **Works** | |
| Pinch and rotate | Written, not confirmed | The emulator gives one finger. The app was reported to work on a phone, without a word on this |
| Offline download | **Works** | 322 files, 13.0 MB, within 12 s: [the sheet](screenshots/offline-sheet.png) |
| Offline drawing | **Works** | Airplane mode, new process: [the map](screenshots/offline-airplane-mode.png) |
| Pause, resume and delete a download | **Works** | A larger area resumed to its end: 455 files, 37.0 MB, where the app had said roughly 26 |
| The stop at 50 MB | **Works** in an automated test | |
| Saved places | **Works** | Kept after a kill and after an app update |
| Server | **Works** | The app read `/v1/status` from the emulator |
| Background, resume, rotation | **Works** | Same process, same place on the map, no CPU use in the background |
| Release signing | **Works**, with a throwaway key | The real key is yours to make: [release.md](../release.md) |
| Server image | **Works** | Built, and answered `/v1/status` |
| CI on GitHub | Passed | CI, security audit, Android debug and release, iOS. The backend workflow waits for a change to the backend |
| Debug APK on a physical phone | Reported to work | By the owner, on 25 December 2026, without measurements |
| iOS | Builds and starts in the simulator | On GitHub, unsigned, 11.0 MB zipped. No iPhone has run it: that takes an Apple Developer account |

Automated tests: 19, all pass. One downloads an area, stops the server, and checks the pixels that a new engine draws.

## Measurements

| | Emulator | On a phone |
|---|---|---|
| Cold start (`am start -W`, five times) | 823 to 1,136 ms, median 961 | open |
| Return from the background | 272 ms | open |
| Memory with the map open (PSS) | 153 MB | open |
| Map frames | 6 to 8 a second: **says nothing about a phone** | open |
| Battery | can't be measured | open |
| Release APK, bundle | 26.9 MB, 12.8 MB | the same |

To measure on a phone: install the debug APK, open Diagnostics, and press *Measure a map flight*.

### Map tiles

The downloaded area in Paris had 26 tiles with 6.4 MB, and 6.6 MB of fonts and icons. Twenty-one single tiles, in KB before compression:

| | zoom 10 | zoom 12 | zoom 14 |
|---|---|---|---|
| Paris | 276 | 349 | 1,187 |
| Tokyo | 253 | 364 | 764 |
| Hyderabad | 94 | 205 | 206 |
| Goa | 128 | 96 | 92 |
| Alps | 115 | 24 | 7 |
| A suburb of Hyderabad | 50 | 51 | 3 |
| Rural Telangana | 41 | 9 | 0 |

No average fits both Paris and a village, so the app says "roughly", and stops at the provider's 50 MB.

## What the work turned up

- **The app froze for over five seconds** when the map drew with OpenGL. Slint uses OpenGL too, and Android has one lock for both. The map now uses Vulkan: [ADR 4](../adr/0004-map-embedding.md).
- **The first download estimate was wrong by 13 times,** as it left out fonts and guessed tiles too small.

## Known limitations

1. **TalkBack can't read the app.** Slint doesn't support it on Android yet. This blocks a public release.
2. Each map frame is copied through memory. Whether a phone stays smooth is the most important open question.
3. Phones without Vulkan use OpenGL for the map, and can stall as above.
4. The map engine is experimental, at version 0.0.28.
5. OpenFreeMap promises no service. A release needs map files of our own.
6. The status bar's icons are dark on the dark sky of Home.
7. The interface is ready for translation, but there is only English. Right to left and large text are untested.
8. Pausing a download loses the files the engine hadn't stored yet, so the size shown drops. Resuming fetches them again.
9. The gallery, sharing, location and notifications aren't bridged yet.
