use std::collections::BTreeMap;

use mm_domain::{Activity, Expense, Member, Payment, SavedPlace, Trip};
use serde::{Deserialize, Serialize};

use crate::trips::invalid;
use crate::{HistoryEntry, Storage, StorageError};

/// Everything that a person entered, to take to another phone. It is JSON and
/// not the database itself: a file from outside must never be opened as one.
#[derive(Debug, Serialize, Deserialize)]
pub struct Backup {
    app: App,
    format: u32,
    created_at_ms: i64,
    settings: BTreeMap<String, String>,
    places: Vec<SavedPlace>,
    trips: Vec<TripBackup>,
}

/// Tells our files from any other JSON.
#[derive(Debug, Serialize, Deserialize)]
enum App {
    #[serde(rename = "miles-and-memories")]
    MilesAndMemories,
}

#[derive(Debug, Serialize, Deserialize)]
struct TripBackup {
    trip: Trip,
    members: Vec<Member>,
    activities: Vec<Activity>,
    expenses: Vec<Expense>,
    payments: Vec<Payment>,
    /// Oldest first.
    history: Vec<HistoryEntry>,
}

/// What a restore added. What was there already stayed as it was.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Restored {
    pub trips: usize,
    pub places: usize,
}

impl Backup {
    /// Changes when an older app could no longer read the file. Since 2 an
    /// activity may have no day.
    const FORMAT: u32 = 2;

    pub fn to_json(&self) -> Result<Vec<u8>, StorageError> {
        serde_json::to_vec(self).map_err(invalid)
    }

    pub fn from_json(json: &[u8]) -> Result<Self, StorageError> {
        #[derive(Deserialize)]
        struct Header {
            #[serde(rename = "app")]
            _app: App,
            format: u32,
        }
        // The header first: a newer file may not have the rest as we know it.
        let header: Header = serde_json::from_slice(json).map_err(invalid)?;
        if header.format > Self::FORMAT {
            return Err(StorageError::NewerSchema { found: header.format, known: Self::FORMAT });
        }
        serde_json::from_slice(json).map_err(invalid)
    }
}

/// Settings that mean nothing on another phone, or are nobody else's business.
fn stays_here(name: &str) -> bool {
    name.starts_with("phone.")
}

impl Storage {
    pub fn back_up(&self, now_ms: i64) -> Result<Backup, StorageError> {
        // One transaction, so that everything is from the same moment.
        self.atomically(|storage| {
            let trips = storage.trips()?.into_iter().map(|trip| {
                let mut history = storage.expense_history(trip.id)?;
                history.reverse();
                Ok(TripBackup {
                    members: storage.members(trip.id)?,
                    activities: storage.activities(trip.id)?,
                    expenses: storage.expenses(trip.id)?,
                    payments: storage.payments(trip.id)?,
                    history,
                    trip,
                })
            });
            Ok(Backup {
                app: App::MilesAndMemories,
                format: Backup::FORMAT,
                created_at_ms: now_ms,
                settings: storage.settings()?.into_iter().filter(|(name, _)| !stays_here(name)).collect(),
                places: storage.places()?,
                trips: trips.collect::<Result<_, StorageError>>()?,
            })
        })
    }

    /// Adds what this phone doesn't have: all of it, or nothing if any of it is
    /// invalid. A trip that is here already stays as it is, also where the
    /// backup differs.
    pub fn restore(&self, backup: &Backup) -> Result<Restored, StorageError> {
        self.atomically(|storage| {
            let mut restored = Restored::default();
            let here = storage.settings()?;
            for (name, value) in
                backup.settings.iter().filter(|(name, _)| !here.contains_key(*name) && !stays_here(name))
            {
                storage.set_setting(name, value)?;
            }
            let here = storage.places()?;
            for place in backup.places.iter().filter(|place| here.iter().all(|known| known.id != place.id)) {
                storage.save_place(place)?;
                restored.places += 1;
            }
            let here = storage.trips()?;
            for trip in backup.trips.iter().filter(|new| here.iter().all(|known| known.id != new.trip.id)) {
                storage.restore_trip(trip)?;
                restored.trips += 1;
            }
            Ok(restored)
        })
    }

