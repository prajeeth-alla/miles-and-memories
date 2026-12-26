use serde::{Deserialize, Serialize};

use crate::{Coordinate, PlaceId};

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum PlaceError {
    #[error("a place needs a name")]
    EmptyName,
    #[error("a place's name can have at most {} characters", SavedPlace::MAX_NAME_CHARS)]
    NameTooLong,
}

/// What a place is, for its icon and to find it again. A newer app's kind that
/// this one doesn't know reads as `Other`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(from = "String", into = "String")]
pub enum PlaceKind {
    Home,
    Work,
    Stay,
    Food,
    Cafe,
    Drinks,
    Sight,
    Worship,
    Nature,
    Beach,
    Shop,
    Transport,
    Fuel,
    Health,
    Money,
    #[default]
    Other,
}

impl PlaceKind {
    /// In the order that people see. The UI's list has the same.
    pub const ALL: [Self; 16] = [
        Self::Home,
        Self::Work,
        Self::Stay,
        Self::Food,
        Self::Cafe,
        Self::Drinks,
        Self::Sight,
        Self::Worship,
        Self::Nature,
        Self::Beach,
        Self::Shop,
        Self::Transport,
        Self::Fuel,
        Self::Health,
        Self::Money,
        Self::Other,
    ];

    /// Its name in the database and in backups. It never changes.
    #[must_use]
    pub fn key(self) -> &'static str {
        match self {
            Self::Home => "home",
            Self::Work => "work",
            Self::Stay => "stay",
            Self::Food => "food",
            Self::Cafe => "cafe",
            Self::Drinks => "drinks",
            Self::Sight => "sight",
            Self::Worship => "worship",
            Self::Nature => "nature",
            Self::Beach => "beach",
            Self::Shop => "shop",
            Self::Transport => "transport",
            Self::Fuel => "fuel",
            Self::Health => "health",
            Self::Money => "money",
            Self::Other => "other",
        }
    }

    #[must_use]
    pub fn from_key(key: &str) -> Self {
        Self::ALL.into_iter().find(|kind| kind.key() == key).unwrap_or_default()
    }

    /// From the words that OpenStreetMap and the map's tiles use, the most
    /// exact first.
    #[must_use]
    pub fn from_tags(tags: &[&str]) -> Self {
        tags.iter().find_map(|tag| Self::from_tag(tag)).unwrap_or_default()
    }

    /// What a name gives away, such as "Sea View Hotel" or "Home".
    #[must_use]
    pub fn from_name(name: &str) -> Self {
        let name = name.to_lowercase();
        // What it is stands last: a beach hotel is a hotel.
        let words = name.split(|letter: char| !letter.is_alphanumeric()).rev();
        let kind = words.into_iter().find_map(|word| match word {
            "home" => Some(Self::Home),
            "office" | "work" => Some(Self::Work),
            // Too much else is called so.
            "water" | "wood" | "station" | "bus" | "food" => None,
            word => Self::from_tag(word),
        });
        kind.unwrap_or_default()
    }

    fn from_tag(tag: &str) -> Option<Self> {
        Some(match tag {
            "hotel" | "guest_house" | "hostel" | "motel" | "apartment" | "resort" | "lodging" | "camp_site"
            | "chalet" => Self::Stay,
            "restaurant" | "fast_food" | "food_court" | "food" => Self::Food,
            "cafe" | "café" | "coffee" | "tea" | "ice_cream" | "bakery" => Self::Cafe,
            "bar" | "pub" | "nightclub" | "biergarten" | "beer" | "alcohol_shop" => Self::Drinks,
            "place_of_worship" | "temple" | "church" | "mosque" | "cathedral" | "monastery" => Self::Worship,
            "beach" => Self::Beach,
            "attraction" | "museum" | "viewpoint" | "gallery" | "art_gallery" | "artwork" | "theme_park" | "zoo"
            | "castle" | "fort" | "monument" | "memorial" | "ruins" | "historic" | "theatre" | "tourism" => Self::Sight,
            "park" | "garden" | "peak" | "waterfall" | "nature_reserve" | "wood" | "water" | "natural" => Self::Nature,
            "mall" | "supermarket" | "marketplace" | "market" | "clothing_store" | "grocery" | "shop" => Self::Shop,
            "station" | "bus_station" | "bus_stop" | "bus" | "ferry_terminal" | "taxi" | "aerodrome" | "airport"
            | "railway" | "aeroway" | "aerialway" | "public_transport" | "harbor" => Self::Transport,
            "fuel" | "charging_station" => Self::Fuel,
            "hospital" | "clinic" | "doctors" | "dentist" | "pharmacy" => Self::Health,
            "atm" | "bank" | "bureau_de_change" => Self::Money,
            _ => return None,
        })
    }
}

