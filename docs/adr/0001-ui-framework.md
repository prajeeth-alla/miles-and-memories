# 1. Slint for the user interface

Accepted, 2026-12-25.

**Context.** One Rust codebase for Android and iOS, with a polished and accessible interface, a small binary and a map in it.

**Decision.** Slint 1.19 under its royalty-free licence. The comparison is in [framework.md](../phase-0/framework.md).

**Consequences.**
- The app shows Slint's attribution, today on the Diagnostics page. It needs a permanent place when that page goes.
- TalkBack doesn't work until Slint ships it. A public Android release waits for that, or we help finish the open pull requests.
- Slint translates only in `.slint` files, so Rust takes every text from `ui/strings.slint`.
- The logic is in plain crates. Another framework would replace `apps/mobile`, not the rest.
