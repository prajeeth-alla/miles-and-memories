use std::collections::BTreeMap;

use mm_domain::{
    Activity, ActivityId, Coordinate, Expense, ExpenseId, Member, MemberId, Payment, PaymentId, PlaceKind, Trip, TripId,
};
use rusqlite::{Connection, OptionalExtension, Row, params};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use crate::{Storage, StorageError};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExpenseChange {
    Created,
    Edited,
    Deleted,
}

/// A line of an expense's history, with the expense as it was then.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HistoryEntry {
    pub change: ExpenseChange,
    pub at_ms: i64,
    pub expense: Expense,
}

pub(crate) fn invalid(error: impl std::fmt::Display) -> StorageError {
    StorageError::Corrupt(error.to_string())
}

/// Reads a text column as the domain writes that type in JSON.
pub(crate) fn read<T: DeserializeOwned>(row: &Row<'_>, column: &str) -> Result<T, StorageError> {
    let text: String = row.get(column)?;
    serde_json::from_value(text.into()).map_err(invalid)
}

pub(crate) fn read_optional<T: DeserializeOwned>(row: &Row<'_>, column: &str) -> Result<Option<T>, StorageError> {
    let text: Option<String> = row.get(column)?;
    text.map(|text| serde_json::from_value(text.into()).map_err(invalid)).transpose()
}

/// The text of a value that JSON writes as a string: an ID, a day, a role.
pub(crate) fn text(value: &impl Serialize) -> Result<String, StorageError> {
    match serde_json::to_value(value).map_err(invalid)? {
        serde_json::Value::String(text) => Ok(text),
        other => Err(invalid(format!("{other} is no text"))),
    }
}

pub(crate) fn optional_text(value: Option<&impl Serialize>) -> Result<Option<String>, StorageError> {
    value.map(text).transpose()
}

/// An ID that another trip uses saves nothing, which is no success.
fn of_its_trip(saved: usize) -> Result<(), StorageError> {
    if saved > 0 { Ok(()) } else { Err(invalid("an ID belongs to another trip")) }
}

