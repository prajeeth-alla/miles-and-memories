# 10. Guidance along a route

Status: accepted, December 2026.

## Decision

- **The steps come with the route,** from the same OSRM (ADR 8). `crates/domain/src/guide.rs` follows someone along it: where on the way they are, what is next, and when to say so. It does no I/O, so tests drive it.
- **A step is told twice:** about 25 seconds ahead, and about 5 seconds before. Steps that follow within 70 m are told together. Roads that change their name and ways out of a roundabout are no steps.
- **Three positions in a row away from the route** ask for another one, at most every 12 seconds. The service gets the new position then, as it got the first. Without a network the old way stays, and the app says so.
- **Positions are calmed before anyone sees them.** `crates/domain/src/track.rs` is a Kalman filter: someone who stands stays there, one leap is an error, and a direction that the phone is unsure of is ignored. The filtered position is what the whole app uses.
- **The marker and the map move as one.** Once a second a position comes, and `crates/map-core/src/glide.rs` spreads the way there evenly over the next second, about 30 steps. Each step moves both in the same frame. Who drives is shown where they will be a second later, so that this costs no delay.
- **Nobody is taken for a driver.** "Start" on a place asks how they go. Directions show no route until a vehicle was chosen once, and then begin with the last one.
- **The way behind is light red,** up to the marker, and stays when there is a new route. Its last metres are drawn in the same frame as the marker.
- **The map stays with whoever is guided.** A finger that moves less than 16 px only touched, and two fingers zoom around the position. Who drags the map looks around, and 8 seconds after the last touch it goes back.
- **The phone's own voices read it out** (Android's `TextToSpeech`). Only English ones are offered, because the app's texts are English. Music gets quieter meanwhile. The choice and "mute" stay on this phone and are in no backup.
- **Voice search opens the phone's own voice input** (`RECOGNIZE_SPEECH`), in its own window. So the app has no permission for the microphone and hears nothing itself.
- **The only permission is the location,** used while the map is on screen. While it guides, the app keeps the screen on instead of working in the background, which would take a permanent notification and more permissions.
- The compass reads the rotation sensor, only while the map turns with the phone.

## Consequences

- With the screen off or another app in front, the guidance pauses.
- There is no traffic, no lane, no speed limit and no closed road that OpenStreetMap doesn't know. Someone who drives has to follow the signs.
- The public OSRM allows little use. Guidance asks it more often than looking at a route does, so a public release needs a server of our own even sooner.
- iOS has none of it yet: there the app doesn't know the location.
