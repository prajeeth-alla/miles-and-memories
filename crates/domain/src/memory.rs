use jiff::civil::Date;
use serde::{Deserialize, Serialize};

use crate::document::contains_words;
use crate::trip::{notes, short};
use crate::{Coordinate, FileId, MemoryId, TripError, TripId};

/// Closer than this, two places are one, whatever they are called.
const SAME_SPOT: f64 = 25.0;
/// And so far apart they can be one if they have the same name.
const SAME_NAME: f64 = 1_000.0;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MemoryPlace {
    pub name: String,
    pub position: Coordinate,
}

/// A moment of a journey, as a person tells it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Memory {
    pub id: MemoryId,
    pub trip: Option<TripId>,
    pub day: Date,
    /// It may be empty if there is something else.
    pub title: String,
    pub text: String,
    pub place: Option<MemoryPlace>,
    pub highlight: bool,
    /// The person's own album that it is in, or empty.
    pub album: String,
    pub created_at_ms: i64,
    /// The first is the cover.
    pub photos: Vec<FileId>,
}

impl Memory {
    pub fn validate(&self) -> Result<(), TripError> {
        if self.title.trim().is_empty() && self.text.trim().is_empty() && self.photos.is_empty() {
            return Err(TripError::Nothing);
        }
        short(&self.title)?;
        short(&self.album)?;
        notes(&self.text)?;
        self.place.as_ref().map_or(Ok(()), |place| short(&place.name))
    }

    /// Whether all of the words are somewhere in it, in any case.
    #[must_use]
    pub fn matches(&self, words: &str) -> bool {
        let place = self.place.as_ref().map_or("", |place| &place.name);
        contains_words(&format!("{}\n{}\n{}\n{place}", self.title, self.text, self.album), words)
    }
}

/// A place that someone has been to, from a memory or a stop that is done.
#[derive(Clone, Debug, PartialEq)]
pub struct Visit {
    pub name: String,
    pub position: Coordinate,
    pub day: Option<Date>,
}

/// Each place once, in the order in which people came there first. What has no
/// day comes last.
#[must_use]
pub fn places_visited(mut visits: Vec<Visit>) -> Vec<Visit> {
    visits.sort_by_key(|visit| (visit.day.is_none(), visit.day));
    let mut places: Vec<Visit> = Vec::new();
    for visit in visits {
        let known = places.iter().any(|place| {
            let apart = place.position.metres_to(visit.position);
            apart < SAME_SPOT || (apart < SAME_NAME && place.name.to_lowercase() == visit.name.to_lowercase())
        });
        if !known {
            places.push(visit);
        }
    }
    places
}

/// Metres from place to place in a straight line.
#[must_use]
pub fn straight_way(places: &[Visit]) -> f64 {
    places.windows(2).map(|pair| pair[0].position.metres_to(pair[1].position)).sum()
}

#[cfg(test)]
mod tests {
    use super::*;
    use jiff::civil::date;

    fn memory() -> Memory {
        Memory {
            id: MemoryId::generate(),
            trip: None,
            day: date(2027, 2, 28),
            title: "Sunset".into(),
            text: "Warm wind".into(),
            place: Some(MemoryPlace { name: "Fort".into(), position: Coordinate::new(15.5, 73.8).unwrap() }),
            highlight: false,
            album: "Beaches".into(),
            created_at_ms: 0,
            photos: vec![],
        }
    }

    fn visit(name: &str, latitude: f64, day: Option<i8>) -> Visit {
        let position = Coordinate::new(latitude, 73.8).unwrap();
        Visit { name: name.into(), position, day: day.map(|day| date(2027, 2, day)) }
    }

    #[test]
    fn a_memory_needs_words_or_a_photo() {
        assert_eq!(memory().validate(), Ok(()));
        let empty = Memory { title: " ".into(), text: String::new(), ..memory() };
        assert_eq!(empty.validate(), Err(TripError::Nothing));
        assert_eq!(Memory { photos: vec![FileId::generate()], ..empty }.validate(), Ok(()));
    }

    #[test]
    fn a_memory_is_found_by_its_place_and_album() {
        assert!(memory().matches("fort beaches"));
        assert!(!memory().matches("fort palace"));
    }

    #[test]
    fn a_place_counts_once() {
        let places = places_visited(vec![
            visit("Market", 15.6, None),
            visit("Fort", 15.5, Some(3)),
            // The same name nearby, and the same spot with another name.
            visit("fort", 15.505, Some(1)),
            visit("Old gate", 15.5051, Some(2)),
            // The same name in another town.
            visit("Fort", 16.5, Some(4)),
        ]);
        let names: Vec<_> = places.iter().map(|place| (place.name.as_str(), place.day.map(|day| day.day()))).collect();
        assert_eq!(names, [("fort", Some(1)), ("Fort", Some(4)), ("Market", None)]);
        assert!((straight_way(&places) - 210_700.0).abs() < 1_000.0, "{}", straight_way(&places));
    }
}
