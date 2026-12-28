# 11. Documents and the journal

Status: accepted, December 2026.

## Decision

- **Files are next to the database, not in it.** `documents/` and `photos/` hold them, named by an ID, and the database says which there should be. Whatever no row names for a day is deleted at the next start: that is what is left when Android ends the app behind its picker.
- **They outlive their trip.** Deleting a trip only takes the link away. A trip can be planned again, a photo can't be taken again.
- **A document's files are encrypted.** Each has its own AES key, and a key in the phone's keystore encrypts that one, because the keystore is slow with megabytes (`Vault.java`). A PDF page is drawn from a file that is deleted before it is read, because Android's renderer takes nothing else.
- **Title, reference, notes and last day are in the database,** which other apps can't read, and which the phone encrypts as it does all its storage. They are in backups.
- **Documents ask for the phone's own lock,** and again after a minute away. The system asks, so the app never learns a fingerprint or a PIN. Android's older way of asking takes no permission; the newer one does. Someone who is in can turn it off. A phone without a lock says that whoever holds it can open them. Android's list of recent apps doesn't show them.
- **Photos are made anew** at 2048 px, and at 800 px for lists. So the place that a camera writes into a photo is gone, and the date is read before. They are not encrypted by the app: they have an original in the gallery that isn't either.
- **Android decodes** pictures and PDFs, so the app has no decoder of its own and grows little. It also turns photos upright.
- **The system's pickers** give the app what was chosen and nothing else. It needs no permission for photos, files or a camera.
- **Reminders** are on the screen: 30 days ahead, 180 for a passport or visa, and whenever a document ends before its trip does. A reminder outside the app is an entry that it fills in for the phone's calendar, and that the person saves there. The app has no permission to notify.
- **Places visited** are those of memories, and of stops that someone marked as done. The app follows nobody.
- **The summary counts what is there.** Nothing is made up around it.
- **The backup file has a new format, 3.** Its first line is the JSON as before, and after it come the photos, one after the other, so that it can be written and read without holding them all in memory. Files of the older formats can still be restored. The files of documents are not in it, because nothing encrypts it.

## Consequences

- **On a new phone the files of documents are missing,** and the app says so at each. A backup with a password could take them.
- Android's own backup in the cloud takes no photos, for want of room. Moving directly from phone to phone takes them (Android 12 and later).
- Someone who takes the screen lock off, or changes it, keeps the files: their key isn't bound to it.
- Nothing is shared with a trip yet. When it can be, each document and memory needs its own choice, and private is the default.
- iOS and the desktop have no picker here yet. There both hold only text, and say so.
