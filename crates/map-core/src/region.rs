//! Planning offline regions: what a download costs, and whether the tile
//! provider allows it, before a single request is made.

use std::f64::consts::PI;
use std::ops::RangeInclusive;

use mm_domain::BoundingBox;

/// Web Mercator ends here: past it there are no tiles.
const MAX_LATITUDE: f64 = 85.051_128_779_806_59;

/// What a tile provider lets one download take.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DownloadLimits {
    pub max_tiles: u64,
    pub max_bytes: u64,
}

impl DownloadLimits {
    /// OpenFreeMap's terms of 2026-12-19 (<https://openfreemap.org/tos/>).
    pub const OPEN_FREE_MAP: Self = Self { max_tiles: 3_000, max_bytes: 50_000_000 };
}

/// The tiles and approximate size of a region. The download itself reports
/// exact numbers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RegionEstimate {
    pub tiles: u64,
    pub approximate_bytes: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum RegionError {
    #[error("this area needs {tiles} map tiles, and one download can have {limit}")]
    TooManyTiles { tiles: u64, limit: u64 },
    #[error("this area is too large for one download")]
    TooManyBytes,
}

/// A download that is within the provider's limits.
#[derive(Clone, Debug, PartialEq)]
pub struct RegionPlan {
    pub name: String,
    pub bounds: BoundingBox,
    pub zooms: RangeInclusive<u8>,
    pub estimate: RegionEstimate,
}

impl RegionPlan {
    /// The zoom levels of the style's tile sources: OpenStreetMap vectors to
    /// 14 (drawn larger past it), and a relief picture to 6.
    const SOURCE_MAX_ZOOMS: [u8; 2] = [14, 6];

    /// A rough middle: measured tiles had from nothing (open country) to
    /// 1.2 MB (the centre of Paris), see `docs/phase-0/results.md`. The engine
    /// holds the download itself to the provider's limit.
    const APPROXIMATE_TILE_BYTES: u64 = 120_000;
    /// The style's fonts and icons, which each region needs whatever its size.
    const STYLE_BYTES: u64 = 6_650_000;

    pub fn new(
        name: &str,
        bounds: BoundingBox,
        zooms: RangeInclusive<u8>,
        limits: DownloadLimits,
    ) -> Result<Self, RegionError> {
        let tiles = Self::SOURCE_MAX_ZOOMS
            .iter()
            .flat_map(|&max| *zooms.start()..=max.min(*zooms.end()))
            .map(|zoom| tiles_at(bounds, zoom))
            .sum();
        if tiles > limits.max_tiles {
            return Err(RegionError::TooManyTiles { tiles, limit: limits.max_tiles });
        }
        let approximate_bytes = Self::STYLE_BYTES + tiles * Self::APPROXIMATE_TILE_BYTES;
        let estimate = RegionEstimate { tiles, approximate_bytes };
        if estimate.approximate_bytes > limits.max_bytes {
            return Err(RegionError::TooManyBytes);
        }
        Ok(Self { name: name.to_owned(), bounds, zooms, estimate })
    }
}

/// How many tiles cover `bounds` at `zoom`.
fn tiles_at(bounds: BoundingBox, zoom: u8) -> u64 {
    let across = 1_u64 << zoom;
    let column = |longitude: f64| index((longitude + 180.0) / 360.0, across);
    let row = |latitude: f64| {
        let latitude = latitude.clamp(-MAX_LATITUDE, MAX_LATITUDE).to_radians();
        index((1.0 - latitude.tan().asinh() / PI) / 2.0, across)
    };
    let (west, east) = (column(bounds.south_west.longitude()), column(bounds.north_east.longitude()));
    let columns = if bounds.crosses_antimeridian() { (across - west + east + 1).min(across) } else { east - west + 1 };
    columns * (row(bounds.south_west.latitude()) - row(bounds.north_east.latitude()) + 1)
}

fn index(fraction: f64, across: u64) -> u64 {
    // A cast saturates, so a fraction a hair below zero is tile 0.
    ((fraction * across as f64) as u64).min(across - 1)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RegionProgress {
    pub id: i64,
    pub active: bool,
    pub complete: bool,
    pub completed: u64,
    pub required: u64,
    /// Whether `required` is final: it grows while the style is being read.
    pub required_is_known: bool,
    pub bytes: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SavedRegion {
    pub id: i64,
    pub name: String,
    pub progress: RegionProgress,
}

#[cfg(test)]
mod tests {
    use mm_domain::Coordinate;

    use super::*;

    fn area(south: f64, west: f64, north: f64, east: f64) -> BoundingBox {
        BoundingBox::new(Coordinate::new(south, west).unwrap(), Coordinate::new(north, east).unwrap()).unwrap()
    }

    #[test]
    fn counts_tiles_like_the_slippy_map() {
        let world = area(-90.0, -180.0, 90.0, 179.999_999);
        assert_eq!((0..=3).map(|z| tiles_at(world, z)).collect::<Vec<_>>(), [1, 4, 16, 64]);
        // Charminar is in tile 14/11763/7389.
        let point = area(17.3616, 78.4747, 17.3616, 78.4747);
        assert_eq!(tiles_at(point, 14), 1);
    }

    #[test]
    fn an_area_across_the_antimeridian_goes_the_short_way() {
        let fiji = area(-20.0, 176.0, -15.0, -178.0);
        let same_size = area(-20.0, 170.0, -15.0, 176.0);
        assert!(tiles_at(fiji, 8).abs_diff(tiles_at(same_size, 8)) <= 6, "at most one more column");
    }

    #[test]
    fn a_city_fits_and_a_country_does_not() {
        let limits = DownloadLimits::OPEN_FREE_MAP;
        let city = RegionPlan::new("Hyderabad", area(17.25, 78.3, 17.55, 78.6), 0..=14, limits).unwrap();
        assert!((200..600).contains(&city.estimate.tiles), "{:?}", city.estimate);
        let india = RegionPlan::new("India", area(8.0, 68.0, 35.0, 97.0), 0..=14, limits);
        assert!(matches!(india, Err(RegionError::TooManyTiles { limit: 3_000, .. })));
    }

    #[test]
    fn the_size_limit_counts_too() {
        let limits = DownloadLimits { max_tiles: 3_000, max_bytes: 1_000_000 };
        let city = RegionPlan::new("Hyderabad", area(17.25, 78.3, 17.55, 78.6), 0..=14, limits);
        assert_eq!(city, Err(RegionError::TooManyBytes));
    }
}
