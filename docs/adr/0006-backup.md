# 6. How data moves to another phone without an account

Status: accepted, December 2026

## Decision

- **A backup file** that people save and open in Android's own file picker. The app needs no storage permission. It is JSON, with the journal's photos after it ([ADR 11](0011-documents-and-journal.md)), not the database: SQLite must never open a file that came from outside. What it holds passes the same checks as what people type.
- **Restoring only adds.** A trip or a place that is on the phone already stays as it is, even where the file differs. All of the file goes in, or nothing.
- The file has a format number. An older app refuses a newer format instead of losing parts of it.
- **Android's own backup** takes the database, and nothing else, to the person's Google account. It does so only where Android encrypts it with the screen lock, so that Google can't read it: Android 9 and later. People turn it on and off in the phone's settings.
- `MainActivity.java` exists because Android gives the answer of its file picker to Java only.

## Consequences

- The file isn't encrypted, and the app says so. The files of documents are therefore not in it.
- New data that people enter must be added to `Backup`. New required fields need a new format number, or a default.
- Android restores its copy only to an app with the same ID and signature. Test builds from GitHub and from a developer's computer have different keys.
- iOS has no file picker here yet. The database is in Application Support, which iOS includes in its device backups.
- Accounts and sync will do more than this, but don't replace it: it works without an account.