/// Runs a query and reads each row.
pub(crate) fn all<T>(
    connection: &Connection,
    sql: &str,
    parameters: impl rusqlite::Params,
    read: impl Fn(&Row<'_>) -> Result<T, StorageError>,
) -> Result<Vec<T>, StorageError> {
    let mut statement = connection.prepare_cached(sql)?;
    let mut rows = statement.query(parameters)?;
    let mut found = Vec::new();
    while let Some(row) = rows.next()? {
        found.push(read(row)?);
    }
    Ok(found)
}

// MARK: Trips

impl Storage {
    pub fn save_trip(&self, trip: &Trip) -> Result<(), StorageError> {
        trip.validate().map_err(invalid)?;
        self.connection.execute(
            "INSERT INTO trips (id, name, description, start_day, end_day, currency, budget, archived, created_at_ms)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
             ON CONFLICT (id) DO UPDATE SET name = excluded.name, description = excluded.description,
                 start_day = excluded.start_day, end_day = excluded.end_day, currency = excluded.currency,
                 budget = excluded.budget, archived = excluded.archived",
            params![
                text(&trip.id)?,
                trip.name,
                trip.description,
                text(&trip.start)?,
                text(&trip.end)?,
                trip.currency.code(),
                trip.budget,
                trip.archived,
                trip.created_at_ms
            ],
        )?;
        Ok(())
    }

    /// Saves a new trip with its first members and plan: all or nothing.
    pub fn create_trip(&self, trip: &Trip, members: &[Member], plan: &[Activity]) -> Result<(), StorageError> {
        self.atomically(|storage| {
            storage.save_trip(trip)?;
            members.iter().try_for_each(|member| storage.save_member(member))?;
            plan.iter().try_for_each(|activity| storage.save_activity(activity, trip))
        })
    }

    /// In the order of their first day.
    pub fn trips(&self) -> Result<Vec<Trip>, StorageError> {
        all(&self.connection, "SELECT * FROM trips ORDER BY start_day, id", [], |row| {
            Ok(Trip {
                id: read(row, "id")?,
                name: row.get("name")?,
                description: row.get("description")?,
                start: read(row, "start_day")?,
                end: read(row, "end_day")?,
                currency: read(row, "currency")?,
                budget: row.get("budget")?,
                archived: row.get("archived")?,
                created_at_ms: row.get("created_at_ms")?,
            })
        })
    }

    /// Deletes a trip and all that belongs to it.
    pub fn delete_trip(&self, id: TripId) -> Result<bool, StorageError> {
        Ok(self.connection.execute("DELETE FROM trips WHERE id = ?1", [id.to_string()])? > 0)
    }

    /// All of `action` or nothing. Within another one it is a part of that.
    pub(crate) fn atomically<T>(
        &self,
        action: impl FnOnce(&Self) -> Result<T, StorageError>,
    ) -> Result<T, StorageError> {
        if !self.connection.is_autocommit() {
            return action(self);
        }
        // Rolls back when it is dropped without a commit.
        let transaction = self.connection.unchecked_transaction()?;
        let result = action(self)?;
        transaction.commit()?;
        Ok(result)
    }
}

// MARK: Members

impl Storage {
    pub fn save_member(&self, member: &Member) -> Result<(), StorageError> {
        member.validate().map_err(invalid)?;
        let saved = self.connection.execute(
            "INSERT INTO members (id, trip_id, name, role, has_left) VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT (id) DO UPDATE SET name = excluded.name, role = excluded.role, has_left = excluded.has_left
                 WHERE trip_id = excluded.trip_id",
            params![text(&member.id)?, text(&member.trip)?, member.name, text(&member.role)?, member.left],
        )?;
        of_its_trip(saved)
    }

    /// In the order in which they joined, with those who left.
    pub fn members(&self, trip: TripId) -> Result<Vec<Member>, StorageError> {
        all(&self.connection, "SELECT * FROM members WHERE trip_id = ?1 ORDER BY id", [trip.to_string()], |row| {
            Ok(Member {
                id: read(row, "id")?,
                trip: read(row, "trip_id")?,
                name: row.get("name")?,
                role: read(row, "role")?,
                left: row.get("has_left")?,
            })
        })
    }

    /// Takes a member off the trip. One that an expense or a payment names
    /// stays, marked as having left, so that no balance changes.
    pub fn remove_member(&self, id: MemberId) -> Result<(), StorageError> {
        self.atomically(|storage| {
            let named: bool = storage.connection.query_row(
                "SELECT EXISTS (SELECT 1 FROM expense_payers WHERE member_id = ?1)
                     OR EXISTS (SELECT 1 FROM expense_shares WHERE member_id = ?1)
                     OR EXISTS (SELECT 1 FROM payments WHERE from_member_id = ?1 OR to_member_id = ?1)",
                [id.to_string()],
                |row| row.get(0),
            )?;
            let sql = if named {
                "UPDATE members SET has_left = 1 WHERE id = ?1"
            } else {
                "DELETE FROM members WHERE id = ?1"
            };
            storage.connection.execute(sql, [id.to_string()])?;
            Ok(())
        })
    }
}

// MARK: Activities

impl Storage {
    pub fn save_activity(&self, activity: &Activity, trip: &Trip) -> Result<(), StorageError> {
        activity.validate(trip).map_err(invalid)?;
        let saved = self.connection.execute(
            "INSERT INTO activities (id, trip_id, day, position, title, notes, start_time, end_time, travel_minutes,
                 latitude, longitude, estimated_cost, kind, place_name, address, done)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16)
             ON CONFLICT (id) DO UPDATE SET day = excluded.day, position = excluded.position, title = excluded.title,
                 notes = excluded.notes, start_time = excluded.start_time, end_time = excluded.end_time,
                 travel_minutes = excluded.travel_minutes, latitude = excluded.latitude,
                 longitude = excluded.longitude, estimated_cost = excluded.estimated_cost, kind = excluded.kind,
                 place_name = excluded.place_name, address = excluded.address, done = excluded.done
                 WHERE trip_id = excluded.trip_id",
            params![
                text(&activity.id)?,
                text(&activity.trip)?,
                optional_text(activity.day.as_ref())?,
                activity.position,
                activity.title,
                activity.notes,
                optional_text(activity.start.as_ref())?,
                optional_text(activity.end.as_ref())?,
                activity.travel_minutes,
                activity.place.map(Coordinate::latitude),
                activity.place.map(Coordinate::longitude),
                activity.estimated_cost,
                activity.kind.key(),
                activity.place_name,
                activity.address,
                activity.done
            ],
        )?;
        of_its_trip(saved)
    }

    /// Ideas first, then by day, in the order that people gave them.
    pub fn activities(&self, trip: TripId) -> Result<Vec<Activity>, StorageError> {
        let sql = "SELECT * FROM activities WHERE trip_id = ?1 ORDER BY day, position, id";
        all(&self.connection, sql, [trip.to_string()], |row| {
            let place: (Option<f64>, Option<f64>) = (row.get("latitude")?, row.get("longitude")?);
            Ok(Activity {
                id: read(row, "id")?,
                trip: read(row, "trip_id")?,
                day: read_optional(row, "day")?,
                position: row.get("position")?,
                title: row.get("title")?,
                notes: row.get("notes")?,
                start: read_optional(row, "start_time")?,
                end: read_optional(row, "end_time")?,
                travel_minutes: row.get("travel_minutes")?,
                place: match place {
                    (Some(latitude), Some(longitude)) => Some(Coordinate::new(latitude, longitude).map_err(invalid)?),
                    _ => None,
                },
                estimated_cost: row.get("estimated_cost")?,
                kind: PlaceKind::from_key(&row.get::<_, String>("kind")?),
                place_name: row.get("place_name")?,
                address: row.get("address")?,
                done: row.get("done")?,
            })
        })
    }

    /// Gives the activities of a day the order of `ids`.
    pub fn reorder_activities(&self, ids: &[ActivityId]) -> Result<(), StorageError> {
        self.atomically(|storage| {
            for (position, id) in (0_i64..).zip(ids) {
                storage
                    .connection
                    .execute("UPDATE activities SET position = ?2 WHERE id = ?1", params![id.to_string(), position])?;
            }
            Ok(())
        })
    }

    pub fn delete_activity(&self, id: ActivityId) -> Result<bool, StorageError> {
        Ok(self.connection.execute("DELETE FROM activities WHERE id = ?1", [id.to_string()])? > 0)
    }
}

