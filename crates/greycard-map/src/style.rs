//! The offline MapLibre style JSON.
//!
//! The style combines an embedded base map (background, Natural Earth land
//! polygons, and a graticule) with a clustered GeoJSON source ([`FRAMES`]) and
//! layers for cluster discs, cluster counts, and individual pins.

use serde_json::{Value, json};

use crate::Pin;

/// The GeoJSON source id for frame pins and clusters.
pub(crate) const FRAMES: &str = "gc-frames";
/// The layer id for cluster circles, which hit testing queries.
pub(crate) const CLUSTERS: &str = "gc-clusters";
/// The layer id for unclustered pin circles, which hit testing queries.
pub(crate) const PINS: &str = "gc-pins";
/// The layer id for cluster count labels.
const COUNTS: &str = "gc-counts";

/// The map's colors, as `#rrggbb` hex strings. `chosen` and `chosen_ring`
/// apply to a selected pin and to any cluster that contains a selected pin.
#[derive(Debug, Clone, Copy)]
pub struct Palette {
    pub ground: &'static str,
    pub land: &'static str,
    pub graticule: &'static str,
    pub pin: &'static str,
    pub pin_ink: &'static str,
    pub chosen: &'static str,
    pub chosen_ring: &'static str,
}

impl Palette {
    /// For the dark theme.
    pub const DARK: Palette = Palette {
        ground: "#16191c",
        land: "#23282d",
        graticule: "#2c3238",
        pin: "#ececec",
        pin_ink: "#121212",
        chosen: "#5b8def",
        chosen_ring: "#ffffff",
    };
    /// For the light theme.
    pub const LIGHT: Palette = Palette {
        ground: "#e3e7ea",
        land: "#f7f8f9",
        graticule: "#d4d8dc",
        pin: "#2a2a2a",
        pin_ink: "#ffffff",
        chosen: "#2f6fe0",
        chosen_ring: "#ffffff",
    };
}

/// Natural Earth's public-domain 1:110m land polygons (`ne_110m_land` from
/// naturalearthdata.com) with coordinates rounded to 0.01°.
const LAND: &str = include_str!("../assets/land-110m.geojson");

/// The font requested for cluster counts. Because the style has no glyph URL,
/// mln-rs falls back to system fonts.
const COUNT_FONT: &str = "Noto Sans Regular";

/// Build an offline MapLibre style JSON string with the embedded base map and
/// an empty [`FRAMES`] source.
pub(crate) fn offline(palette: &Palette) -> String {
    let land: Value = serde_json::from_str(LAND).expect("the land is GeoJSON");
    let mut layers = base_layers(palette);
    layers.extend(frame_layers(palette));
    json!({
        "version": 8,
        "name": "greycard offline",
        "sources": {
            "gc-land": { "type": "geojson", "data": land },
            "gc-graticule": { "type": "geojson", "data": graticule(10.0) },
            FRAMES: {
                "type": "geojson",
                "data": pins_geojson(&[]),
                "cluster": true,
                "clusterRadius": 48,
                "clusterMaxZoom": 16,
                // The count of selected pins in each cluster so the style can
                // pick the selected colors.
                "clusterProperties": { "sel": ["+", ["get", "sel"]] },
            },
        },
        "layers": layers,
    })
    .to_string()
}

/// Build the base map layers from bottom to top.
fn base_layers(palette: &Palette) -> Vec<Value> {
    vec![
        json!({
            "id": "gc-ground",
            "type": "background",
            "paint": { "background-color": palette.ground },
        }),
        json!({
            "id": "gc-land",
            "type": "fill",
            "source": "gc-land",
            "paint": { "fill-color": palette.land, "fill-antialias": true },
        }),
        json!({
            "id": "gc-graticule",
            "type": "line",
            "source": "gc-graticule",
            "paint": { "line-color": palette.graticule, "line-width": 1 },
        }),
    ]
}