impl From<String> for PlaceKind {
    fn from(key: String) -> Self {
        Self::from_key(&key)
    }
}

impl From<PlaceKind> for String {
    fn from(kind: PlaceKind) -> Self {
        kind.key().into()
    }
}

/// The later fields are missing in older backups.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SavedPlace {
    pub id: PlaceId,
    pub name: String,
    pub position: Coordinate,
    /// Milliseconds since the Unix epoch.
    pub created_at_ms: i64,
    #[serde(default)]
    pub kind: PlaceKind,
    #[serde(default)]
    pub favourite: bool,
    /// The person's own list that it is on, or empty.
    #[serde(default)]
    pub list: String,
    /// What was known of its address when it was saved, or empty.
    #[serde(default)]
    pub address: String,
}

impl SavedPlace {
    pub const MAX_NAME_CHARS: usize = 120;
    pub const MAX_LIST_CHARS: usize = 40;

    pub fn new(name: &str, position: Coordinate, created_at_ms: i64) -> Result<Self, PlaceError> {
        Ok(Self {
            id: PlaceId::generate(),
            name: Self::checked_name(name)?,
            position,
            created_at_ms,
            kind: PlaceKind::Other,
            favourite: false,
            list: String::new(),
            address: String::new(),
        })
    }

    /// The name of a list as it is kept. An empty one is none.
    pub fn checked_list(list: &str) -> Result<String, PlaceError> {
        let list = list.trim();
        if list.chars().count() > Self::MAX_LIST_CHARS {
            return Err(PlaceError::NameTooLong);
        }
        Ok(list.to_owned())
    }

    /// The name as it is kept.
    pub fn checked_name(name: &str) -> Result<String, PlaceError> {
        let name = name.trim();
        if name.is_empty() {
            return Err(PlaceError::EmptyName);
        }
        if name.chars().count() > Self::MAX_NAME_CHARS {
            return Err(PlaceError::NameTooLong);
        }
        Ok(name.to_owned())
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
    fn kinds_survive_text_and_unknown_ones_are_other() {
        for kind in PlaceKind::ALL {
            assert_eq!(PlaceKind::from_key(kind.key()), kind);
        }
        assert_eq!(serde_json::from_str::<PlaceKind>(r#""spaceport""#).unwrap(), PlaceKind::Other);
        // A place from before there were kinds.
        let old = r#"{"id":"0190a1b2-0000-7000-8000-000000000001","name":"Fort",
            "position":{"latitude":15.5,"longitude":73.8},"created_at_ms":3}"#;
        assert_eq!(serde_json::from_str::<SavedPlace>(old).unwrap().kind, PlaceKind::Other);
    }

    #[test]
    fn tags_and_names_tell_the_kind() {
        assert_eq!(PlaceKind::from_tags(&["fast_food", "amenity"]), PlaceKind::Food);
        assert_eq!(PlaceKind::from_tags(&["yes", "shop"]), PlaceKind::Shop);
        assert_eq!(PlaceKind::from_tags(&["bench", "amenity"]), PlaceKind::Other);
        assert_eq!(PlaceKind::from_name("Sea View Hotel"), PlaceKind::Stay);
        assert_eq!(PlaceKind::from_name("Beach Hotel"), PlaceKind::Stay);
        assert_eq!(PlaceKind::from_name("HOME"), PlaceKind::Home);
        assert_eq!(PlaceKind::from_name("Meeting point"), PlaceKind::Other);
    }

    #[test]
    fn ids_survive_text() {
        let id = PlaceId::generate();
        assert_eq!(id.to_string().parse::<PlaceId>().unwrap(), id);
    }
}
