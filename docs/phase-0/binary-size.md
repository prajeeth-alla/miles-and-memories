# Dependencies and binary size

## Size, measured on 2026-12-25

| | Bytes | |
|---|---|---|
| Release APK, arm64 | 26,878,504 | 99.9 % is the Rust library, which Android wants uncompressed |
| Release bundle (AAB) | 12,831,640 | Compressed, so close to what Google Play sends a phone |
| Test APK, x86_64 | 33,098,185 | Lighter optimisation |
| Vulkan beside OpenGL | about 1,040,000 | The library before and after, x86_64 |
| iOS | not measured | The iOS workflow reports it |

What keeps it small: whole-program optimisation for size, no unwinding, no symbols; one SQLite for two crates; no Kotlin library; no async runtime in the app; the map's `mlt` decoder left out.

How the 27 MB divide among Skia, the map engine and the rest wasn't measured, because the release has no symbols.

## Direct dependencies of the app

The Android app has 331 packages in all, ours included. These are the ones we chose:

| Crate | For | Licence |
|---|---|---|
| `slint` 1.19 | User interface | Royalty-free with attribution |
| `mln-rs` =0.0.28 | Map | BSD-2-Clause |
| `rusqlite` 0.40 | Database | MIT |
| `ureq` 3 with rustls | Requests to our server | MIT or Apache-2.0 |
| `serde`, `serde_json`, `thiserror`, `tracing`, `uuid` | Messages, errors, logs, IDs | MIT or Apache-2.0 |
| `jni`, `android_logger`, `log` | Android | MIT or Apache-2.0 |

The server adds `axum` and `tokio`.

## Audit

- **Licences, sources and bans:** `cargo deny` passes. The allowed licences are in `deny.toml`.
- **Vulnerabilities:** `cargo audit` finds one, RUSTSEC-2026-0459 in SQLite, which can't be updated yet and doesn't reach us. [ADR 2](../adr/0002-map-engine.md) explains the exception.
- **Warnings:** 35, none in a crate we chose. `heapless` has soundness bugs in three versions; eight more crates are marked unmaintained. They arrive with Slint, the map engine and the desktop build. The weekly audit keeps watching.
