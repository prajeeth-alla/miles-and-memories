# 9. Map types

Status: accepted, December 2026.

## Decision

| Type | Where it comes from | Terms |
|---|---|---|
| Standard, Light, Dark | OpenFreeMap's Liberty, Positron and Fiord | As before: free, with the credit |
| Satellite | [EOxCloudless](https://cloudless.eox.at) 2025 by EOX, from Sentinel-2, under Liberty's roads and names | CC BY-NC-SA 4.0, with the credit and links |
| Terrain | Hillshade that the phone draws from the [Terrain Tiles](https://registry.opendata.aws/terrain-tiles/) on AWS, in Liberty | Open data, with a long list of credits |

- **No key and no bill,** which a free app without a server needs. The credit on the map names the sources, and a tap on it opens all of them with links.
- **The satellite pictures are for non-commercial use.** The app is free without ads or a paid tier, so it may use them. If that ever changes, `s2cloudless-2017` is CC BY 4.0 and one word in `looks.rs`, and it is older and paler.
- **They show 10 metres to a point.** A town, a coast or a forest is clear, a single house is not, and the app says so. Sharper pictures come from Google, Esri, Mapbox or MapTiler, all with a key, a contract and limits. Esri's tiles can be reached without one, but its terms ask for an account, so they are not used.
- `Ground` in `crates/map-core` changes a style after it is loaded: pictures take the place of its areas, or shadows go between them and the roads. So there is one style to download and not three.
- **Offline, every type keeps its roads and names.** Downloads take the standard map. Pictures and heights are not part of them, because their terms say nothing of bulk downloads. What was looked at lately stays in the cache.
- If a style can't be loaded, the standard map comes back and the app says so, because nothing of the app's could be drawn without a style.

## Consequences

- EOX and AWS see which tiles a phone asks for, and so roughly what someone looks at, while these types are chosen.
- Neither promises that it stays.

Sources, read in December 2026: the layers' abstracts and constraints in [EOX's capabilities](https://tiles.maps.eox.at/wmts/1.0.0/WMTSCapabilities.xml), [its map service](https://maps.eox.at), [the heights' credits](https://github.com/tilezen/joerd/blob/master/docs/attribution.md).
