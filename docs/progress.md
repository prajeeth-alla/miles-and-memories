# Progress

What exists, phase by phase. A line is here only if it works in the app, not if it is only drawn.

## Works

| Phase | What | Where it was seen |
|---|---|---|
| 0 | Map, offline areas, saved places | Emulator; a phone, by its owner's report; the iOS simulator starts it |
| 1 | Signing in with a code by e-mail, signing out, deleting the account. Needs a server that is reachable, and there is none yet | Emulator, with the server on the same PC |
| 2 | The phone's own position on the map, followed while the map is open | Android emulator |
| 2 | Search: saved places on the phone, and the world with Photon. Filters by kind, by the map or 5 km around, nearest first; 13 kinds of places around, and again where the map was moved | Android emulator |
| 2 | Saved places with an icon for each of 16 kinds, also on the map; own lists, favourites, sorted by kind, list, distance or age, with a filter and a search | Android emulator |
| 2 | A card for a place that was found, tapped or pressed on the map: distance, save, directions | Android emulator |
| 2 | Between two places: the straight line, and by road the way, its length and an estimated time by car, motorbike (as by car), bicycle or on foot | Android emulator |
| 3 | Trips: create, edit, copy, archive, delete | Emulator |
| 2 | Five map types: standard, satellite, terrain, light and dark ([why these](adr/0009-map-types.md)); saved places on the map or not | Android emulator |
| 2 | Guidance: start, turns, another way after a wrong turn, arrival; the phone's voices, one to choose, mute ([how](adr/0010-guidance.md)) | Android emulator, with simulated positions |
| 2 | A compass that shows north and turns the map with the phone | Android emulator |
| 2 | Search by voice, and places looked for lately | Android emulator, with a stand-in for the voice input |
| 3 | Plan: a strip of days, an overview, and ideas without a day. Stops with a kind, times, cost, notes and a place that is searched for, ticked off when done; warnings about overlaps and short ways | Android emulator |
| 3 | The way from stop to stop by car, motorbike, bicycle or on foot, asked for with a button and kept on the phone; a day on the map with numbered stops | Android emulator |
| 3 | Suggestions that change nothing by themselves: sort by time, a shorter order, and taking it back | Android emulator |
| 3 | A place on the map goes to a trip | Android emulator |
| 3 | Budget of a trip against what was spent, by category | Emulator |
| 5 | Expenses: equal, by amount, percent or parts; several payers; tax and tip; edit and delete with history | Emulator |
| 5 | Balances in each currency, the fewest payments that settle them, and payments, also partial ones | Emulator |
| 6 | Documents: 8 kinds, with a reference, notes, pictures and PDFs; search and filter; behind the phone's lock, files encrypted; a warning before one ends, or if it ends before its trip ([how](adr/0011-documents-and-journal.md)) | Android emulator |
| 6 | Journal: memories with photos, a day, a place, an album and highlights; places visited; a trip in numbers | Android emulator |
| 6 | Changing phones: a backup file to save and restore, with the journal's photos, and Android's encrypted backup | Emulator, with Android's test transport in place of Google's |

People on a trip are names on the phone until there are accounts and invitations.

## Doesn't exist yet

| Phase | What | Needs from the owner |
|---|---|---|
| 1 | A public server. What it takes is ready and was tried on a PC ([how](deploy.md)) | Hosting, a domain, and an e-mail sending service |
| 1 | Google and Apple sign-in | Their credentials |
| 1 | Profiles, more languages | |
| 2 | The phone's position on iOS | |
| 2 | Search and routes for many people: the servers used now are for few ([why](adr/0008-search-and-routes.md)) | Servers of our own, or a provider |
| 2 | Miles, attractions with pictures and descriptions, public transport | |
| 3 | Budgets by day, category or person | |
| 4 | Invitations, guests, roles that are enforced, sync, live updates | A server that is reachable |
| 5 | Splitting a receipt line by line: the engine does it, no form does | |
| 5 | Exchange rates: currencies are kept apart instead | A choice of provider |
| 6 | Safety, notifications, sharing a document or a memory with a trip, documents in a backup with a password, photos and files on iOS | |
| 7 | Assistant | An API key for the server |
| 8 | Audits, store releases | A signing key, an Apple Developer account, hosting |
