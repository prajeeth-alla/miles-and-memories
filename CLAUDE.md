# Miles & Memories

A free, offline-first travel companion for Android and iOS, in Rust. `README.md` says where things are; `docs/adr` says why.

## Commands

```sh
cargo fmt --all
cargo clippy --workspace --all-targets -- -D warnings
export DATABASE_URL=postgres://mm:mm-dev-only@127.0.0.1:5544/mm   # docs/setup.md starts it
cargo test --workspace                       # one crate while working: -p mm-map-core
MM_API_URL=http://127.0.0.1:8080 cargo run -p miles-and-memories   # the app on the desktop
MM_PROFILE=preview scripts/build-android.sh debug x86_64   # for the emulator
scripts/build-android.sh debug               # for a phone: small, and slower to build
```

- **Keep the app small.** `docs/phase-0/binary-size.md` has the sizes and what they come from. Measure before and after a new dependency.
- A first Android build takes minutes: run it in the background. A release takes longer, so build one only for sizes or signing.
- Emulator without a GPU: `emulator -avd mm_phase0 -no-window -gpu swiftshader_indirect`. Its frame rates say nothing about a phone.
- `apps/mobile/platform/android/app/src/main/jniLibs` belongs to the build script: never run two Android builds at once.

## Rules of the product

- **Free forever.** No paywall, premium tier or limit made to sell something.
- **The device is the source of truth.** Every feature works without a network. The server syncs; it is never needed to open or save.
- **Nothing pretends.** No fake data, no button without a function, no invented fact about a place. What isn't configured says so.
- **Money is whole minor units,** never a float. Shares are stored with the expense and never recomputed because the group changed.
- **The server decides permissions.** Never trust an ID or a role that the app sends.
- **Private by default.** Location, documents and memories are shared only by an explicit act that can be undone.
- Tile and data providers have terms: read them, name the app in the User-Agent, and show the attribution.

## Rules of the code

- `crates/domain` and `crates/expense-engine` do no I/O. No type of `mln_rs` leaves `crates/map-core`.
- Text that users read is in `.slint` files with `@tr`, never in Rust. Rust asks `ui/strings.slint`.
- No `unwrap` or `expect` outside tests.
- A migration that was released never changes: add another.
- A crate, dependency or abstraction comes with its first use, not before.
- `mln-rs` is pinned and holds `rusqlite` at 0.40. Upgrade both together.

## Done means

Tests, clippy and formatting pass, the change was seen working in the emulator, and documents that it made wrong are updated. Say what wasn't tested. `main` is protected: work on `develop` or a `feature/*` branch.
