use jiff::civil::{Date, Time};
use mm_expense_engine::{MAX_AMOUNT, Minor};
use serde::{Deserialize, Serialize};

use crate::{ActivityId, Coordinate, Currency, MemberId, PlaceKind, TripId};

const MAX_NAME: usize = 120;
const MAX_NOTES: usize = 10_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum TripError {
    #[error("a name is missing")]
    EmptyName,
    #[error("a name or a note is too long")]
    TooLong,
    #[error("a trip ends on or after the day it starts, and within {} days", Trip::MAX_DAYS)]
    Dates,
    #[error("an amount is negative or too large")]
    Amount,
    #[error("an activity ends after it starts")]
    Times,
    #[error("the day is outside the trip")]
    OutsideTrip,
    #[error("there is nothing in it")]
    Nothing,
}

/// A name without the space around it, or why it can't be one.
pub fn name(text: &str) -> Result<String, TripError> {
    let text = text.trim();
    match text.chars().count() {
        0 => Err(TripError::EmptyName),
        1..=MAX_NAME => Ok(text.to_owned()),
        _ => Err(TripError::TooLong),
    }
}

/// Like a name, but it may be empty.
pub(crate) fn short(text: &str) -> Result<(), TripError> {
    if text.chars().count() > MAX_NAME { Err(TripError::TooLong) } else { Ok(()) }
}

pub(crate) fn notes(text: &str) -> Result<(), TripError> {
    if text.chars().count() > MAX_NOTES { Err(TripError::TooLong) } else { Ok(()) }
}

fn amount(amount: Option<Minor>) -> Result<(), TripError> {
    if amount.is_none_or(|amount| (0..=MAX_AMOUNT).contains(&amount)) { Ok(()) } else { Err(TripError::Amount) }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Trip {
    pub id: TripId,
    pub name: String,
    pub description: String,
    pub start: Date,
    pub end: Date,
    /// What budgets and estimates are in. Expenses have their own.
    pub currency: Currency,
    pub budget: Option<Minor>,
    pub archived: bool,
    pub created_at_ms: i64,
}

impl Trip {
    pub const MAX_DAYS: i32 = 366;

    /// Checks a trip wherever it comes from: a form, a file or the network.
    pub fn validate(&self) -> Result<(), TripError> {
        name(&self.name)?;
        notes(&self.description)?;
        amount(self.budget)?;
        if (1..=Self::MAX_DAYS).contains(&self.days()) { Ok(()) } else { Err(TripError::Dates) }
    }

    /// Both the first and the last day count.
    #[must_use]
    pub fn days(&self) -> i32 {
        self.start.duration_until(self.end).as_hours() as i32 / 24 + if self.end < self.start { 0 } else { 1 }
    }

    pub fn dates(&self) -> impl Iterator<Item = Date> + use<> {
        self.start.series(jiff::Span::new().days(1)).take(self.days().clamp(0, Self::MAX_DAYS) as usize)
    }

    #[must_use]
    pub fn phase(&self, today: Date) -> Phase {
        if today < self.start {
            Phase::Upcoming
        } else if today > self.end {
            Phase::Past
        } else {
            Phase::Ongoing
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Upcoming,
    Ongoing,
    Past,
}

/// What a member may do, from most to least. A guest has no account.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    Owner,
    Administrator,
    Editor,
    Participant,
    Guest,
}

/// A person on a trip. One who leaves stays in the list, because expenses
/// refer to them.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Member {
    pub id: MemberId,
    pub trip: TripId,
    pub name: String,
    pub role: Role,
    pub left: bool,
}

impl Member {
    pub fn validate(&self) -> Result<(), TripError> {
        name(&self.name).map(drop)
    }
}

/// Something planned for a day of the trip, or an idea that has no day yet.
/// The later fields are missing in older backups.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Activity {
    pub id: ActivityId,
    pub trip: TripId,
    pub day: Option<Date>,
    /// The order within the day, which only people change.
    pub position: i64,
    pub title: String,
    pub notes: String,
    pub start: Option<Time>,
    pub end: Option<Time>,
    /// From the activity before it, as people entered it.
    pub travel_minutes: Option<u32>,
    pub place: Option<Coordinate>,
    pub estimated_cost: Option<Minor>,
    #[serde(default)]
    pub kind: PlaceKind,
    /// What the place is called, or empty.
    #[serde(default)]
    pub place_name: String,
    #[serde(default)]
    pub address: String,
    #[serde(default)]
    pub done: bool,
}

impl Activity {
    pub fn validate(&self, trip: &Trip) -> Result<(), TripError> {
        name(&self.title)?;
        notes(&self.notes)?;
        amount(self.estimated_cost)?;
        notes(&self.place_name)?;
        notes(&self.address)?;
        if self.day.is_some_and(|day| !(trip.start..=trip.end).contains(&day)) {
            return Err(TripError::OutsideTrip);
        }
        match (self.start, self.end) {
            (Some(start), Some(end)) if end <= start => Err(TripError::Times),
            (None, Some(_)) => Err(TripError::Times),
            _ => Ok(()),
        }
    }
}

/// Why a day's plan can't work. The app shows it, and changes nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Conflict {
    /// The second starts before the first has ended.
    Overlap(ActivityId, ActivityId),
    /// There is less time between the two than the way takes.
    TooFar { from: ActivityId, to: ActivityId, minutes_short: i64 },
}

