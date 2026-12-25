# Maps, online and offline

## Is MapLibre feasible from Rust?

**Yes, through `mln-rs`,** the MapLibre organisation's Rust port of MapLibre Native. The proof of concept draws OpenFreeMap's full "Liberty" style (111 layers), handles gestures, downloads areas and draws them without a network.

The older route, the `maplibre-native-ffi` crates, stopped in November 2026 in favour of it. The price is youth: version 0.0.28, labelled experimental, and mostly one person's work. [ADR 2](../adr/0002-map-engine.md) has the way out.

## How it works

```
 Slint (UI thread)                         "map" thread
 ┌───────────────┐   gestures, commands   ┌──────────────────────────┐
 │ Map page      │ ─────────────────────▶ │ mm-map-core MapEngine    │
 │               │ ◀───────────────────── │  gestures, camera, style │
 └───────────────┘   frames, progress     │  mln-rs: Vulkan or GL    │
                                          └────────────┬─────────────┘
                                                       │
                              maps.db (SQLite): recent tiles and offline areas
                                                       │ only when online
                                                 OpenFreeMap
```

- The map never blocks the UI: they share only messages. The next frame waits until the last one was shown.
- **Online**, tiles come from the network and stay in a cache.
- **Offline**, whether by the switch or because there is no signal, the same style reads the same database. There is no second code path to go wrong.

## Offline areas

1. The user opens the sheet, which estimates the area on screen: zoom 0 to 14, plus fonts and icons.
2. An area over the provider's limits is refused before the first request.
3. The engine downloads in the background, shows progress, and can pause, resume and delete.
4. It stops at 50 MB whatever the estimate said.

Past zoom 14 the map draws the same tiles larger; the style has no deeper ones.

## Tile providers

| | Offline use | Cost | Verdict |
|---|---|---|---|
| **OpenFreeMap** | Allowed since its terms of 2026-12-19: 3,000 tiles and 50 MB a download, started by the user, with a User-Agent that names the app | Free, no promise of service | **Now** |
| tile.openstreetmap.org | Forbidden | | Never |
| **Own Protomaps extracts** | Ours to decide | Storage only | **Before a public release** |

OpenFreeMap can end without notice, so it can't be the only source of a released app. The planet as one PMTiles file is about 120 GB; regions can be cut from it with `pmtiles extract`. Costs are in [costs.md](costs.md).
