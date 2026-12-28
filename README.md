# Miles & Memories

*Every journey has a story.* A free, offline-first travel companion for Android and iOS, written in Rust.

**Status: in development.** What works, all of it on the device and offline: a map with areas to download, saved places, and trips with a day-by-day plan, budget, shared expenses, balances and payments, documents behind the phone's lock, and a journal with photos. Invitations and sync don't exist yet: [docs/progress.md](docs/progress.md).

## Try it

```sh
cargo run -p mm-api                                                  # the server, on port 8080
MM_API_URL=http://127.0.0.1:8080 cargo run -p miles-and-memories     # the app, on a Linux desktop
scripts/build-android.sh debug                                       # dist/miles-and-memories-debug.apk
```

What you need first is in [docs/setup.md](docs/setup.md).

## Where things are

| Path | What it is |
|---|---|
| `apps/mobile` | The app: Slint pages in `ui`, their controller in `src`, the Android and iOS projects in `platform` |
| `backend/api` | The server |
| `crates/domain` | Places, trips, plans, money, expenses, documents, memories and their rules. No I/O |
| `crates/expense-engine` | Splits expenses and settles debts, in whole minor units. No I/O |
| `crates/map-core` | The map: rendering, gestures, offline areas |
| `crates/offline-storage` | The device's SQLite database and its migrations, the files next to it, and backups |
| `deploy` | The server, its database and `https` on one machine |
| `crates/geo-client` | Finds places and routes with services on OpenStreetMap |
| `crates/api-client` | The app's side of the server's API |

## Documents

- Progress by phase: [docs/progress.md](docs/progress.md)
- Phase 0: [framework](docs/phase-0/framework.md) · [maps](docs/phase-0/maps.md) · [architecture](docs/phase-0/architecture.md) · [dependencies and binary size](docs/phase-0/binary-size.md) · [plan and acceptance](docs/phase-0/plan.md) · [costs](docs/phase-0/costs.md) · [results](docs/phase-0/results.md)
- Decisions: [UI framework](docs/adr/0001-ui-framework.md) · [map engine](docs/adr/0002-map-engine.md) · [SQLite](docs/adr/0003-sqlite.md) · [map embedding](docs/adr/0004-map-embedding.md) · [expenses](docs/adr/0005-expenses.md) · [backup](docs/adr/0006-backup.md) · [accounts](docs/adr/0007-accounts.md) · [search and routes](docs/adr/0008-search-and-routes.md) · [map types](docs/adr/0009-map-types.md) · [guidance](docs/adr/0010-guidance.md) · [documents and journal](docs/adr/0011-documents-and-journal.md)
- Work: [setup, build and test](docs/setup.md) · [release and signing](docs/release.md) · [server API](docs/api.md)

Map data © [OpenStreetMap](https://www.openstreetmap.org/copyright) contributors, tiles by [OpenFreeMap](https://openfreemap.org) in the [OpenMapTiles](https://openmaptiles.org) schema. Satellite pictures: [EOxCloudless](https://cloudless.eox.at) by EOX IT Services GmbH (contains modified Copernicus Sentinel data 2025), CC BY-NC-SA 4.0. Heights: [Terrain Tiles](https://github.com/tilezen/joerd/blob/master/docs/attribution.md) by Mapzen and others.
