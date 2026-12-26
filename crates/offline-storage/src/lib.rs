//! The device's SQLite database: the app's source of truth.

use std::path::Path;

use mm_domain::{Coordinate, SavedPlace};
use rusqlite::{Connection, params};

mod backup;
mod trips;

pub use backup::{Backup, Restored};
pub use trips::{ExpenseChange, HistoryEntry};

/// Applied in order, each in a transaction with its `user_version`. Never edit
/// a released entry: add another.
const MIGRATIONS: &[&str] = &[
    "CREATE TABLE saved_places (
        id            TEXT PRIMARY KEY NOT NULL,
        name          TEXT NOT NULL CHECK (length(name) > 0),
        latitude      REAL NOT NULL CHECK (latitude BETWEEN -90 AND 90),
        longitude     REAL NOT NULL CHECK (longitude >= -180 AND longitude < 180),
        created_at_ms INTEGER NOT NULL
    ) STRICT;
    CREATE INDEX saved_places_by_creation ON saved_places (created_at_ms DESC, id DESC);",
    include_str!("migrations/2-trips.sql"),
];

#[derive(Debug, thiserror::Error)]
pub enum StorageError {
    #[error("the local database failed: {0}")]
    Sqlite(#[from] rusqlite::Error),
    #[error("this database is from a newer version of the app (schema {found}, this app knows {known})")]
    NewerSchema { found: u32, known: u32 },
    #[error("the local database holds something invalid: {0}")]
    Corrupt(String),
}

pub struct Storage {
    connection: Connection,
}

impl Storage {
    pub fn open(path: &Path) -> Result<Self, StorageError> {
        Self::prepare(Connection::open(path)?)
    }

    pub fn in_memory() -> Result<Self, StorageError> {
        Self::prepare(Connection::open_in_memory()?)
    }

    fn prepare(mut connection: Connection) -> Result<Self, StorageError> {
        // WAL keeps the data intact when the system kills the app mid-write.
        connection.pragma_update(None, "journal_mode", "WAL")?;
        connection.pragma_update(None, "foreign_keys", true)?;
        connection.busy_timeout(std::time::Duration::from_secs(5))?;
        // A change is on the disk before it counts as saved, also if the phone
        // loses power right after.
        connection.pragma_update(None, "synchronous", "FULL")?;
        migrate(&mut connection)?;
        // Moves everything into the main file and syncs it. Android restores its
        // backup without a sync, and until then a loss of power would undo it.
        connection.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()))?;
        Ok(Self { connection })
    }

    pub fn save_place(&self, place: &SavedPlace) -> Result<(), StorageError> {
        self.connection.execute(
            "INSERT INTO saved_places (id, name, latitude, longitude, created_at_ms) VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT (id) DO UPDATE SET name = excluded.name, latitude = excluded.latitude,
                 longitude = excluded.longitude",
            params![
                place.id.to_string(),
                place.name,
                place.position.latitude(),
                place.position.longitude(),
                place.created_at_ms
            ],
        )?;
        Ok(())
    }

    /// Returns whether the place existed.
    pub fn delete_place(&self, id: mm_domain::PlaceId) -> Result<bool, StorageError> {
        Ok(self.connection.execute("DELETE FROM saved_places WHERE id = ?1", [id.to_string()])? > 0)
    }

    /// Newest first.
    pub fn places(&self) -> Result<Vec<SavedPlace>, StorageError> {
        let mut statement = self.connection.prepare_cached(
            "SELECT id, name, latitude, longitude, created_at_ms FROM saved_places
             ORDER BY created_at_ms DESC, id DESC",
        )?;
        let mut rows = statement.query([])?;
        let mut places = Vec::new();
        while let Some(row) = rows.next()? {
            let id: String = row.get(0)?;
            places.push(SavedPlace {
                id: id.parse().map_err(|_| StorageError::Corrupt(id))?,
                name: row.get(1)?,
                position: Coordinate::new(row.get(2)?, row.get(3)?)
                    .map_err(|error| StorageError::Corrupt(error.to_string()))?,
                created_at_ms: row.get(4)?,
            });
        }
        Ok(places)
    }
}

fn migrate(connection: &mut Connection) -> Result<(), StorageError> {
    let found: u32 = connection.pragma_query_value(None, "user_version", |row| row.get(0))?;
    let known = MIGRATIONS.len() as u32;
    if found > known {
        return Err(StorageError::NewerSchema { found, known });
    }
    for (version, migration) in (1..=known).zip(MIGRATIONS).skip(found as usize) {
        let transaction = connection.transaction()?;
        transaction.execute_batch(migration)?;
        transaction.pragma_update(None, "user_version", version)?;
        transaction.commit()?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn place(name: &str, at: i64) -> SavedPlace {
        SavedPlace::new(name, Coordinate::new(17.3616, 78.4747).unwrap(), at).unwrap()
    }

    #[test]
    fn places_survive_reopening() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("app.db");
        let (old, new) = (place("Charminar", 1), place("Golconda", 2));
        {
            let storage = Storage::open(&path).unwrap();
            storage.save_place(&old).unwrap();
            storage.save_place(&new).unwrap();
        }
        assert_eq!(Storage::open(&path).unwrap().places().unwrap(), [new, old]);
    }

    #[test]
    fn saving_twice_updates_and_deleting_twice_is_harmless() {
        let storage = Storage::in_memory().unwrap();
        let mut spot = place("Charminar", 1);
        storage.save_place(&spot).unwrap();
        spot.name = "Charminar at night".into();
        storage.save_place(&spot).unwrap();
        assert_eq!(storage.places().unwrap(), [spot.clone()]);
        assert!(storage.delete_place(spot.id).unwrap());
        assert!(!storage.delete_place(spot.id).unwrap());
    }

    #[test]
    fn a_newer_schema_is_refused_not_damaged() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("app.db");
        Connection::open(&path).unwrap().pragma_update(None, "user_version", 99).unwrap();
        assert!(matches!(Storage::open(&path), Err(StorageError::NewerSchema { found: 99, .. })));
    }
}