/// Build the frame layers from bottom to top: cluster discs, cluster counts,
/// and pins.
fn frame_layers(palette: &Palette) -> Vec<Value> {
    // `yes` when a pin is selected or a cluster contains a selected pin.
    let chosen =
        |yes: Value, no: Value| -> Value { json!(["case", [">", ["get", "sel"], 0], yes, no]) };
    let disc = |id: &str, filter: Value, radius: Value| {
        json!({
            "id": id,
            "type": "circle",
            "source": FRAMES,
            "filter": filter,
            "paint": {
                "circle-color": chosen(json!(palette.chosen), json!(palette.pin)),
                "circle-radius": radius,
                "circle-stroke-color": chosen(json!(palette.chosen_ring), json!(palette.pin_ink)),
                "circle-stroke-width": chosen(json!(2), json!(1.5)),
            },
        })
    };
    vec![
        disc(
            CLUSTERS,
            json!(["has", "point_count"]),
            json!([
                "step",
                ["get", "point_count"],
                13,
                10,
                16,
                100,
                19,
                1000,
                22
            ]),
        ),
        json!({
            "id": COUNTS,
            "type": "symbol",
            "source": FRAMES,
            "filter": ["has", "point_count"],
            "layout": {
                "text-field": ["get", "point_count_abbreviated"],
                "text-font": [COUNT_FONT],
                "text-size": 11,
                "text-allow-overlap": true,
                "text-ignore-placement": true,
            },
            "paint": {
                "text-color": chosen(json!(palette.chosen_ring), json!(palette.pin_ink)),
            },
        }),
        disc(PINS, json!(["!", ["has", "point_count"]]), json!(6)),
    ]
}

/// Encode `pins` as a GeoJSON FeatureCollection with `id` and `sel` (0 or 1)
/// properties.
pub(crate) fn pins_geojson(pins: &[Pin]) -> Value {
    let features: Vec<Value> = pins
        .iter()
        .map(|p| {
            json!({
                "type": "Feature",
                "id": p.id,
                "geometry": { "type": "Point", "coordinates": [p.at.longitude(), p.at.latitude()] },
                "properties": { "id": p.id, "sel": u8::from(p.selected) },
            })
        })
        .collect();
    json!({ "type": "FeatureCollection", "features": features })
}

/// Build a GeoJSON graticule with lines every `step` degrees.
fn graticule(step: f64) -> Value {
    let mut lines = Vec::new();
    let mut lon = -180.0;
    while lon <= 180.0 {
        lines.push(json!([[lon, -85.0], [lon, 85.0]]));
        lon += step;
    }
    let mut lat = -80.0;
    while lat <= 80.0 {
        lines.push(json!([[-180.0, lat], [180.0, lat]]));
        lat += step;
    }
    json!({
        "type": "Feature",
        "properties": {},
        "geometry": { "type": "MultiLineString", "coordinates": lines },
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Position;

    #[test]
    fn pins_carry_their_ids_and_whether_they_are_selected() {
        let at = Position::new(47.6553, -122.3035, None).unwrap();
        let pin = |id, selected| Pin { id, at, selected };
        let g = pins_geojson(&[pin(7, true), pin(9, false)]);
        let f = &g["features"];
        assert_eq!(f[0]["properties"]["id"], 7);
        assert_eq!(f[0]["properties"]["sel"], 1);
        assert_eq!(f[1]["properties"]["sel"], 0);
        // GeoJSON uses [longitude, latitude] order.
        assert_eq!(f[0]["geometry"]["coordinates"], json!([-122.3035, 47.6553]));
    }

    #[test]
    fn the_offline_style_names_no_host_and_stacks_its_layers() {
        for palette in [Palette::DARK, Palette::LIGHT] {
            let style: Value = serde_json::from_str(&offline(&palette)).unwrap();
            assert!(!style.to_string().contains("://"));
            assert!(style.get("glyphs").is_none() && style.get("sprite").is_none());
            let ids: Vec<&str> = style["layers"]
                .as_array()
                .unwrap()
                .iter()
                .map(|l| l["id"].as_str().unwrap())
                .collect();
            assert_eq!(
                ids,
                [
                    "gc-ground",
                    "gc-land",
                    "gc-graticule",
                    CLUSTERS,
                    COUNTS,
                    PINS
                ]
            );
            assert!(style["sources"]["gc-land"]["data"]["features"][0].is_object());
        }
    }
}
