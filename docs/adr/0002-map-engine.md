# 2. mln-rs for the map

Accepted, 2026-12-25.

**Context.** The map must draw vector tiles and work offline, from Rust, on both platforms.

**Decision.** `mln-rs`, pinned to exactly 0.0.28, only inside `crates/map-core`.

**Alternatives.** MapLibre's Android and iOS SDKs need Kotlin and Swift views above Slint, and two implementations. `maplibre-native-ffi` is no longer developed.

**Consequences.**
- It is experimental and mostly one person's work. No type of it leaves `map-core`, so MapLibre Native's C++ library could take its place.
- An upgrade is a change of its own, with the offline test and a look at a device.
- It holds `rusqlite` below 0.41, and with it a SQLite that has [RUSTSEC-2026-0459](https://rustsec.org/advisories/RUSTSEC-2026-0459). That needs a hostile database file, and the app opens only its own. The exception is in `.cargo/audit.toml` and goes with the next upgrade.
- The `mlt` tile decoder is left out, as no style of ours uses it.
