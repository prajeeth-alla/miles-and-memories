# 3. SQLite through rusqlite

Accepted, 2026-12-25.

**Context.** Places, and later trips and expenses, live on the device. The map engine already brings SQLite.

**Decision.** `rusqlite` 0.40, the version the map engine uses, with SQLite built in on Android and Apple's own on iOS. Queries run on the UI thread while they take well under a frame.

**Alternatives.** `sqlx` is made for asynchronous servers and would link SQLite a second time. A key-value store has no queries or constraints.

**Consequences.**
- Two crates share one SQLite, so their versions move together.
- Work that takes longer, such as import or sync, gets a thread of its own.
- The database isn't encrypted beyond what the phone does. That is to be decided before documents are stored.
