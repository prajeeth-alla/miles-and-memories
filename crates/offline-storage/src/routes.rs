use mm_domain::{Coordinate, Route, TravelMode};
use rusqlite::{OptionalExtension, params};

use crate::trips::invalid;
use crate::{Storage, StorageError};

/// So many ways are kept, the latest ones.
const KEPT: u32 = 400;

impl Storage {
    /// Keeps a way between two stops of a plan. One from where the phone is
    /// must not come here: the app stores no positions of people.
    pub fn save_route(
        &self,
        mode: TravelMode,
        (from, to): (Coordinate, Coordinate),
        route: &Route,
        now_ms: i64,
    ) -> Result<(), StorageError> {
        let line: Vec<u8> = route
            .line
            .iter()
            .flat_map(|at| [at.latitude(), at.longitude()])
            .flat_map(|degrees| ((degrees * 1e6).round() as i32).to_le_bytes())
            .collect();
        self.atomically(|storage| {
            storage.connection.execute(
                "INSERT OR REPLACE INTO routes VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                params![
                    mode.key(),
                    from.latitude(),
                    from.longitude(),
                    to.latitude(),
                    to.longitude(),
                    route.metres,
                    route.seconds,
                    line,
                    now_ms
                ],
            )?;
            storage.connection.execute(
                "DELETE FROM routes WHERE rowid NOT IN (SELECT rowid FROM routes ORDER BY found_at_ms DESC LIMIT ?1)",
                [KEPT],
            )?;
            Ok(())
        })
    }

    /// Its metres and seconds, without the line.
    pub fn route_size(
        &self,
        mode: TravelMode,
        (from, to): (Coordinate, Coordinate),
    ) -> Result<Option<(f64, f64)>, StorageError> {
        let mut statement = self.connection.prepare_cached(
            "SELECT metres, seconds FROM routes WHERE mode = ?1 AND from_latitude = ?2 AND from_longitude = ?3
                 AND to_latitude = ?4 AND to_longitude = ?5",
        )?;
        let ends = params![mode.key(), from.latitude(), from.longitude(), to.latitude(), to.longitude()];
        Ok(statement.query_row(ends, |row| Ok((row.get(0)?, row.get(1)?))).optional()?)
    }

    pub fn route(&self, mode: TravelMode, (from, to): (Coordinate, Coordinate)) -> Result<Option<Route>, StorageError> {
        let mut statement = self.connection.prepare_cached(
            "SELECT metres, seconds, line FROM routes WHERE mode = ?1 AND from_latitude = ?2 AND from_longitude = ?3
                 AND to_latitude = ?4 AND to_longitude = ?5",
        )?;
        let ends = params![mode.key(), from.latitude(), from.longitude(), to.latitude(), to.longitude()];
        let found =
            statement.query_row(ends, |row| Ok((row.get(0)?, row.get(1)?, row.get::<_, Vec<u8>>(2)?))).optional()?;
        let Some((metres, seconds, line)) = found else { return Ok(None) };
        let degrees = |bytes: &[u8]| bytes.try_into().map(i32::from_le_bytes).map(|parts| f64::from(parts) / 1e6);
        let line = line
            .chunks(8)
            .map(|pair| {
                let (latitude, longitude) = pair.split_at_checked(4).ok_or_else(|| invalid("half a position"))?;
                Coordinate::new(degrees(latitude).map_err(invalid)?, degrees(longitude).map_err(invalid)?)
                    .map_err(invalid)
            })
            .collect::<Result<_, _>>()?;
        Ok(Some(Route { metres, seconds, line, steps: Vec::new() }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_way_is_found_again_for_its_ends_and_mode_only() {
        let storage = Storage::in_memory().unwrap();
        let at = |latitude, longitude| Coordinate::new(latitude, longitude).unwrap();
        let ends = (at(15.498_9, 73.827_8), at(-15.543_9, -73.755_3));
        let route = Route {
            metres: 15_166.9,
            seconds: 1016.4,
            line: vec![ends.0, at(0.000_001, 180.0), ends.1],
            steps: Vec::new(),
        };
        storage.save_route(TravelMode::Drive, ends, &route, 1).unwrap();
        assert_eq!(storage.route(TravelMode::Drive, ends).unwrap(), Some(route.clone()));
        assert_eq!(storage.route_size(TravelMode::Drive, ends).unwrap(), Some((15_166.9, 1016.4)));
        assert_eq!(storage.route(TravelMode::Walk, ends).unwrap(), None);
        assert_eq!(storage.route(TravelMode::Drive, (ends.1, ends.0)).unwrap(), None);
        // The oldest goes when there are too many.
        for number in 0..KEPT {
            let ends = (at(f64::from(number) / 10.0, 1.0), ends.1);
            storage.save_route(TravelMode::Walk, ends, &route, 2).unwrap();
        }
        assert_eq!(storage.route(TravelMode::Drive, ends).unwrap(), None);
    }
}
