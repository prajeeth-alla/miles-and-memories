# Design

The tokens are in `apps/mobile/ui/theme.slint`, the shared parts in `components.slint`.

- **White cards with hairlines** on almost white, one weight of shadow. A page stands on `Backdrop`: a journey in faint red lines.
- **One accent, red.** It marks the main button of a page, what is chosen, and the bar in front of a `Section`. Debts are red too, credit is green. Everything else is ink or grey.
- **Each kind of place has one icon and one color,** in `kinds.slint`, and the map draws its markers from the same. Filled is saved, white is found.
- **Look at a small phone too:** 360 × 640 with the text at 130 %. Names wrap instead of being cut, sheets scroll when they don't fit, and rows of chips run to the edge of the screen. Nothing covers a button, the map's credit or the clock.
- **Who drives has one glance:** the next turn is large, white on red, and alone at the top.
- **The logo** is a white pin with a compass needle, at the end of a dotted way, on the accent. Android draws it from `res/drawable`, iOS from `Assets.xcassets`.
- **Photos and pages open on black,** alone, with their buttons on dark plates that stay readable over a white page.
- **Back closes what is on top,** also while a field has the cursor.
- **Glass is for what floats** over the map or a page: the search, the cards on the map, the navigation, sheets. It blurs what is behind it, which costs drawing time, so cards on a page are never glass. Text on it stays readable without the blur, which the desktop's renderer doesn't have.
- **A plan is read from top to bottom:** the time on the left, the icon of its kind on a thread, and between two stops the way. Only what someone asked for changes the order.
- **Motion explains.** Things come from where they go back to, land softly, and take at most half a second. Buttons give way under a finger. With the system's animations off, `Motion.still` makes all of it immediate.
- Numbers that answer a question stand in a `Tile`, with what they mean above them.
