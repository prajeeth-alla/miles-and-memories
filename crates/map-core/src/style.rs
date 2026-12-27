//! What the map looks like: a style of the provider's, and what goes under
//! its roads and names.

use mln_rs::Map;

const GROUND: &str = "mm-ground";

/// Tiles of a picture for each part of the world.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TileSource {
    /// With `{z}`, `{x}` and `{y}`.
    pub url: String,
    /// The deepest level to ask for. The map enlarges it past that.
    pub deepest: u8,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Ground {
    /// As the style draws it.
    #[default]
    Drawn,
    /// Pictures from above. Of the style, the roads, borders and names stay.
    Pictures(TileSource),
    /// The style's, with the shadows of its hills. The tiles hold heights in
    /// the colors of the "Terrarium" format.
    Hills(TileSource),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MapStyle {
    pub url: String,
    pub ground: Ground,
}

impl MapStyle {
    #[must_use]
    pub fn drawn(url: &str) -> Self {
        Self { url: url.to_owned(), ground: Ground::Drawn }
    }

    /// Puts the ground under a style that was just loaded.
    pub(crate) fn dress(&self, map: &mut Map) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        match &self.ground {
            Ground::Drawn => Ok(()),
            Ground::Pictures(tiles) => {
                let mut above = None;
                for layer in map.layer_infos() {
                    let of = layer.source_layer.as_deref().unwrap_or_default();
                    match (&*layer.layer_type, of) {
                        ("background", _) => {
                            // What shows where no picture is, such as without a network.
                            map.set_style_layer_property(&layer.id, "background-color", "\"#16222b\"")?;
                            continue;
                        }
                        ("line", "transportation" | "boundary") => {
                            map.set_style_layer_property(&layer.id, "line-opacity", "0.45")?;
                        }
                        ("symbol", _) => {
                            // A number on a road's sign is dark on its white sign.
                            if !layer.id.contains("shield") {
                                for (name, value) in [
                                    ("text-color", "\"#ffffff\""),
                                    ("text-halo-color", "\"rgba(10, 18, 24, 0.85)\""),
                                    ("text-halo-width", "1.4"),
                                    ("text-halo-blur", "0.4"),
                                ] {
                                    map.set_style_layer_property(&layer.id, name, value)?;
                                }
                            }
                        }
                        _ => {
                            map.remove_style_layer(&layer.id)?;
                            continue;
                        }
                    }
                    above.get_or_insert(layer.id);
                }
                let source = serde_json::json!({
                    "type": "raster", "tileSize": 256, "maxzoom": tiles.deepest, "tiles": [tiles.url],
                });
                map.add_style_source_json(GROUND, &source.to_string())?;
                let layer = serde_json::json!({ "id": GROUND, "type": "raster", "source": GROUND });
                map.add_style_layer_json(&layer.to_string(), above.as_deref())?;
                Ok(())
            }
            Ground::Hills(tiles) => {
                let source = serde_json::json!({
                    "type": "raster-dem", "tileSize": 256, "maxzoom": tiles.deepest, "encoding": "terrarium",
                    "tiles": [tiles.url],
                });
                map.add_style_source_json(GROUND, &source.to_string())?;
                let layer = serde_json::json!({
                    "id": GROUND, "type": "hillshade", "source": GROUND,
                    "paint": {
                        "hillshade-exaggeration": 0.6, "hillshade-shadow-color": "#3d3326",
                        "hillshade-highlight-color": "#ffffff", "hillshade-accent-color": "#5a4c38",
                    },
                });
                // Over woods and fields, and under water, roads and names.
                let above = map.layer_infos().into_iter().find(|layer| {
                    matches!(layer.source_layer.as_deref(), Some("waterway" | "water" | "transportation"))
                });
                map.add_style_layer_json(&layer.to_string(), above.map(|layer| layer.id).as_deref())?;
                Ok(())
            }
        }
    }
}
