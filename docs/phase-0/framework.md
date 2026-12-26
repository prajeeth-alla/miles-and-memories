# UI framework, and what Android and iOS allow

**Recommendation: Slint 1.19.** It is the only candidate that draws natively on both platforms from Rust with a stable API. Its largest gap is screen readers on Android, which must be closed before a public release.

## Comparison (versions of December 2026)

| | Slint 1.19.1 | Dioxus 0.7.10 | Makepad 1.0.0 | egui |
|---|---|---|---|---|
| Draws with | Skia, on the GPU | A web view; its native renderer is experimental | Its own GPU renderer | Its own, immediate mode |
| Android and iOS | Documented, official | Documented, through the web view | Through `cargo-makepad` | Not evaluated |
| Map beside the UI | As an image, or later a shared texture | Web view: MapLibre GL JS, not Rust | Own map example | Not evaluated |
| Screen readers | iOS yes; **Android not yet** (open PRs #14976, #15059) | The web view's | I found no information | Not evaluated |
| Translation, right to left | Built in | The web's | Not evaluated | Not evaluated |
| Licence | Royalty-free with attribution, GPL-3.0 or paid | MIT or Apache-2.0 | MIT or Apache-2.0 | MIT or Apache-2.0 |

- **Dioxus** is the fallback. Its web view solves accessibility and text input, at the cost of a map outside Rust and a web page's feel.
- **Makepad** has impressive rendering, but too little is documented about accessibility to build a travel app for everyone on it.
- **egui** suits tools. It redraws everything each frame, which costs battery on a phone.

## Android

- Minimum version 8.0 (API 26), target API 36, `arm64-v8a`. `x86_64` is for emulators.
- A `NativeActivity` starts the Rust library. `MainActivity.java`, for the file picker, is the only Java of our own, and there is no Kotlin; Slint brings one small Java class for the keyboard.
- With the features we use, Slint draws with **OpenGL**, not Vulkan. This matters for the map: see [ADR 4](../adr/0004-map-embedding.md).
- Known Slint issues that touch us: Back can arrive twice (#15380), no Autofill (#15657), a context leak on Mali GPUs (#14397).

## iOS

- iOS 15 and later. Slint draws with Skia on Metal.
- iOS 27 needs an app with scenes; the project uses Slint's scene delegate.
- Known Slint issues: Chinese text input (#14032), a stall at 120 Hz (#14875).
- **Not built yet.** That takes a Mac, which here means a GitHub runner. The project and workflow are written, and unproven until they run.

## Native bridges

| Need | Bridge | State |
|---|---|---|
| Start, pause, resume, low memory | `android-activity` events | Works |
| HTTP for the map | mln-rs calls Android's own HTTP stack through JNI | Works |
| HTTP for our server | None: `ureq` with rustls | Works |
| Keyboard, safe areas | Slint | Works |
| Photos, location, notifications, sharing | JNI and Objective-C, one small crate each when a phase needs it | Later |
