use crate::Coordinate;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TravelMode {
    #[default]
    Drive,
    Motorbike,
    Cycle,
    Walk,
}

impl TravelMode {
    /// Its name in the database. It never changes.
    #[must_use]
    pub fn key(self) -> &'static str {
        match self {
            Self::Drive => "drive",
            Self::Motorbike => "motorbike",
            Self::Cycle => "cycle",
            Self::Walk => "walk",
        }
    }

    #[must_use]
    pub fn from_key(key: &str) -> Self {
        [Self::Drive, Self::Motorbike, Self::Cycle, Self::Walk]
            .into_iter()
            .find(|mode| mode.key() == key)
            .unwrap_or_default()
    }
}

/// The way that a service suggests. It knows no traffic, so the time is an
/// estimate, and the app says so.
#[derive(Clone, Debug, PartialEq)]
pub struct Route {
    pub metres: f64,
    pub seconds: f64,
    pub line: Vec<Coordinate>,
    /// What to do on the way, the arrival last. Empty if nobody asked for it.
    pub steps: Vec<Step>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Turn {
    Depart,
    Straight,
    SlightLeft,
    Left,
    SharpLeft,
    SlightRight,
    Right,
    SharpRight,
    UTurn,
    KeepLeft,
    KeepRight,
    Merge,
    /// With the number of the exit, if it is known.
    Roundabout(Option<u8>),
    Arrive,
}

/// Something to do, and the road that it leads onto.
#[derive(Clone, Debug, PartialEq)]
pub struct Step {
    pub turn: Turn,
    /// Its name or its number, or nothing.
    pub road: String,
    /// From here to the next step.
    pub metres: f64,
    pub seconds: f64,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_mode_is_found_by_its_key() {
        for mode in [TravelMode::Drive, TravelMode::Motorbike, TravelMode::Cycle, TravelMode::Walk] {
            assert_eq!(TravelMode::from_key(mode.key()), mode);
        }
        assert_eq!(TravelMode::from_key("rocket"), TravelMode::Drive);
    }
}
