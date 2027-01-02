//! A static offscreen map renderer backed by mln-rs on its own GPU device.

use std::sync::Arc;

use mln_rs::mln_engine::map::MapMode;
use mln_rs::mln_engine::storage::network_status::{NetworkStatus, Status};
use mln_rs::mln_style::size::Size;
use mln_rs::{BuiltinSourcesExt, ContextOptions, Map, MapOptions, MapTarget};

use crate::common::{Error, Result, hit, jump};
use crate::style::{FRAMES, offline, pins_geojson};
use crate::{Camera, Hit, Palette, Pin};

/// A rendered map image, as top-to-bottom premultiplied RGBA8 pixels.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Picture {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// An offline map drawn offscreen. [`Still::render`] blocks until resources
/// finish loading, so callers should run it off the UI thread.
pub struct Still {
    map: Map,
}

impl Still {
    /// Create an offscreen map of `width` by `height` logical pixels at
    /// `pixel_ratio` using the colors in `palette`.
    pub fn new(width: u32, height: u32, pixel_ratio: f32, palette: &Palette) -> Result<Still> {
        Still::with_style(width, height, pixel_ratio, &offline(palette))
    }

    /// Create a map from MapLibre style JSON in `style`. A style that contains
    /// an HTTP or HTTPS URL fails to render.
    fn with_style(width: u32, height: u32, pixel_ratio: f32, style: &str) -> Result<Still> {
        // Without an explicit network status, the context uses the
        // process-wide monitor and allows online requests.
        let status = NetworkStatus::new();
        status.set(Status::Offline);
        let context = mln_rs::context(&ContextOptions {
            network_status: Some(Arc::new(status)),
            ..ContextOptions::default()
        })?;
        let size = Size::new(width, height);
        let mut map = context.create_map(MapOptions {
            size,
            pixel_ratio,
            map_mode: MapMode::Static,
            ..MapOptions::default()
        })?;
        map.set_style_json(style)?;
        map.set_target(MapTarget::Offscreen { size, device: None })?;
        Ok(Still { map })
    }

    /// Replace the map's pins so the next [`Still::render`] call draws them.
    pub fn set_pins(&mut self, pins: &[Pin]) -> Result<()> {
        let data = mln_rs::parse_geojson(&pins_geojson(pins).to_string())
            .map_err(|e| Error(format!("the pins: {e}")))?;
        self.map.set_geojson_source_data(FRAMES, data)?;
        Ok(())
    }

    /// Set the camera to `camera` for the next [`Still::render`] call.
    pub fn jump(&mut self, camera: Camera) -> Result<()> {
        jump(&mut self.map, camera)
    }

    /// Render the map once all resources have loaded.
    pub fn render(&mut self) -> Result<Picture> {
        let image = self.map.render_still()?;
        Ok(Picture {
            width: image.size.width,
            height: image.size.height,
            rgba: image.data,
        })
    }

    /// The topmost pin or cluster in the last rendered image at logical pixel
    /// coordinates `x` and `y` from the top-left corner. Pins set after that
    /// render are not included.
    pub fn hit(&mut self, x: f64, y: f64) -> Result<Hit> {
        hit(&mut self.map, x, y)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_style_that_names_a_host_is_not_drawn() {
        let mut style: serde_json::Value = serde_json::from_str(&offline(&Palette::DARK)).unwrap();
        style["sources"]["far"] = serde_json::json!({
            "type": "raster",
            "tiles": ["https://tiles.example.invalid/{z}/{x}/{y}.png"],
            "tileSize": 256,
        });
        style["layers"].as_array_mut().unwrap().insert(
            1,
            serde_json::json!({ "id": "far", "type": "raster", "source": "far" }),
        );
        let mut map = match Still::with_style(64, 64, 1.0, &style.to_string()) {
            Ok(map) => map,
            Err(Error(e)) if e.contains("No adapter found") => {
                let required =
                    std::env::var_os("GREYCARD_REQUIRE_GPU").is_some_and(|v| !v.is_empty());
                assert!(!required, "GREYCARD_REQUIRE_GPU is set: {e}");
                eprintln!("skipped: no device to draw on: {e}");
                return;
            }
            Err(e) => panic!("a still map: {e}"),
        };
        let failed = map.render().unwrap_err();
        assert!(
            failed.0.contains("Online connectivity is disabled"),
            "{failed}"
        );
    }
}
