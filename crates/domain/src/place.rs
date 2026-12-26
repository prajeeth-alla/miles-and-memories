use serde::{Deserialize, Serialize};

use crate::{Coordinate, PlaceId};

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum PlaceError {
    #[error("a place needs a name")]
    EmptyName,
    #[error("a place's name can have at most {} characters", SavedPlace::MAX_NAME_CHARS)]
    NameTooLong,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SavedPlace {
    pub id: PlaceId,
    pub name: String,
    pub position: Coordinate,
    /// Milliseconds since the Unix epoch.
    pub created_at_ms: i64,
}

impl SavedPlace {
    pub const MAX_NAME_CHARS: usize = 120;

    pub fn new(name: &str, position: Coordinate, created_at_ms: i64) -> Result<Self, PlaceError> {
        let name = name.trim();
        if name.is_empty() {
            return Err(PlaceError::EmptyName);
        }
        if name.chars().count() > Self::MAX_NAME_CHARS {
            return Err(PlaceError::NameTooLong);
        }
        Ok(Self { id: PlaceId::generate(), name: name.to_owned(), position, created_at_ms })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_trimmed_and_counted_in_characters() {
        let here = Coordinate::new(17.38, 78.48).unwrap();
        assert_eq!(SavedPlace::new("  చార్మినార్ ", here, 0).unwrap().name, "చార్మినార్");
        assert_eq!(SavedPlace::new("   ", here, 0), Err(PlaceError::EmptyName));
        assert!(SavedPlace::new(&"é".repeat(120), here, 0).is_ok());
        assert_eq!(SavedPlace::new(&"é".repeat(121), here, 0), Err(PlaceError::NameTooLong));
    }

    #[test]
    fn ids_survive_text() {
        let id = PlaceId::generate();
        assert_eq!(id.to_string().parse::<PlaceId>().unwrap(), id);
    }
}
