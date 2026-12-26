use mm_domain::{BoundingBox, Coordinate};
use serde::Deserialize;

use crate::{GeoClient, GeoClientError};

const MOST: &str = "15";

/// Kinds of places that people look for around them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Restaurant,
    Cafe,
    Hotel,
    Fuel,
    Pharmacy,
    Atm,
}

impl Kind {
    pub const ALL: [Self; 6] = [Self::Restaurant, Self::Cafe, Self::Hotel, Self::Fuel, Self::Pharmacy, Self::Atm];

    /// OpenStreetMap's name for it.
    fn tag(self) -> (&'static str, &'static str) {
        match self {
            Self::Restaurant => ("amenity", "restaurant"),
            Self::Cafe => ("amenity", "cafe"),
            Self::Hotel => ("tourism", "hotel"),
            Self::Fuel => ("amenity", "fuel"),
            Self::Pharmacy => ("amenity", "pharmacy"),
            Self::Atm => ("amenity", "atm"),
        }
    }
}

#[derive(Clone, Debug)]
pub enum Query {
    /// A name or an address anywhere, the closer to `near` the better.
    Text {
        text: String,
        near: Option<Coordinate>,
    },
    Around {
        kind: Kind,
        area: BoundingBox,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub struct FoundPlace {
    pub name: String,
    /// What is known of its address, from the street to the country.
    pub address: String,
    pub at: Coordinate,
    /// What a town, a park or a country covers.
    pub area: Option<BoundingBox>,
}

#[derive(Deserialize)]
struct Answer {
    features: Vec<Feature>,
}

#[derive(Deserialize)]
struct Feature {
    geometry: Point,
    properties: Properties,
}

#[derive(Deserialize)]
struct Point {
    coordinates: [f64; 2],
}

#[derive(Deserialize)]
struct Properties {
    name: Option<String>,
    housenumber: Option<String>,
    street: Option<String>,
    city: Option<String>,
    state: Option<String>,
    country: Option<String>,
    /// West, north, east, south.
    extent: Option<[f64; 4]>,
}

impl GeoClient {
    pub fn search(&self, query: &Query) -> Result<Vec<FoundPlace>, GeoClientError> {
        let mut request = self.agent.get(format!("{}/api/", self.search_url)).query("limit", MOST).query("lang", "en");
        match query {
            Query::Text { text, near } => {
                request = request.query("q", text);
                if let Some(near) = near {
                    // About 100 m, which is enough to prefer what is near.
                    request = request
                        .query("lat", format!("{:.3}", near.latitude()))
                        .query("lon", format!("{:.3}", near.longitude()))
                        // What is near counts more than what is famous.
                        .query("zoom", "13")
                        .query("location_bias_scale", "0.1");
                }
            }
            Query::Around { kind, area } => {
                let (key, value) = kind.tag();
                let (west_south, east_north) = (area.south_west, area.north_east);
                // The service knows no area over the antimeridian: take one side.
                let east = if area.crosses_antimeridian() { 180.0 } else { east_north.longitude() };
                let bounds = format!(
                    "{:.4},{:.4},{:.4},{:.4}",
                    west_south.longitude(),
                    west_south.latitude(),
                    east,
                    east_north.latitude()
                );
                request = request.query("q", value).query("osm_tag", format!("{key}:{value}")).query("bbox", bounds);
            }
        }
        self.wait_for_turn();
        let answer: Answer = request.call()?.body_mut().read_json()?;
        Ok(places(answer))
    }
}

fn places(answer: Answer) -> Vec<FoundPlace> {
    let mut places: Vec<FoundPlace> = Vec::new();
    for Feature { geometry, properties } in answer.features {
        let [longitude, latitude] = geometry.coordinates;
        let Ok(at) = Coordinate::new(latitude, longitude) else { continue };
        let area = properties.extent.and_then(|[west, north, east, south]| {
            BoundingBox::new(Coordinate::new(south, west).ok()?, Coordinate::new(north, east).ok()?).ok()
        });
        let street = match (properties.street, properties.housenumber) {
            (Some(street), Some(number)) => Some(format!("{street} {number}")),
            (street, _) => street,
        };
        // A house has no name of its own.
        let Some(name) = properties.name.or_else(|| street.clone()) else { continue };
        let mut address: Vec<String> = Vec::new();
        for part in [street, properties.city, properties.state, properties.country].into_iter().flatten() {
            if part != name && !address.contains(&part) {
                address.push(part);
            }
        }
        let place = FoundPlace { name, address: address.join(", "), at, area };
        // A big place is several things in OpenStreetMap.
        let twin = |known: &FoundPlace| known.name == place.name && known.at.metres_to(place.at) < 150.0;
        if !places.iter().any(twin) {
            places.push(place);
        }
    }
    places
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn answers_become_places_without_twins_and_repetition() {
        let answer = r#"{"type":"FeatureCollection","features":[
            {"properties":{"name":"Calangute Beach","city":"Calangute","state":"Goa","country":"India"},
             "geometry":{"type":"Point","coordinates":[73.7555,15.5424]}},
            {"properties":{"name":"Calangute Beach","country":"India"},
             "geometry":{"type":"Point","coordinates":[73.7556,15.5425]}},
            {"properties":{"name":"Berlin","city":"Berlin","extent":[13.09,52.68,13.76,52.34],"country":"Germany","unknown":[1]},
             "geometry":{"type":"Point","coordinates":[13.43,52.51]}},
            {"properties":{"street":"MG Road","housenumber":"12","city":"Panaji"},
             "geometry":{"type":"Point","coordinates":[73.82,15.49]}},
            {"properties":{"country":"India"},"geometry":{"type":"Point","coordinates":[73.82,15.49]}},
            {"properties":{"name":"Nowhere"},"geometry":{"type":"Point","coordinates":[0,95]}}]}"#;
        let found = places(serde_json::from_str(answer).unwrap());
        let texts: Vec<_> = found.iter().map(|place| (place.name.as_str(), place.address.as_str())).collect();
        let berlin = found[1].area.unwrap();
        assert_eq!(berlin.south_west, Coordinate::new(52.34, 13.09).unwrap());
        assert_eq!(berlin.north_east, Coordinate::new(52.68, 13.76).unwrap());
        assert_eq!(
            texts,
            [("Calangute Beach", "Calangute, Goa, India"), ("Berlin", "Germany"), ("MG Road 12", "Panaji")]
        );
    }
}
