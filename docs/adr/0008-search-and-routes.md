# 8. Searching places and finding routes

Status: accepted for testing, December 2026. **Has to be settled again before a public release.**

## Decision

- **Photon** answers searches, and **OSRM** as FOSSGIS runs it answers routes by car, bicycle and on foot. Both use OpenStreetMap, cover the world, need no key, and are free software that we can host ourselves.
- They are behind `crates/geo-client`, whose types are ours. `MM_SEARCH_URL` and `MM_ROUTE_URL` name other servers when the app is built.
- **The public servers are for few people only.** Photon's allows "very occasional searches" and FOSSGIS one request a second without heavy use, both without a promise that they are there. The app names itself, waits 1.1 seconds between requests, asks only when a button or a filter is pressed, not at each letter, and keeps routes to change between ways of travel.
- Nominatim's public server was left out: it forbids search while typing, counts all users of an app together, and wants to be replaceable without an update.
- **The phone answers first.** Saved places are found and the straight line is measured without a network. A route by road needs one, and the app says so.
- **Nothing is claimed that isn't known.** Times are called estimated, because OSRM knows no traffic. A route whose end is more than 5 km from the place, over a sea for example, is no route. OSRM as FOSSGIS runs it has no motorbikes: they get the way and the time of a car, and the app says so. Places have a name, an address and a position, and no opening hours or ratings, which the source doesn't give reliably.
- The line of a route comes with every bend of the road, as an encoded polyline: 2 KB in a city, 74 KB from Goa to Delhi. Simplified, it cut across blocks. Dots lead from the road to a place that isn't beside it.
- A search sends the words and, from the zoom of a region on, the middle of the map to about 100 m. A route sends both ends, which may be the phone's position. The screens say who gets it.
- Kinds of places come from Photon's `/reverse`, which lists what is around a point by its tags, so that a restaurant needn't have the word in its name. A search returns 40 at most, and what OpenStreetMap doesn't know isn't there.
- A tap on a name on the map opens its card from the tile that is already there. No request is made.

## Consequences

- Before a public release: our own Photon and OSRM, or a provider with a contract. Photon for the whole world needs a server with a large disk, and OSRM for the whole world a lot of memory, so this costs money each month.
- No traffic and no public transport. How the app guides along a route is in [ADR 10](0010-guidance.md).

Sources, read in December 2026: [Photon](https://github.com/komoot/photon), [FOSSGIS routing](https://routing.openstreetmap.de/about.html), [Nominatim's policy](https://operations.osmfoundation.org/policies/nominatim/).
