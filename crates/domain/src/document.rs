use jiff::civil::Date;
use serde::{Deserialize, Serialize};

use crate::trip::{notes, short};
use crate::{DocumentId, FileId, TripError, TripId, name};

/// What a document is. The order is the one that people see, and the UI's list
/// has the same.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "String", into = "String")]
pub enum DocumentKind {
    Booking,
    Hotel,
    Ticket,
    /// A passport, a visa or an identity card.
    Travel,
    Insurance,
    Receipt,
    Emergency,
    #[default]
    Other,
}

impl DocumentKind {
    pub const ALL: [Self; 8] = [
        Self::Booking,
        Self::Hotel,
        Self::Ticket,
        Self::Travel,
        Self::Insurance,
        Self::Receipt,
        Self::Emergency,
        Self::Other,
    ];

    /// Its name in the database and in backups. It never changes.
    #[must_use]
    pub fn key(self) -> &'static str {
        match self {
            Self::Booking => "booking",
            Self::Hotel => "hotel",
            Self::Ticket => "ticket",
            Self::Travel => "travel",
            Self::Insurance => "insurance",
            Self::Receipt => "receipt",
            Self::Emergency => "emergency",
            Self::Other => "other",
        }
    }

    /// One that this version doesn't know is some other document.
    #[must_use]
    pub fn from_key(key: &str) -> Self {
        Self::ALL.into_iter().find(|kind| kind.key() == key).unwrap_or_default()
    }

    /// How long before its last day someone should hear of it. A passport takes
    /// months to renew.
    #[must_use]
    pub fn notice_days(self) -> i32 {
        if self == Self::Travel { 180 } else { 30 }
    }
}

impl From<String> for DocumentKind {
    fn from(key: String) -> Self {
        Self::from_key(&key)
    }
}

impl From<DocumentKind> for String {
    fn from(kind: DocumentKind) -> Self {
        kind.key().into()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FileKind {
    Picture,
    Pdf,
}

/// A file that belongs to a document. Its content is somewhere else, encrypted.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Attachment {
    pub id: FileId,
    pub name: String,
    pub kind: FileKind,
    pub bytes: i64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Document {
    pub id: DocumentId,
    /// A passport belongs to no trip.
    pub trip: Option<TripId>,
    pub kind: DocumentKind,
    pub title: String,
    /// What a counter asks for, such as a booking code. It may be empty.
    pub reference: String,
    pub notes: String,
    /// The last day that it is valid.
    pub expires: Option<Date>,
    pub created_at_ms: i64,
    pub files: Vec<Attachment>,
}

/// How long a document is still good for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Validity {
    /// It has no last day.
    Open,
    Good,
    /// So many days are left, today not counted.
    Soon(i32),
    /// It ends before the trip that it is for.
    BeforeTripEnds,
    Expired,
}

impl Validity {
    #[must_use]
    pub fn needs_attention(self) -> bool {
        !matches!(self, Self::Open | Self::Good)
    }
}

impl Document {
    pub fn validate(&self) -> Result<(), TripError> {
        name(&self.title)?;
        short(&self.reference)?;
        notes(&self.notes)?;
        self.files.iter().try_for_each(|file| short(&file.name))
    }

    /// `trip_end` is the last day of its trip, if it has one.
    #[must_use]
    pub fn validity(&self, today: Date, trip_end: Option<Date>) -> Validity {
        let Some(expires) = self.expires else { return Validity::Open };
        let left = today.duration_until(expires).as_hours() as i32 / 24;
        match trip_end {
            _ if expires < today => Validity::Expired,
            Some(end) if end >= today && expires < end => Validity::BeforeTripEnds,
            _ if left <= self.kind.notice_days() => Validity::Soon(left),
            _ => Validity::Good,
        }
    }

    /// Whether all of the words are somewhere in it, in any case.
    #[must_use]
    pub fn matches(&self, words: &str) -> bool {
        let mut text = format!("{}\n{}\n{}", self.title, self.reference, self.notes);
        for file in &self.files {
            text.push('\n');
            text.push_str(&file.name);
        }
        contains_words(&text, words)
    }
}

pub(crate) fn contains_words(text: &str, words: &str) -> bool {
    let text = text.to_lowercase();
    words.to_lowercase().split_whitespace().all(|word| text.contains(word))
}

#[cfg(test)]
mod tests {
    use super::*;
    use jiff::civil::date;

    fn passport() -> Document {
        Document {
            id: DocumentId::generate(),
            trip: None,
            kind: DocumentKind::Travel,
            title: "Passport".into(),
            reference: "X1234567".into(),
            notes: "In the blue bag".into(),
            expires: Some(date(2027, 6, 1)),
            created_at_ms: 0,
            files: vec![],
        }
    }

    #[test]
    fn a_document_says_in_time_that_it_ends() {
        let passport = passport();
        assert_eq!(passport.validity(date(2026, 1, 1), None), Validity::Good);
        assert_eq!(passport.validity(date(2027, 5, 2), None), Validity::Soon(30));
        // On its last day it is still good, and the day after it isn't.
        assert_eq!(passport.validity(date(2027, 6, 1), None), Validity::Soon(0));
        assert_eq!(passport.validity(date(2027, 6, 2), None), Validity::Expired);
        let ticket = Document { kind: DocumentKind::Ticket, ..passport.clone() };
        assert_eq!(ticket.validity(date(2027, 4, 1), None), Validity::Good);
        assert_eq!(Document { expires: None, ..passport }.validity(date(2027, 6, 2), None), Validity::Open);
    }

    #[test]
    fn a_document_has_to_last_as_long_as_its_trip() {
        let passport = passport();
        let today = date(2026, 1, 1);
        assert_eq!(passport.validity(today, Some(date(2027, 6, 1))), Validity::Good);
        assert_eq!(passport.validity(today, Some(date(2027, 6, 2))), Validity::BeforeTripEnds);
        // A trip that is over needs nothing any more.
        assert_eq!(passport.validity(date(2027, 1, 1), Some(date(2026, 12, 1))), Validity::Soon(151));
    }

    #[test]
    fn a_search_finds_all_words_in_any_field() {
        let passport = passport();
        assert!(passport.matches("  BLUE x123 "));
        assert!(passport.matches(""));
        assert!(!passport.matches("blue red"));
    }

    #[test]
    fn kinds_survive_text_and_unknown_ones_are_other() {
        for kind in DocumentKind::ALL {
            assert_eq!(DocumentKind::from_key(kind.key()), kind);
        }
        assert_eq!(serde_json::from_str::<DocumentKind>(r#""scroll""#).unwrap(), DocumentKind::Other);
    }

    #[test]
    fn a_document_needs_a_title() {
        assert_eq!(passport().validate(), Ok(()));
        assert_eq!(Document { title: "  ".into(), ..passport() }.validate(), Err(TripError::EmptyName));
        assert_eq!(Document { reference: "x".repeat(121), ..passport() }.validate(), Err(TripError::TooLong));
    }
}
