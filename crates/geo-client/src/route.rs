use mm_domain::Coordinate;
use serde::Deserialize;

use crate::{GeoClient, GeoClientError};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TravelMode {
    #[default]
    Drive,
    Cycle,
    Walk,
}

/// The way that the service suggests. It knows no traffic, so the time is an
/// estimate, and the app says so.
#[derive(Clone, Debug, PartialEq)]
pub struct Route {
    pub metres: f64,
    pub seconds: f64,
    pub line: Vec<Coordinate>,
}

#[derive(Deserialize)]
struct Answer {
    routes: Vec<Found>,
}

#[derive(Deserialize)]
struct Found {
    distance: f64,
    duration: f64,
    geometry: Line,
}

#[derive(Deserialize)]
struct Line {
    coordinates: Vec<[f64; 2]>,
}

impl GeoClient {
    pub fn route(&self, mode: TravelMode, from: Coordinate, to: Coordinate) -> Result<Route, GeoClientError> {
        let profile = match mode {
            TravelMode::Drive => "car",
            TravelMode::Cycle => "bike",
            TravelMode::Walk => "foot",
        };
        let point = |at: Coordinate| format!("{:.6},{:.6}", at.longitude(), at.latitude());
        let url = format!("{}/routed-{profile}/route/v1/driving/{};{}", self.route_url, point(from), point(to));
        self.wait_for_turn();
        let answer = self.agent.get(url).query("overview", "simplified").query("geometries", "geojson").call();
        match answer {
            Ok(mut answer) => first(answer.body_mut().read_json()?, from, to),
            // How OSRM says that no road leads there.
            Err(ureq::Error::StatusCode(400)) => Err(GeoClientError::NoRoute),
            Err(error) => Err(error.into()),
        }
    }
}

/// The service starts at the nearest road, even if a sea is in between. That
/// is no way there.
const OFF_ROAD: f64 = 5_000.0;

fn first(answer: Answer, from: Coordinate, to: Coordinate) -> Result<Route, GeoClientError> {
    let found = answer.routes.into_iter().next().ok_or(GeoClientError::NoRoute)?;
    let line: Result<Vec<_>, _> = found
        .geometry
        .coordinates
        .into_iter()
        .map(|[longitude, latitude]| Coordinate::new(latitude, longitude))
        .collect();
    let line = line.map_err(|error| GeoClientError::Malformed(error.to_string()))?;
    let reaches = |end: Option<&Coordinate>, wanted| end.is_some_and(|end| end.metres_to(wanted) < OFF_ROAD);
    if !reaches(line.first(), from) || !reaches(line.last(), to) {
        return Err(GeoClientError::NoRoute);
    }
    Ok(Route { metres: found.distance.max(0.0), seconds: found.duration.max(0.0), line })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_route_counts_and_none_is_no_route() {
        let answer = r#"{"code":"Ok","routes":[{"legs":[],"duration":1016.4,"distance":15166.9,
            "geometry":{"type":"LineString","coordinates":[[73.8278,15.4988],[73.7553,15.5439]]}}]}"#;
        let at = |latitude, longitude| Coordinate::new(latitude, longitude).unwrap();
        let (panaji, calangute) = (at(15.4989, 73.8278), at(15.5439, 73.7553));
        let route = first(serde_json::from_str(answer).unwrap(), panaji, calangute).unwrap();
        assert_eq!((route.metres, route.seconds, route.line.len()), (15166.9, 1016.4, 2));
        assert_eq!(route.line[1].latitude(), 15.5439);
        let island = first(serde_json::from_str(answer).unwrap(), panaji, at(11.6, 92.7));
        assert!(matches!(island, Err(GeoClientError::NoRoute)));
        let none = first(serde_json::from_str(r#"{"routes":[]}"#).unwrap(), panaji, calangute);
        assert!(matches!(none, Err(GeoClientError::NoRoute)));
    }
}