// MARK: Expenses and payments

impl Storage {
    /// Saves an expense, its shares and a line of its history together.
    pub fn save_expense(&self, expense: &Expense, now_ms: i64) -> Result<(), StorageError> {
        self.atomically(|storage| {
            let change = storage.write_expense(expense)?;
            storage.record(expense, change, now_ms)
        })
    }

    /// Saves an expense without a line in its history, which it returns.
    pub(crate) fn write_expense(&self, expense: &Expense) -> Result<ExpenseChange, StorageError> {
        expense.validate().map_err(invalid)?;
        self.atomically(|storage| {
            let id = text(&expense.id)?;
            let trip = text(&expense.trip)?;
            let known: bool = storage.connection.query_row(
                "SELECT EXISTS (SELECT 1 FROM expenses WHERE id = ?1)",
                [&id],
                |row| row.get(0),
            )?;
            let saved = storage.connection.execute(
                "INSERT INTO expenses (id, trip_id, title, category, day, currency, price, tax, tip, split, created_at_ms)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)
                 ON CONFLICT (id) DO UPDATE SET title = excluded.title, category = excluded.category, day = excluded.day,
                     currency = excluded.currency, price = excluded.price, tax = excluded.tax, tip = excluded.tip,
                     split = excluded.split
                 WHERE trip_id = excluded.trip_id",
                params![
                    id,
                    trip,
                    expense.title,
                    text(&expense.category)?,
                    text(&expense.day)?,
                    expense.currency.code(),
                    expense.price,
                    expense.tax,
                    expense.tip,
                    serde_json::to_string(&expense.split).map_err(invalid)?,
                    expense.created_at_ms
                ],
            )?;
            of_its_trip(saved)?;
            for table in ["expense_payers", "expense_shares"] {
                storage.connection.execute(&format!("DELETE FROM {table} WHERE expense_id = ?1"), [&id])?;
            }
            let payers = expense.payers.iter().map(|(member, amount)| ("expense_payers", member, amount));
            let shares = expense.shares.iter().map(|(member, amount)| ("expense_shares", member, amount));
            for (table, member, amount) in payers.chain(shares) {
                storage.connection.execute(
                    &format!("INSERT INTO {table} (trip_id, expense_id, member_id, amount) VALUES (?1, ?2, ?3, ?4)"),
                    params![trip, id, member.to_string(), amount],
                )?;
            }
            Ok(if known { ExpenseChange::Edited } else { ExpenseChange::Created })
        })
    }