    fn restore_trip(&self, backup: &TripBackup) -> Result<(), StorageError> {
        let id = backup.trip.id;
        let own = backup.members.iter().all(|member| member.trip == id)
            && backup.activities.iter().all(|activity| activity.trip == id)
            && backup.expenses.iter().all(|expense| expense.trip == id)
            && backup.payments.iter().all(|payment| payment.trip == id)
            && backup.history.iter().all(|entry| entry.expense.trip == id);
        if !own {
            return Err(invalid("a trip holds something of another trip"));
        }
        self.create_trip(&backup.trip, &backup.members, &backup.activities)?;
        backup.expenses.iter().try_for_each(|expense| self.write_expense(expense).map(drop))?;
        backup.payments.iter().try_for_each(|payment| self.save_payment(payment))?;
        backup.history.iter().try_for_each(|entry| self.record(&entry.expense, entry.change, entry.at_ms))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::trips::tests::{expense, with_trip};
    use mm_domain::Coordinate;

    fn json(storage: &Storage) -> serde_json::Value {
        serde_json::from_slice(&storage.back_up(0).unwrap().to_json().unwrap()).unwrap()
    }

    fn read(json: &serde_json::Value) -> Result<Backup, StorageError> {
        Backup::from_json(json.to_string().as_bytes())
    }

    fn idea(trip: &Trip) -> Activity {
        let json = serde_json::json!({
            "id": "0193f0a0-0000-7000-8000-000000000009", "trip": trip.id, "day": null, "position": 0,
            "title": "Dudhsagar", "notes": "", "start": null, "end": null, "travel_minutes": null, "place": null,
            "estimated_cost": null,
        });
        // As in a file from before stops had a kind.
        serde_json::from_value(json).unwrap()
    }

    fn full() -> Storage {
        let (storage, trip, members) = with_trip();
        let mut dinner = expense(&trip, &members);
        storage.save_expense(&dinner, 1).unwrap();
        dinner.title = "Late dinner".into();
        storage.save_expense(&dinner, 2).unwrap();
        storage.save_activity(&idea(&trip), &trip).unwrap();
        storage.save_place(&SavedPlace::new("Fort", Coordinate::new(15.5, 73.8).unwrap(), 3).unwrap()).unwrap();
        storage.set_setting("currency", "INR").unwrap();
        storage.set_setting("phone.voice", "en-in-x").unwrap();
        storage
    }

    #[test]
    fn a_new_phone_gets_everything_back() {
        let old = full();
        let new = Storage::in_memory().unwrap();
        assert_eq!(new.restore(&read(&json(&old)).unwrap()).unwrap(), Restored { trips: 1, places: 1 });
        // The history too, and in the same order.
        assert_eq!(json(&new), json(&old));
    }

    #[test]
    fn what_is_on_the_phone_is_never_overwritten() {
        let storage = full();
        let backup = read(&json(&storage)).unwrap();
        let trip = Trip { name: "Renamed since".into(), ..storage.trips().unwrap().remove(0) };
        storage.save_trip(&trip).unwrap();
        storage.set_setting("currency", "EUR").unwrap();
        let before = json(&storage);
        assert_eq!(storage.restore(&backup).unwrap(), Restored::default());
        assert_eq!(json(&storage), before);
    }

    #[test]
    fn a_damaged_backup_changes_nothing() {
        let good = json(&full());
        let damage: [(&str, serde_json::Value); 4] = [
            // Money that doesn't add up, a place off the globe, no name, and a
            // payer who isn't on the trip.
            ("/trips/0/expenses/0/price", 5.into()),
            ("/places/0/position/latitude", 95.into()),
            ("/trips/0/trip/name", "".into()),
            ("/trips/0/expenses/0/payers/0/0", "0193f0a0-0000-7000-8000-000000000000".into()),
        ];
        for (path, value) in damage {
            let mut bad = good.clone();
            *bad.pointer_mut(path).unwrap() = value;
            let phone = Storage::in_memory().unwrap();
            assert!(phone.restore(&read(&bad).unwrap()).is_err(), "{path}");
            assert_eq!(json(&phone), json(&Storage::in_memory().unwrap()), "{path}");
        }
    }

    #[test]
    fn a_backup_cant_reach_into_another_trip() {
        let phone = full();
        let mut stolen = json(&phone);
        // A new trip that claims the activities, members and expenses here.
        let id = serde_json::json!("0193f0a0-0000-7000-8000-000000000001");
        let old = stolen["trips"][0]["trip"]["id"].to_string();
        stolen = serde_json::from_str(&stolen.to_string().replace(&old, &id.to_string())).unwrap();
        let before = json(&phone);
        assert!(phone.restore(&read(&stolen).unwrap()).is_err());
        assert_eq!(json(&phone), before);
    }

    #[test]
    fn other_files_and_newer_backups_are_refused() {
        assert!(matches!(Backup::from_json(b"{\"hello\": 1}"), Err(StorageError::Corrupt(_))));
        assert!(matches!(Backup::from_json(b"\xff\xd8\xff"), Err(StorageError::Corrupt(_))));
        let newer = b"{\"app\": \"miles-and-memories\", \"format\": 3, \"anything\": []}";
        assert!(matches!(Backup::from_json(newer), Err(StorageError::NewerSchema { found: 3, known: 2 })));
    }
}
