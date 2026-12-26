# Design

The tokens are in `apps/mobile/ui/theme.slint`, the shared parts in `components.slint`.

- **White cards with hairlines** on almost white, one weight of shadow. A page stands on `Backdrop`: a journey in faint red lines.
- **One accent, red.** It marks the main button of a page, what is chosen, and the bar in front of a `Section`. Debts are red too, credit is green. Everything else is ink or grey.
- **Each kind of place has one icon and one color,** in `kinds.slint`, and the map draws its markers from the same. Filled is saved, white is found.
- **Glass is for what floats** over the map or a page: the search, the cards on the map, the navigation, sheets. It blurs what is behind it, which costs drawing time, so cards on a page are never glass. Text on it stays readable without the blur, which the desktop's renderer doesn't have.
- **Motion explains.** Things come from where they go back to, land softly, and take at most half a second. Buttons give way under a finger. With the system's animations off, `Motion.still` makes all of it immediate.
- Numbers that answer a question stand in a `Tile`, with what they mean above them.
