//! Documents and memories: what people keep of a trip.

use mm_domain::{Attachment, Coordinate, Document, DocumentId, DocumentKind, FileId, Memory, MemoryId, MemoryPlace};
use rusqlite::params;

use crate::trips::{all, invalid, optional_text, read, read_optional, text};
use crate::{Storage, StorageError};

impl Storage {
    pub fn save_document(&self, document: &Document) -> Result<(), StorageError> {
        document.validate().map_err(invalid)?;
        self.atomically(|storage| {
            let id = text(&document.id)?;
            storage.connection.execute(
                "INSERT INTO documents (id, trip_id, kind, title, reference, notes, expires, created_at_ms)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
                 ON CONFLICT (id) DO UPDATE SET trip_id = excluded.trip_id, kind = excluded.kind,
                     title = excluded.title, reference = excluded.reference, notes = excluded.notes,
                     expires = excluded.expires",
                params![
                    id,
                    optional_text(document.trip.as_ref())?,
                    document.kind.key(),
                    document.title,
                    document.reference,
                    document.notes,
                    optional_text(document.expires.as_ref())?,
                    document.created_at_ms
                ],
            )?;
            storage.connection.execute("DELETE FROM document_files WHERE document_id = ?1", [&id])?;
            for (position, file) in (0_i64..).zip(&document.files) {
                storage.connection.execute(
                    "INSERT INTO document_files (id, document_id, position, name, kind, bytes)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                    params![text(&file.id)?, id, position, file.name, text(&file.kind)?, file.bytes],
                )?;
            }
            Ok(())
        })
    }

    /// Newest first.
    pub fn documents(&self) -> Result<Vec<Document>, StorageError> {
        let sql = "SELECT * FROM documents ORDER BY created_at_ms DESC, id DESC";
        all(&self.connection, sql, [], |row| {
            let id: DocumentId = read(row, "id")?;
            Ok(Document {
                id,
                trip: read_optional(row, "trip_id")?,
                kind: DocumentKind::from_key(&row.get::<_, String>("kind")?),
                title: row.get("title")?,
                reference: row.get("reference")?,
                notes: row.get("notes")?,
                expires: read_optional(row, "expires")?,
                created_at_ms: row.get("created_at_ms")?,
                files: self.files_of(id)?,
            })
        })
    }

    fn files_of(&self, document: DocumentId) -> Result<Vec<Attachment>, StorageError> {
        let sql = "SELECT * FROM document_files WHERE document_id = ?1 ORDER BY position";
        all(&self.connection, sql, [document.to_string()], |row| {
            Ok(Attachment {
                id: read(row, "id")?,
                name: row.get("name")?,
                kind: read(row, "kind")?,
                bytes: row.get("bytes")?,
            })
        })
    }

    /// Its files are for the caller to delete.
    pub fn delete_document(&self, id: DocumentId) -> Result<bool, StorageError> {
        Ok(self.connection.execute("DELETE FROM documents WHERE id = ?1", [id.to_string()])? > 0)
    }

