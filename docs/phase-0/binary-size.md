# Dependencies and binary size

## Size, measured on 2026-12-25

| | Bytes | |
|---|---|---|
| Release APK, arm64 | 26,878,504 | 99.9 % is the Rust library, which Android wants uncompressed |
| Release bundle (AAB) | 12,831,640 | Compressed, so close to what Google Play sends a phone |
| Test APK, x86_64 | 33,098,185 | Lighter optimisation |
| Vulkan beside OpenGL | about 1,040,000 | The library before and after, x86_64 |
| iOS | not measured | The iOS workflow reports it |

## Made smaller, measured on 2026-12-26

The app had trips by then, whose screens add about 1 MB. All arm64.

| | Release APK | Bundle, about what Play sends |
|---|---|---|
| Phase 0 | 26,878,504 | 12,831,640 |
| Without the Chinese and Japanese word list, tables for unwinding, unpacked relocations and duplicate functions | 23,702,400 | 11,258,233 |
| Optimised for size first, but for the map | 21,968,656 | 11,138,149 |

- **Word list, 2 MB.** Slint brings ICU's dictionaries. `scripts/icu-data.sh` leaves out the one of Chinese and Japanese. Lines break as before, compared in nine languages. Only a double tap on Chinese or Japanese text selects a phrase, not a word.
- **Unwinding, 1.3 MB.** A panic ends the app, so nothing reads the tables. The C++ code keeps its own.
- **Relocations, 0.9 MB.** Packed in Android's format, which it reads since version 6.
- **Test APKs** are now optimised like the release. An APK is as large as its library because Android runs it uncompressed. Compressed, the file would be about half, but the phone would then keep both copies.

What is left, by the names in a build with symbols: Skia's C++ code 2.7 MB, the map engine about 3 MB, the generated code of our screens 1.7 MB, SQLite 0.6 MB. Slint needs Skia on Android, and both Slint and the map bring text shaping, in different versions.

What else keeps it small: whole-program optimisation, no symbols; one SQLite for two crates; no Kotlin library; no async runtime in the app; the map's `mlt` decoder left out.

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