    pub fn delete_expense(&self, expense: &Expense, now_ms: i64) -> Result<bool, StorageError> {
        self.atomically(|storage| {
            let deleted =
                storage.connection.execute("DELETE FROM expenses WHERE id = ?1", [expense.id.to_string()])? > 0;
            if deleted {
                storage.record(expense, ExpenseChange::Deleted, now_ms)?;
            }
            Ok(deleted)
        })
    }

    pub(crate) fn record(&self, expense: &Expense, change: ExpenseChange, now_ms: i64) -> Result<(), StorageError> {
        let json = serde_json::to_string(expense).map_err(invalid)?;
        self.connection.execute(
            "INSERT INTO expense_history (trip_id, expense_id, change, at_ms, expense) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![expense.trip.to_string(), expense.id.to_string(), text(&change)?, now_ms, json],
        )?;
        Ok(())
    }

    /// Latest day first.
    pub fn expenses(&self, trip: TripId) -> Result<Vec<Expense>, StorageError> {
        let sql = "SELECT * FROM expenses WHERE trip_id = ?1 ORDER BY day DESC, id DESC";
        all(&self.connection, sql, [trip.to_string()], |row| {
            let id: ExpenseId = read(row, "id")?;
            let split: String = row.get("split")?;
            Ok(Expense {
                id,
                trip: read(row, "trip_id")?,
                title: row.get("title")?,
                category: read(row, "category")?,
                day: read(row, "day")?,
                currency: read(row, "currency")?,
                price: row.get("price")?,
                tax: row.get("tax")?,
                tip: row.get("tip")?,
                payers: self.amounts("expense_payers", id)?,
                split: serde_json::from_str(&split).map_err(invalid)?,
                shares: self.amounts("expense_shares", id)?.into_iter().collect(),
                created_at_ms: row.get("created_at_ms")?,
            })
        })
    }

    fn amounts(&self, table: &str, expense: ExpenseId) -> Result<Vec<(MemberId, i64)>, StorageError> {
        let sql = format!("SELECT member_id, amount FROM {table} WHERE expense_id = ?1 ORDER BY member_id");
        all(&self.connection, &sql, [expense.to_string()], |row| Ok((read(row, "member_id")?, row.get("amount")?)))
    }

    /// All changes to a trip's expenses, latest first.
    pub fn expense_history(&self, trip: TripId) -> Result<Vec<HistoryEntry>, StorageError> {
        let sql = "SELECT change, at_ms, expense FROM expense_history WHERE trip_id = ?1 ORDER BY id DESC";
        all(&self.connection, sql, [trip.to_string()], |row| {
            let expense: String = row.get("expense")?;
            Ok(HistoryEntry {
                change: read(row, "change")?,
                at_ms: row.get("at_ms")?,
                expense: serde_json::from_str(&expense).map_err(invalid)?,
            })
        })
    }

    pub fn save_payment(&self, payment: &Payment) -> Result<(), StorageError> {
        payment.validate().map_err(invalid)?;
        self.connection.execute(
            "INSERT INTO payments (id, trip_id, from_member_id, to_member_id, currency, amount, day, created_at_ms)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                text(&payment.id)?,
                text(&payment.trip)?,
                text(&payment.from)?,
                text(&payment.to)?,
                payment.currency.code(),
                payment.amount,
                text(&payment.day)?,
                payment.created_at_ms
            ],
        )?;
        Ok(())
    }

    pub fn delete_payment(&self, id: PaymentId) -> Result<bool, StorageError> {
        Ok(self.connection.execute("DELETE FROM payments WHERE id = ?1", [id.to_string()])? > 0)
    }

    /// Latest day first.
    pub fn payments(&self, trip: TripId) -> Result<Vec<Payment>, StorageError> {
        let sql = "SELECT * FROM payments WHERE trip_id = ?1 ORDER BY day DESC, id DESC";
        all(&self.connection, sql, [trip.to_string()], |row| {
            Ok(Payment {
                id: read(row, "id")?,
                trip: read(row, "trip_id")?,
                from: read(row, "from_member_id")?,
                to: read(row, "to_member_id")?,
                currency: read(row, "currency")?,
                amount: row.get("amount")?,
                day: read(row, "day")?,
                created_at_ms: row.get("created_at_ms")?,
            })
        })
    }
}

