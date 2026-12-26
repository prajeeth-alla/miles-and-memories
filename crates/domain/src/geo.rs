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

    /// In a straight line over the ground, on a round Earth: at most 0.6 % off.
    #[must_use]
    pub fn metres_to(self, other: Self) -> f64 {
        const EARTH: f64 = 6_371_008.8;
        let (a, b) = (self.latitude.to_radians(), other.latitude.to_radians());
        let north = ((b - a) / 2.0).sin();
        let east = ((other.longitude - self.longitude).to_radians() / 2.0).sin();
        let half = north * north + a.cos() * b.cos() * east * east;
        2.0 * EARTH * half.sqrt().min(1.0).asin()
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
    pub fn center(self) -> Coordinate {
        let (south_west, north_east) = (self.south_west, self.north_east);
        let width = (north_east.longitude - south_west.longitude).rem_euclid(360.0);
        let longitude = (south_west.longitude + width / 2.0 + 180.0).rem_euclid(360.0) - 180.0;
        Coordinate { latitude: f64::midpoint(south_west.latitude, north_east.latitude), longitude }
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
    fn distances_are_those_of_the_atlas() {
        let at = |latitude, longitude| Coordinate::new(latitude, longitude).unwrap();
        let (paris, london) = (at(48.8566, 2.3522), at(51.5074, -0.1278));
        assert!((paris.metres_to(london) / 1000.0 - 343.6).abs() < 1.0);
        assert_eq!(paris.metres_to(paris), 0.0);
        // Over the antimeridian it is the short way, and half the Earth at most.
        assert!((at(0.0, 179.5).metres_to(at(0.0, -179.5)) / 1000.0 - 111.2).abs() < 0.1);
        assert!((at(90.0, 0.0).metres_to(at(-90.0, 0.0)) / 1000.0 - 20_015.1).abs() < 1.0);
    }

    #[test]
    fn the_middle_of_fiji_is_in_fiji() {
        let at = |latitude, longitude| Coordinate::new(latitude, longitude).unwrap();
        let fiji = BoundingBox::new(at(-20.0, 177.0), at(-16.0, -179.0)).unwrap();
        assert_eq!(fiji.center(), at(-18.0, 179.0));
        assert_eq!(BoundingBox::new(at(10.0, 20.0), at(30.0, 40.0)).unwrap().center(), at(20.0, 30.0));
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