/// Finds the conflicts among one day's activities. Those without a time can't
/// have any. `way` knows the minutes between two of them, where nobody entered
/// any.
#[must_use]
pub fn conflicts(activities: &[Activity], way: impl Fn(&Activity, &Activity) -> Option<u32>) -> Vec<Conflict> {
    let mut timed: Vec<_> = activities.iter().filter_map(|a| Some((a.start?, a.end.or(a.start)?, a))).collect();
    timed.sort_by_key(|(start, end, a)| (*start, *end, a.position));
    let mut conflicts = Vec::new();
    // The activity that ends last so far, which isn't always the one before.
    let mut latest: Option<(Time, &Activity)> = None;
    for (start, end, activity) in timed {
        if let Some((busy_until, before)) = latest {
            let gap = busy_until.duration_until(start).as_mins();
            if start < busy_until {
                conflicts.push(Conflict::Overlap(before.id, activity.id));
            } else {
                let needed = activity.travel_minutes.or_else(|| way(before, activity)).map(i64::from);
                if let Some(needed) = needed.filter(|needed| *needed > gap) {
                    conflicts.push(Conflict::TooFar { from: before.id, to: activity.id, minutes_short: needed - gap });
                }
            }
        }
        if latest.is_none_or(|(busy_until, _)| end >= busy_until) {
            latest = Some((end, activity));
        }
    }
    conflicts
}

#[cfg(test)]
mod tests {
    use jiff::civil::{date, time};

    use super::*;

    fn trip() -> Trip {
        Trip {
            id: TripId::generate(),
            name: "Goa".into(),
            description: String::new(),
            start: date(2027, 2, 27),
            end: date(2027, 3, 2),
            currency: "INR".parse().unwrap(),
            budget: Some(5_000_000),
            archived: false,
            created_at_ms: 0,
        }
    }

    fn activity(start: i8, end: i8, travel_minutes: Option<u32>) -> Activity {
        Activity {
            id: ActivityId::generate(),
            trip: TripId::generate(),
            day: Some(date(2027, 2, 27)),
            position: 0,
            title: "Fort Aguada".into(),
            notes: String::new(),
            start: Some(time(start, 0, 0, 0)),
            end: Some(time(end, 0, 0, 0)),
            travel_minutes,
            place: None,
            estimated_cost: None,
            kind: PlaceKind::Sight,
            place_name: String::new(),
            address: String::new(),
            done: false,
        }
    }

    #[test]
    fn a_trip_counts_its_first_and_last_day() {
        let trip = trip();
        assert_eq!(trip.days(), 4);
        assert_eq!(trip.dates().last(), Some(date(2027, 3, 2)));
        assert_eq!(Trip { end: trip.start, ..trip.clone() }.days(), 1);
        assert_eq!(trip.phase(date(2027, 2, 26)), Phase::Upcoming);
        assert_eq!(trip.phase(date(2027, 3, 2)), Phase::Ongoing);
        assert_eq!(trip.phase(date(2027, 3, 3)), Phase::Past);
    }

    #[test]
    fn impossible_trips_are_refused() {
        assert_eq!(trip().validate(), Ok(()));
        assert_eq!(Trip { end: date(2027, 2, 26), ..trip() }.validate(), Err(TripError::Dates));
        assert_eq!(Trip { end: date(2029, 1, 1), ..trip() }.validate(), Err(TripError::Dates));
        assert_eq!(Trip { name: " ".into(), ..trip() }.validate(), Err(TripError::EmptyName));
        assert_eq!(Trip { budget: Some(-1), ..trip() }.validate(), Err(TripError::Amount));
    }

    #[test]
    fn an_activity_belongs_to_a_day_of_the_trip() {
        assert_eq!(activity(9, 10, None).validate(&trip()), Ok(()));
        assert_eq!(activity(10, 9, None).validate(&trip()), Err(TripError::Times));
        let late = Activity { day: Some(date(2027, 3, 3)), ..activity(9, 10, None) };
        assert_eq!(late.validate(&trip()), Err(TripError::OutsideTrip));
        assert_eq!(Activity { day: None, ..late }.validate(&trip()), Ok(()));
    }

    #[test]
    fn overlaps_and_short_ways_are_found() {
        let (fort, lunch, beach) = (activity(9, 13, None), activity(12, 13, None), activity(14, 16, Some(90)));
        let unknown = |_: &Activity, _: &Activity| None;
        let found = conflicts(&[beach.clone(), lunch.clone(), fort.clone()], unknown);
        assert_eq!(found[0], Conflict::Overlap(fort.id, lunch.id));
        assert!(matches!(found[1], Conflict::TooFar { to, minutes_short: 30, .. } if to == beach.id));
        let one_by_one = [activity(9, 10, None), activity(10, 11, None)];
        assert_eq!(conflicts(&one_by_one, unknown), []);
        // What people entered counts more than what a service found.
        assert_eq!(conflicts(&one_by_one, |_, _| Some(20)).len(), 1);
        assert_eq!(conflicts(&[activity(9, 10, None), activity(10, 11, Some(0))], |_, _| Some(20)), []);
        // One long activity overlaps all that start within it.
        assert_eq!(
            conflicts(&[activity(9, 18, None), activity(10, 11, None), activity(12, 13, None)], unknown).len(),
            2
        );
    }
}
