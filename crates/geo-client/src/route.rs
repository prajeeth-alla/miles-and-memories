use std::iter::Peekable;
use std::str::Bytes;

use mm_domain::{Coordinate, Route, Step, TravelMode, Turn};
use serde::Deserialize;

use crate::{GeoClient, GeoClientError};

#[derive(Deserialize)]
struct Answer {
    routes: Vec<Found>,
}

#[derive(Deserialize)]
struct Found {
    distance: f64,
    duration: f64,
    geometry: String,
    #[serde(default)]
    legs: Vec<Leg>,
}

#[derive(Deserialize)]
struct Leg {
    #[serde(default)]
    steps: Vec<FoundStep>,
}

#[derive(Deserialize)]
struct FoundStep {
    distance: f64,
    duration: f64,
    #[serde(default)]
    name: String,
    #[serde(rename = "ref", default)]
    number: String,
    maneuver: Maneuver,
}

#[derive(Deserialize)]
struct Maneuver {
    #[serde(rename = "type")]
    kind: String,
    #[serde(default)]
    modifier: String,
    exit: Option<u8>,
}

impl GeoClient {
    /// `turns` asks for the steps too, which make the answer a lot larger.
    pub fn route(
        &self,
        mode: TravelMode,
        from: Coordinate,
        to: Coordinate,
        turns: bool,
    ) -> Result<Route, GeoClientError> {
        let profile = match mode {
            // It knows no motorbikes. The app says that these are a car's roads.
            TravelMode::Drive | TravelMode::Motorbike => "car",
            TravelMode::Cycle => "bike",
            TravelMode::Walk => "foot",
        };
        let point = |at: Coordinate| format!("{:.6},{:.6}", at.longitude(), at.latitude());
        let url = format!("{}/routed-{profile}/route/v1/driving/{};{}", self.route_url, point(from), point(to));
        self.wait_for_turn();
        // Every bend of the road. A simplified line cuts through the houses.
        let answer = self
            .agent
            .get(url)
            .query("overview", "full")
            .query("geometries", "polyline6")
            .query("steps", if turns { "true" } else { "false" })
            .call();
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
    let line = polyline(&found.geometry).ok_or_else(|| GeoClientError::Malformed("no line".into()))?;
    let reaches = |end: Option<&Coordinate>, wanted| end.is_some_and(|end| end.metres_to(wanted) < OFF_ROAD);
    if !reaches(line.first(), from) || !reaches(line.last(), to) {
        return Err(GeoClientError::NoRoute);
    }
    let steps = steps(found.legs.into_iter().flat_map(|leg| leg.steps));
    Ok(Route { metres: found.distance.max(0.0), seconds: found.duration.max(0.0), line, steps })
}

/// Only what someone has to do. A road that changes its name, or that goes on
/// past a side street, belongs to the step before, and so does the way out of
/// a roundabout.
fn steps(found: impl Iterator<Item = FoundStep>) -> Vec<Step> {
    let mut steps: Vec<Step> = Vec::new();
    for FoundStep { distance, duration, name, number, maneuver } in found {
        let road = if name.is_empty() { number } else { name };
        let (metres, seconds) = (distance.max(0.0), duration.max(0.0));
        let leaves_circle = maneuver.kind.starts_with("exit ");
        match (turn(&maneuver), steps.last_mut()) {
            (None, Some(last)) => {
                last.metres += metres;
                last.seconds += seconds;
                if leaves_circle && !road.is_empty() {
                    last.road = road;
                }
            }
            (turn, _) => steps.push(Step { turn: turn.unwrap_or(Turn::Straight), road, metres, seconds }),
        }
    }
    steps
}

fn turn(maneuver: &Maneuver) -> Option<Turn> {
    let side = match maneuver.modifier.as_str() {
        "uturn" => Turn::UTurn,
        "sharp left" => Turn::SharpLeft,
        "left" => Turn::Left,
        "slight left" => Turn::SlightLeft,
        "sharp right" => Turn::SharpRight,
        "right" => Turn::Right,
        "slight right" => Turn::SlightRight,
        _ => Turn::Straight,
    };
    let left = maneuver.modifier.contains("left");
    let right = maneuver.modifier.contains("right");
    match maneuver.kind.as_str() {
        "depart" => Some(Turn::Depart),
        "arrive" => Some(Turn::Arrive),
        "roundabout" | "rotary" => Some(Turn::Roundabout(maneuver.exit)),
        "exit roundabout" | "exit rotary" | "new name" | "notification" => None,
        "merge" => Some(Turn::Merge),
        "fork" | "on ramp" | "off ramp" if left => Some(Turn::KeepLeft),
        "fork" | "on ramp" | "off ramp" if right => Some(Turn::KeepRight),
        "continue" if side == Turn::Straight => None,
        // A turn, the end of a road, a turn at a small roundabout, and whatever
        // the service may come up with.
        _ => Some(side),
    }
}

/// Reads the "encoded polyline" format with six decimals: each number is the
/// change since the last, in parts of five bits, the lowest first.
fn polyline(text: &str) -> Option<Vec<Coordinate>> {
    let mut bytes = text.bytes().peekable();
    let change = |bytes: &mut Peekable<Bytes<'_>>| {
        let (mut value, mut shift) = (0_i64, 0);
        loop {
            let part = i64::from(bytes.next()?.checked_sub(63).filter(|part| *part < 64)?);
            value |= (part & 31) << shift;
            if part < 32 {
                return Some(if value & 1 == 1 { !(value >> 1) } else { value >> 1 });
            }
            shift += 5;
            if shift > 30 {
                return None;
            }
        }
    };
    let (mut latitude, mut longitude) = (0_i64, 0_i64);
    let mut line = Vec::with_capacity(text.len() / 5);
    while bytes.peek().is_some() {
        latitude += change(&mut bytes)?;
        longitude += change(&mut bytes)?;
        line.push(Coordinate::new(latitude as f64 / 1e6, longitude as f64 / 1e6).ok()?);
    }
    Some(line)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_route_counts_and_none_is_no_route() {
        let answer = r#"{"code":"Ok","routes":[{"legs":[],"duration":1016.4,"distance":15166.9,
            "geometry":"_b~p\\o|aykCwawAfrlC"}]}"#;
        let at = |latitude, longitude| Coordinate::new(latitude, longitude).unwrap();
        let (panaji, calangute) = (at(15.4989, 73.8278), at(15.5439, 73.7553));
        let route = first(serde_json::from_str(answer).unwrap(), panaji, calangute).unwrap();
        assert_eq!((route.metres, route.seconds, route.line.len()), (15166.9, 1016.4, 2));
        assert_eq!(route.line[1].latitude(), 15.5439);
        let island = first(serde_json::from_str(answer).unwrap(), panaji, at(11.6, 92.7));
        assert!(matches!(island, Err(GeoClientError::NoRoute)));
        // A name that changes and the way out of a circle are no steps.
        let step = |kind: &str, modifier: &str, name: &str, exit: Option<u8>| FoundStep {
            distance: 100.0,
            duration: 10.0,
            name: name.into(),
            number: "NH 66".into(),
            maneuver: Maneuver { kind: kind.into(), modifier: modifier.into(), exit },
        };
        let found = [
            step("depart", "left", "Quay", None),
            step("new name", "straight", "Harbour Road", None),
            step("rotary", "left", "", Some(3)),
            step("exit rotary", "left", "Hill Road", Some(3)),
            step("fork", "slight right", "", None),
            step("roundabout turn", "left", "Lane", Some(1)),
            step("arrive", "", "Lane", None),
        ];
        let steps = steps(found.into_iter());
        let short: Vec<_> = steps.iter().map(|step| (step.turn, step.road.as_str(), step.metres)).collect();
        assert_eq!(
            short,
            [
                (Turn::Depart, "Quay", 200.0),
                (Turn::Roundabout(Some(3)), "Hill Road", 200.0),
                (Turn::KeepRight, "NH 66", 100.0),
                (Turn::Left, "Lane", 100.0),
                (Turn::Arrive, "Lane", 100.0),
            ]
        );
        assert_eq!(route.steps, []);
        // A line that was cut off, or is none.
        assert_eq!(polyline("_"), None);
        assert_eq!(polyline("no line!"), None);
        assert_eq!(polyline(""), Some(Vec::new()));
        let south_west = polyline("~pmq_Agkml_Hvkk}f@vtiuaL").unwrap();
        assert_eq!(south_west, [at(-33.8568, 151.2153), at(-54.8019, -68.3030)]);
        let none = first(serde_json::from_str(r#"{"routes":[]}"#).unwrap(), panaji, calangute);
        assert!(matches!(none, Err(GeoClientError::NoRoute)));
    }
}