impl Storage {
    pub fn setting(&self, name: &str) -> Result<Option<String>, StorageError> {
        let found = self.connection.query_row("SELECT value FROM settings WHERE name = ?1", [name], |row| row.get(0));
        Ok(found.optional()?)
    }

    pub(crate) fn settings(&self) -> Result<BTreeMap<String, String>, StorageError> {
        let rows = all(&self.connection, "SELECT name, value FROM settings", [], |row| Ok((row.get(0)?, row.get(1)?)))?;
        Ok(rows.into_iter().collect())
    }

    pub fn set_setting(&self, name: &str, value: &str) -> Result<(), StorageError> {
        self.connection.execute(
            "INSERT INTO settings (name, value) VALUES (?1, ?2) ON CONFLICT (name) DO UPDATE SET value = excluded.value",
            [name, value],
        )?;
        Ok(())
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use mm_domain::{Category, Role, ledger};

    use super::*;

    fn trip() -> Trip {
        Trip {
            id: TripId::generate(),
            name: "గోవా".into(),
            description: "Beaches".into(),
            start: "2027-02-27".parse().unwrap(),
            end: "2027-03-02".parse().unwrap(),
            currency: "INR".parse().unwrap(),
            budget: Some(5_000_000),
            archived: false,
            created_at_ms: 7,
        }
    }

    fn member(trip: &Trip, name: &str, role: Role) -> Member {
        Member { id: MemberId::generate(), trip: trip.id, name: name.into(), role, left: false }
    }

    pub(crate) fn expense(trip: &Trip, members: &[Member]) -> Expense {
        let everyone: Vec<_> = members.iter().map(|member| member.id).collect();
        let mut expense = Expense {
            id: ExpenseId::generate(),
            trip: trip.id,
            title: "Dinner".into(),
            category: Category::Food,
            day: trip.start,
            currency: trip.currency,
            price: 100_001,
            tax: 5_000,
            tip: 0,
            payers: vec![(everyone[0], 105_001)],
            split: serde_json::from_value(serde_json::json!({ "equal": everyone })).unwrap(),
            shares: Default::default(),
            created_at_ms: 8,
        };
        expense.divide().unwrap();
        expense
    }

    pub(crate) fn with_trip() -> (Storage, Trip, Vec<Member>) {
        let storage = Storage::in_memory().unwrap();
        let trip = trip();
        let members = vec![member(&trip, "Asha", Role::Owner), member(&trip, "Ben", Role::Participant)];
        storage.create_trip(&trip, &members, &[]).unwrap();
        (storage, trip, members)
    }

    #[test]
    fn everything_reads_back_as_it_was_saved() {
        let (storage, trip, members) = with_trip();
        let activity = Activity {
            id: ActivityId::generate(),
            trip: trip.id,
            day: Some(trip.end),
            position: 3,
            title: "Fort Aguada".into(),
            notes: "Bring water".into(),
            start: Some("09:30:00".parse().unwrap()),
            end: Some("11:00:00".parse().unwrap()),
            travel_minutes: Some(25),
            place: Some(Coordinate::new(15.4989, 73.7655).unwrap()),
            estimated_cost: Some(20_000),
            kind: PlaceKind::Sight,
            place_name: "Aguada Fort".into(),
            address: "Candolim".into(),
            done: true,
        };
        storage.save_activity(&activity, &trip).unwrap();
        let idea = Activity { id: ActivityId::generate(), day: None, place: None, done: false, ..activity.clone() };
        storage.save_activity(&idea, &trip).unwrap();
        let expense = expense(&trip, &members);
        storage.save_expense(&expense, 9).unwrap();
        let payment = Payment {
            id: PaymentId::generate(),
            trip: trip.id,
            from: members[1].id,
            to: members[0].id,
            currency: trip.currency,
            amount: 1_000,
            day: trip.start,
            created_at_ms: 10,
        };
        storage.save_payment(&payment).unwrap();

        assert_eq!(storage.trips().unwrap(), std::slice::from_ref(&trip));
        assert_eq!(storage.members(trip.id).unwrap(), members);
        assert_eq!(storage.activities(trip.id).unwrap(), [idea, activity]);
        assert_eq!(storage.expenses(trip.id).unwrap(), [expense]);
        assert_eq!(storage.payments(trip.id).unwrap(), [payment]);
        let ledger = ledger(&storage.expenses(trip.id).unwrap(), &storage.payments(trip.id).unwrap());
        assert_eq!(ledger.balances()[&trip.currency].values().sum::<i64>(), 0);
    }

    #[test]
    fn an_expense_keeps_its_history_and_its_shares() {
        let (storage, trip, members) = with_trip();
        let mut dinner = expense(&trip, &members);
        storage.save_expense(&dinner, 1).unwrap();
        // A third person joins: the old dinner is not theirs.
        storage.save_member(&member(&trip, "Chen", Role::Guest)).unwrap();
        assert_eq!(storage.expenses(trip.id).unwrap()[0].shares.len(), 2);

        dinner.title = "Late dinner".into();
        storage.save_expense(&dinner, 2).unwrap();
        assert!(storage.delete_expense(&dinner, 3).unwrap());
        assert!(!storage.delete_expense(&dinner, 4).unwrap());
        let history = storage.expense_history(trip.id).unwrap();
        let changes: Vec<_> = history.iter().map(|entry| (entry.change, entry.at_ms)).collect();
        assert_eq!(changes, [(ExpenseChange::Deleted, 3), (ExpenseChange::Edited, 2), (ExpenseChange::Created, 1)]);
        assert_eq!(history[2].expense.title, "Dinner");
    }

    #[test]
    fn a_member_with_expenses_leaves_without_a_trace_lost() {
        let (storage, trip, members) = with_trip();
        let idle = member(&trip, "Dev", Role::Guest);
        storage.save_member(&idle).unwrap();
        storage.save_expense(&expense(&trip, &members), 1).unwrap();
        storage.remove_member(members[1].id).unwrap();
        storage.remove_member(idle.id).unwrap();
        let left: Vec<_> = storage.members(trip.id).unwrap().into_iter().map(|m| (m.name, m.left)).collect();
        assert_eq!(left, [("Asha".to_owned(), false), ("Ben".to_owned(), true)]);
    }

    #[test]
    fn a_strangers_share_saves_nothing_at_all() {
        let (storage, trip, mut members) = with_trip();
        let other = Trip { id: TripId::generate(), ..trip.clone() };
        members.push(member(&other, "Stranger", Role::Owner));
        storage.create_trip(&other, &members[2..], &[]).unwrap();
        assert!(storage.save_expense(&expense(&trip, &members), 1).is_err());
        assert_eq!(storage.expenses(trip.id).unwrap(), []);
        assert_eq!(storage.expense_history(trip.id).unwrap(), []);
    }

    #[test]
    fn settings_remember_the_last_value() {
        let storage = Storage::in_memory().unwrap();
        assert_eq!(storage.setting("currency").unwrap(), None);
        storage.set_setting("currency", "INR").unwrap();
        storage.set_setting("currency", "EUR").unwrap();
        assert_eq!(storage.setting("currency").unwrap().as_deref(), Some("EUR"));
    }

    #[test]
    fn a_deleted_trip_takes_everything_with_it() {
        let (storage, trip, members) = with_trip();
        storage.save_expense(&expense(&trip, &members), 1).unwrap();
        assert!(storage.delete_trip(trip.id).unwrap());
        assert_eq!(storage.trips().unwrap(), []);
        assert_eq!(storage.members(trip.id).unwrap(), []);
        assert_eq!(storage.expense_history(trip.id).unwrap(), []);
    }

    #[test]
    fn activities_take_the_order_people_give_them() {
        let (storage, trip, _) = with_trip();
        let ids: Vec<_> = ["Breakfast", "Beach", "Market"]
            .map(|title| {
                let id = ActivityId::generate();
                let activity = Activity {
                    id,
                    trip: trip.id,
                    day: Some(trip.start),
                    position: 0,
                    title: title.into(),
                    notes: String::new(),
                    start: None,
                    end: None,
                    travel_minutes: None,
                    place: None,
                    estimated_cost: None,
                    kind: PlaceKind::Other,
                    place_name: String::new(),
                    address: String::new(),
                    done: false,
                };
                storage.save_activity(&activity, &trip).unwrap();
                id
            })
            .into();
        storage.reorder_activities(&[ids[2], ids[0], ids[1]]).unwrap();
        let titles: Vec<_> = storage.activities(trip.id).unwrap().into_iter().map(|a| a.title).collect();
        assert_eq!(titles, ["Market", "Breakfast", "Beach"]);
    }
}
