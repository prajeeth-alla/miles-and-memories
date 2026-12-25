# 4. The map draws off screen, with Vulkan first

Accepted for Phase 0, 2026-12-25. To be measured again on a phone.

**Context.** Slint and the map engine are two renderers in one window.

**Decision.**
- The map has its own thread and draws off screen. The finished picture is copied to memory and shown as a Slint image.
- On Android the map uses Vulkan, and OpenGL where there is none. On iOS it uses Metal.

**Why not OpenGL alone.** Slint draws the app with OpenGL. Android has one lock for all OpenGL contexts on a display, and the map's thread holds it while a change of context waits for the GPU. On the emulator the app stopped for over five seconds, and Android offered to close it. With Vulkan the same flight ran without a stop. It costs about 1 MB.

**Consequences.**
- Copying costs time and battery for each frame: 10 MB at 1080 × 2400. The app measures it, on the Diagnostics page.
- Phones without Vulkan can still stall for a moment.
- If a phone can't hold its frame rate, the next step is a shared texture (`MapTarget::Exported`), which avoids the copy. Slint is on wgpu 30 and the engine on 31, so sharing one wgpu device isn't possible yet.
