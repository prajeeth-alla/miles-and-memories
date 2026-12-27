//! What the map looks like, and where its pictures come from
//! (docs/adr/0009-map-types.md).

use std::rc::Rc;

use mm_map_core::{Ground, MapStyle, TileSource};
use slint::ComponentHandle;

use crate::app::{Controller, Failure, on};
use crate::{App, Explore, MapType, Strings};

/// What downloads take, for every map type.
pub(crate) const BASE_STYLE_URL: &str = "https://tiles.openfreemap.org/styles/liberty";
const LIGHT_STYLE_URL: &str = "https://tiles.openfreemap.org/styles/positron";
const DARK_STYLE_URL: &str = "https://tiles.openfreemap.org/styles/fiord";
/// The credit in strings.slint names the year.
const PICTURES_URL: &str = "https://tiles.maps.eox.at/wmts/1.0.0/s2cloudless-2025_3857/default/g/{z}/{y}/{x}.jpg";
/// Ten metres to a point: deeper tiles show no more.
const PICTURES_DEEPEST: u8 = 14;
const HEIGHTS_URL: &str = "https://s3.amazonaws.com/elevation-tiles-prod/terrarium/{z}/{x}/{y}.png";
/// Most of the world was measured every 30 metres.
const HEIGHTS_DEEPEST: u8 = 12;

const MAP_TYPE: &str = "map-type";
const SAVED_ON_MAP: &str = "saved-on-map";

const KEYS: [(MapType, &str); 5] = [
    (MapType::Standard, "standard"),
    (MapType::Satellite, "satellite"),
    (MapType::Terrain, "terrain"),
    (MapType::Light, "light"),
    (MapType::Dark, "dark"),
];

pub(crate) fn connect(ui: &App, controller: &Rc<Controller>) {
    let explore = ui.global::<Explore>();
    explore.on_set_map_type(on!(controller, c, |map_type| c.report(c.set_map_type(map_type))));
    explore.on_set_shows_saved(on!(controller, c, |shows| {
        c.with_ui(|ui| ui.global::<Explore>().set_shows_saved(shows));
        c.report(c.storage.set_setting(SAVED_ON_MAP, if shows { "yes" } else { "no" }).map_err(Into::into));
        c.report(c.refresh_places());
    }));
    let kept = |name| controller.storage.setting(name).ok().flatten();
    let key = kept(MAP_TYPE).unwrap_or_default();
    let map_type = KEYS.into_iter().find(|(_, known)| *known == key).map(|(map_type, _)| map_type);
    explore.set_map_type(map_type.unwrap_or(MapType::Standard));
    explore.set_shows_saved(kept(SAVED_ON_MAP).as_deref() != Some("no"));
}

pub(crate) fn style_of(map_type: MapType) -> MapStyle {
    let tiles = |url: &str, deepest| TileSource { url: url.into(), deepest };
    match map_type {
        MapType::Standard => MapStyle::drawn(BASE_STYLE_URL),
        MapType::Satellite => {
            MapStyle { url: BASE_STYLE_URL.into(), ground: Ground::Pictures(tiles(PICTURES_URL, PICTURES_DEEPEST)) }
        }
        MapType::Terrain => {
            MapStyle { url: BASE_STYLE_URL.into(), ground: Ground::Hills(tiles(HEIGHTS_URL, HEIGHTS_DEEPEST)) }
        }
        MapType::Light => MapStyle::drawn(LIGHT_STYLE_URL),
        MapType::Dark => MapStyle::drawn(DARK_STYLE_URL),
    }
}

impl Controller {
    fn set_map_type(&self, map_type: MapType) -> Result<(), Failure> {
        self.with_ui(|ui| ui.global::<Explore>().set_map_type(map_type));
        self.with_map(|map| map.set_style(style_of(map_type)));
        if let Some((_, key)) = KEYS.into_iter().find(|(known, _)| *known == map_type) {
            self.storage.set_setting(MAP_TYPE, key)?;
        }
        Ok(())
    }

    /// A style couldn't be loaded, and the map went back to what it had.
    pub(crate) fn map_type_failed(&self) {
        self.with_ui(|ui| {
            ui.global::<Explore>().set_map_type(MapType::Standard);
            // In place of the engine's own words.
            self.problem(&ui.global::<Strings>().invoke_map_type_failed());
        });
        self.with_map(|map| map.set_style(style_of(MapType::Standard)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_type_has_a_key_and_a_look_of_its_own() {
        for (index, (map_type, key)) in KEYS.into_iter().enumerate() {
            for (other, other_key) in KEYS.into_iter().skip(index + 1) {
                assert_ne!(key, other_key);
                assert_ne!(style_of(map_type), style_of(other));
            }
        }
    }
}
