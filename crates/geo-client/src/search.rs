use mm_domain::{BoundingBox, Coordinate, PlaceKind};
use serde::Deserialize;

use crate::{GeoClient, GeoClientError};

/// Few enough to look through, and to be polite.
const BY_NAME: &str = "20";
const BY_KIND: &str = "40";
/// Kinds are looked for in a circle, and a huge one says nothing.
const WIDEST: f64 = 50_000.0;

/// What to look for: a name or address, a kind of place, or both.
#[derive(Clone, Debug, Default)]
pub struct Query {
    pub text: String,
    pub kind: Option<PlaceKind>,
    /// Nothing outside of it counts.
    pub area: Option<BoundingBox>,
    /// The closer to it, the better.
    pub near: Option<Coordinate>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct FoundPlace {
    pub name: String,
    /// What is known of its address, from the street to the country.
    pub address: String,
    pub at: Coordinate,
    pub kind: PlaceKind,
    /// What a town, a park or a country covers.
    pub area: Option<BoundingBox>,
}

/// How OpenStreetMap names a kind. Nobody can search for "home".
fn tags(kind: PlaceKind) -> &'static [&'static str] {
    match kind {
        PlaceKind::Home | PlaceKind::Work | PlaceKind::Other => &[],
        PlaceKind::Stay => {
            &["tourism:hotel", "tourism:guest_house", "tourism:hostel", "tourism:motel", "tourism:resort"]
        }
        PlaceKind::Food => &["amenity:restaurant", "amenity:fast_food", "amenity:food_court"],
        PlaceKind::Cafe => &["amenity:cafe", "amenity:ice_cream", "shop:bakery"],
        PlaceKind::Drinks => &["amenity:bar", "amenity:pub", "amenity:nightclub"],
        PlaceKind::Sight => &[
            "tourism:attraction",
            "tourism:museum",
            "tourism:viewpoint",
            "tourism:gallery",
            "tourism:zoo",
            "tourism:theme_park",
            "historic:castle",
            "historic:fort",
            "historic:monument",
            "historic:ruins",
        ],
        PlaceKind::Worship => &["amenity:place_of_worship"],
        PlaceKind::Nature => {
            &["leisure:park", "leisure:garden", "leisure:nature_reserve", "natural:peak", "waterway:waterfall"]
        }
        PlaceKind::Beach => &["natural:beach"],
        PlaceKind::Shop => {
            &["shop:mall", "shop:supermarket", "shop:department_store", "shop:clothes", "amenity:marketplace"]
        }
        PlaceKind::Transport => {
            &["railway:station", "amenity:bus_station", "aeroway:aerodrome", "amenity:ferry_terminal"]
        }
        PlaceKind::Fuel => &["amenity:fuel", "amenity:charging_station"],
        PlaceKind::Health => &["amenity:pharmacy", "amenity:hospital", "amenity:clinic"],
        PlaceKind::Money => &["amenity:atm", "amenity:bank"],
    }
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
    osm_key: Option<String>,
    osm_value: Option<String>,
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
        let text = query.text.trim();
        let degrees = |value: f64| format!("{value:.4}");
        let mut request = if text.is_empty() {
            // Without words it is a list of what is around a point.
            let around = query.area.map(BoundingBox::center).or(query.near);
            let (Some(around), Some(_)) = (around, query.kind) else { return Ok(Vec::new()) };
            let reach = query.area.map_or(5_000.0, |area| around.metres_to(area.north_east)).min(WIDEST);
            self.agent
                .get(format!("{}/reverse", self.search_url))
                .query("lat", degrees(around.latitude()))
                .query("lon", degrees(around.longitude()))
                .query("radius", format!("{:.1}", (reach / 1000.0).max(0.2)))
                .query("limit", BY_KIND)
        } else {
            let mut request =
                self.agent.get(format!("{}/api/", self.search_url)).query("q", text).query("limit", BY_NAME);
            if let Some(near) = query.near {
                // About 100 m, which is enough to prefer what is near. What is
                // near counts more than what is famous.
                request = request
                    .query("lat", format!("{:.3}", near.latitude()))
                    .query("lon", format!("{:.3}", near.longitude()))
                    .query("zoom", "13")
                    .query("location_bias_scale", "0.1");
            }
            if let Some(area) = query.area {
                let (low, high) = (area.south_west, area.north_east);
                // The service knows no area over the antimeridian: take one side.
                let east = if area.crosses_antimeridian() { 180.0 } else { high.longitude() };
                let bounds = [low.longitude(), low.latitude(), east, high.latitude()].map(degrees).join(",");
                request = request.query("bbox", bounds);
            }
            request
        };
        for tag in query.kind.map_or(&[][..], tags) {
            request = request.query("osm_tag", *tag);
        }
        self.wait_for_turn();
        let answer: Answer = request.query("lang", "en").call()?.body_mut().read_json()?;
        let mut found = places(answer);
        // The circle around the area is wider than it.
        found.retain(|place| query.area.is_none_or(|area| area.contains(place.at)));
        Ok(found)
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
        let tags = [properties.osm_value.as_deref(), properties.osm_key.as_deref()];
        let kind = PlaceKind::from_tags(&tags.map(Option::unwrap_or_default));
        let place = FoundPlace { name, address: address.join(", "), at, kind, area };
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
            {"properties":{"name":"Calangute Beach","osm_key":"natural","osm_value":"beach","city":"Calangute","state":"Goa","country":"India"},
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
        assert_eq!((found[0].kind, found[1].kind), (PlaceKind::Beach, PlaceKind::Other));
        let berlin = found[1].area.unwrap();
        assert_eq!(berlin.south_west, Coordinate::new(52.34, 13.09).unwrap());
        assert_eq!(berlin.north_east, Coordinate::new(52.68, 13.76).unwrap());
        assert_eq!(
            texts,
            [("Calangute Beach", "Calangute, Goa, India"), ("Berlin", "Germany"), ("MG Road 12", "Panaji")]
        );
    }
}
