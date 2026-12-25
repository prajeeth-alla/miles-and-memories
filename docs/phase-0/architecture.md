# Workspace architecture

```
apps/mobile ──▶ crates/map-core ──────▶ crates/domain ◀── backend/api
      ├───────▶ crates/offline-storage ──────▲
      └───────▶ crates/api-client ───────────┘
```

Rules that keep it sound:

- **`domain` has no I/O** and depends on nothing of ours. Values are valid once they exist: a `Coordinate` can't hold a latitude of 95.
- **UI, logic and server are apart.** `.slint` files hold layout and every text the user reads. `apps/mobile/src/app.rs` connects them to the crates. The server shares only `domain`.
- **A crate exists when it has code.** Expenses, trips and sync get theirs in their phase.
- **The device is the source of truth.** The app never needs the server to start or to save.

## Local database

`miles-and-memories.db`, SQLite in WAL mode, private to the app. The map's cache is a separate file, so clearing maps can't touch memories.

```
saved_places
  id             TEXT  primary key, UUIDv7
  name           TEXT  not empty
  latitude       REAL  -90 to 90
  longitude      REAL  -180 to 180
  created_at_ms  INTEGER
```

- Migrations are a list in the code, each run once in a transaction and counted in `user_version`.
- An older app refuses a newer database instead of damaging it.
- IDs are made on the device, so later sync needs no renumbering.

## Life cycle on Android

| Event | What the app does |
|---|---|
| Pause, stop | The map stops drawing |
| Resume | The map draws again |
| Low memory | The map drops tiles it isn't showing |
| Killed | Nothing to do: each save is committed when it's made |
