use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum GeoError {
    #[error("latitude must be between -90 and 90 degrees")]
    Latitude,
    #[error("longitude must be a finite number of degrees")]
    Longitude,
    #[error("the south edge must not be north of the north edge")]
    Inverted,
}

/// A WGS 84 position whose longitude is always in `-180.0..180.0`.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Coordinate {
    latitude: f64,
    longitude: f64,
}

impl Coordinate {
    pub fn new(latitude: f64, longitude: f64) -> Result<Self, GeoError> {
        if !(-90.0..=90.0).contains(&latitude) {
            return Err(GeoError::Latitude);
        }
        if !longitude.is_finite() {
            return Err(GeoError::Longitude);
        }
        Ok(Self { latitude, longitude: (longitude + 180.0).rem_euclid(360.0) - 180.0 })
    }

    #[must_use]
    pub fn latitude(self) -> f64 {
        self.latitude
    }

    #[must_use]
    pub fn longitude(self) -> f64 {
        self.longitude
    }
}

/// An area on the map. `west > east` means that it crosses the antimeridian,
/// as an area around Fiji does.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct BoundingBox {
    pub south_west: Coordinate,
    pub north_east: Coordinate,
}

impl BoundingBox {
    pub fn new(south_west: Coordinate, north_east: Coordinate) -> Result<Self, GeoError> {
        if south_west.latitude > north_east.latitude {
            return Err(GeoError::Inverted);
        }
        Ok(Self { south_west, north_east })
    }

    #[must_use]
    pub fn crosses_antimeridian(self) -> bool {
        self.south_west.longitude > self.north_east.longitude
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn longitude_wraps_into_range() {
        assert_eq!(Coordinate::new(0.0, 190.0).unwrap().longitude(), -170.0);
        assert_eq!(Coordinate::new(0.0, -540.0).unwrap().longitude(), -180.0);
        assert_eq!(Coordinate::new(0.0, 78.5).unwrap().longitude(), 78.5);
    }

    #[test]
    fn invalid_positions_are_rejected() {
        assert_eq!(Coordinate::new(90.1, 0.0), Err(GeoError::Latitude));
        assert_eq!(Coordinate::new(f64::NAN, 0.0), Err(GeoError::Latitude));
        assert_eq!(Coordinate::new(0.0, f64::INFINITY), Err(GeoError::Longitude));
    }

    #[test]
    fn a_box_knows_when_it_crosses_the_antimeridian() {
        let at = |lat, lon| Coordinate::new(lat, lon).unwrap();
        assert!(BoundingBox::new(at(-20.0, 176.0), at(-15.0, -178.0)).unwrap().crosses_antimeridian());
        assert!(!BoundingBox::new(at(17.0, 78.0), at(18.0, 79.0)).unwrap().crosses_antimeridian());
        assert_eq!(BoundingBox::new(at(18.0, 78.0), at(17.0, 79.0)), Err(GeoError::Inverted));
    }
}