    pub fn save_memory(&self, memory: &Memory) -> Result<(), StorageError> {
        memory.validate().map_err(invalid)?;
        self.atomically(|storage| {
            let id = text(&memory.id)?;
            let place = memory.place.as_ref();
            storage.connection.execute(
                "INSERT INTO memories (id, trip_id, day, title, body, place_name, latitude, longitude, highlight,
                     album, created_at_ms)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)
                 ON CONFLICT (id) DO UPDATE SET trip_id = excluded.trip_id, day = excluded.day,
                     title = excluded.title, body = excluded.body, place_name = excluded.place_name,
                     latitude = excluded.latitude, longitude = excluded.longitude, highlight = excluded.highlight,
                     album = excluded.album",
                params![
                    id,
                    optional_text(memory.trip.as_ref())?,
                    text(&memory.day)?,
                    memory.title,
                    memory.text,
                    place.map_or("", |place| &place.name),
                    place.map(|place| place.position.latitude()),
                    place.map(|place| place.position.longitude()),
                    memory.highlight,
                    memory.album,
                    memory.created_at_ms
                ],
            )?;
            storage.connection.execute("DELETE FROM memory_photos WHERE memory_id = ?1", [&id])?;
            for (position, photo) in (0_i64..).zip(&memory.photos) {
                storage.connection.execute(
                    "INSERT INTO memory_photos (id, memory_id, position) VALUES (?1, ?2, ?3)",
                    params![text(photo)?, id, position],
                )?;
            }
            Ok(())
        })
    }

    /// The latest day first, and within a day in the order they were written.
    pub fn memories(&self) -> Result<Vec<Memory>, StorageError> {
        let sql = "SELECT * FROM memories ORDER BY day DESC, created_at_ms, id";
        all(&self.connection, sql, [], |row| {
            let id: MemoryId = read(row, "id")?;
            let position: (Option<f64>, Option<f64>) = (row.get("latitude")?, row.get("longitude")?);
            Ok(Memory {
                id,
                trip: read_optional(row, "trip_id")?,
                day: read(row, "day")?,
                title: row.get("title")?,
                text: row.get("body")?,
                place: match position {
                    (Some(latitude), Some(longitude)) => Some(MemoryPlace {
                        name: row.get("place_name")?,
                        position: Coordinate::new(latitude, longitude).map_err(invalid)?,
                    }),
                    _ => None,
                },
                highlight: row.get("highlight")?,
                album: row.get("album")?,
                created_at_ms: row.get("created_at_ms")?,
                photos: self.photos_of(id)?,
            })
        })
    }

    fn photos_of(&self, memory: MemoryId) -> Result<Vec<FileId>, StorageError> {
        let sql = "SELECT id FROM memory_photos WHERE memory_id = ?1 ORDER BY position";
        all(&self.connection, sql, [memory.to_string()], |row| read(row, "id"))
    }

    /// Its photos are for the caller to delete.
    pub fn delete_memory(&self, id: MemoryId) -> Result<bool, StorageError> {
        Ok(self.connection.execute("DELETE FROM memories WHERE id = ?1", [id.to_string()])? > 0)
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::trips::tests::with_trip;
    use mm_domain::{FileKind, TripId};

    pub(crate) fn document(trip: Option<TripId>) -> Document {
        Document {
            id: DocumentId::generate(),
            trip,
            kind: DocumentKind::Hotel,
            title: "Sea View".into(),
            reference: "HX-42".into(),
            notes: "Late arrival".into(),
            expires: Some("2027-03-02".parse().unwrap()),
            created_at_ms: 5,
            files: ["voucher.pdf", "map.jpg"]
                .map(|name| Attachment {
                    id: FileId::generate(),
                    name: name.into(),
                    kind: if name.ends_with("pdf") { FileKind::Pdf } else { FileKind::Picture },
                    bytes: 1_234,
                })
                .into(),
        }
    }

    pub(crate) fn memory(trip: Option<TripId>) -> Memory {
        Memory {
            id: MemoryId::generate(),
            trip,
            day: "2027-02-28".parse().unwrap(),
            title: "Sunset".into(),
            text: "Two\nlines".into(),
            place: Some(MemoryPlace { name: "Fort".into(), position: Coordinate::new(15.5, 73.8).unwrap() }),
            highlight: true,
            album: "Beaches".into(),
            created_at_ms: 6,
            photos: vec![FileId::generate(), FileId::generate()],
        }
    }

    #[test]
    fn documents_and_memories_come_back_as_they_were_saved() {
        let (storage, trip, _) = with_trip();
        let (mut document, mut memory) = (document(Some(trip.id)), memory(Some(trip.id)));
        storage.save_document(&document).unwrap();
        storage.save_memory(&memory).unwrap();
        assert_eq!(storage.documents().unwrap(), std::slice::from_ref(&document));
        assert_eq!(storage.memories().unwrap(), std::slice::from_ref(&memory));
        // Changed, with another order of the files and one fewer.
        document.files.reverse();
        document.expires = None;
        memory.photos.remove(0);
        memory.place = None;
        storage.save_document(&document).unwrap();
        storage.save_memory(&memory).unwrap();
        assert_eq!(storage.documents().unwrap(), [document.clone()]);
        assert_eq!(storage.memories().unwrap(), [memory.clone()]);
        assert!(storage.delete_document(document.id).unwrap() && storage.delete_memory(memory.id).unwrap());
        assert_eq!((storage.documents().unwrap(), storage.memories().unwrap()), (vec![], vec![]));
    }

    #[test]
    fn they_outlive_their_trip() {
        let (storage, trip, _) = with_trip();
        storage.save_document(&document(Some(trip.id))).unwrap();
        storage.save_memory(&memory(Some(trip.id))).unwrap();
        storage.delete_trip(trip.id).unwrap();
        assert_eq!(storage.documents().unwrap()[0].trip, None);
        assert_eq!(storage.memories().unwrap()[0].trip, None);
    }

    #[test]
    fn a_file_belongs_to_one_document_only() {
        let storage = Storage::in_memory().unwrap();
        let first = document(None);
        storage.save_document(&first).unwrap();
        let thief = Document { files: first.files.clone(), ..document(None) };
        assert!(storage.save_document(&thief).is_err());
        assert_eq!(storage.documents().unwrap(), [first]);
    }

    #[test]
    fn memories_are_told_from_the_latest_day_on() {
        let storage = Storage::in_memory().unwrap();
        for (title, day, at) in [("Arrival", 1, 1), ("Dinner", 2, 9), ("Breakfast", 2, 3)] {
            let day = format!("2027-03-0{day}").parse().unwrap();
            storage.save_memory(&Memory { title: title.into(), day, created_at_ms: at, ..memory(None) }).unwrap();
        }
        let titles: Vec<_> = storage.memories().unwrap().into_iter().map(|memory| memory.title).collect();
        assert_eq!(titles, ["Breakfast", "Dinner", "Arrival"]);
    }
}
