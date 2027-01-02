//! `greycard-map` renders frame positions as pins and clusters on an offline
//! map with mln-rs.
//!
//! This crate keeps all mln-rs types private so breaking changes in its 0.0.x
//! API stay isolated here. Callers pass [`Pin`] values and receive [`Picture`]
//! and [`Hit`] values.
//!
//! [`Still`] renders a map offscreen on its own GPU device. The base map is
//! compiled into the binary, and rendering makes no network requests.

mod common;
mod still;
mod style;

pub use common::{Error, Result};
pub use greycard_core::exif::Position;
pub use still::{Picture, Still};
pub use style::Palette;

/// A frame's position to draw on the map.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pin {
    /// The caller's frame id, which [`Hit`] gives back.
    pub id: i64,
    pub at: Position,
    pub selected: bool,
}

/// What is at a point of the map.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Hit {
    Nothing,
    /// A single unclustered pin matched at the point, with its frame id.
    Pin(i64),
    /// A cluster matched at the point, with its member frame ids in ascending
    /// order.
    Cluster(Vec<i64>),
}

/// The map's center and zoom level, where 0 covers the whole world and about
/// 16 covers a street. Bearing and pitch are always zero.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Camera {
    pub lat: f64,
    pub lon: f64,
    pub zoom: f64,
}

impl Camera {
    /// The whole world, the default view.
    pub const WORLD: Camera = Camera {
        lat: 20.0,
        lon: 0.0,
        zoom: 1.0,
    };

    /// A camera that fits all `points` inside a `width` by `height`
    /// logical-pixel view with `pad` pixels of margin on each edge, capped at
    /// zoom `most` (0 or more, used directly for a single point). It returns
    /// `None` when `points` is empty. Points spanning the 180° meridian are
    /// fitted the long way around.
    pub fn fitting(
        points: &[Position],
        width: f64,
        height: f64,
        pad: f64,
        most: f64,
    ) -> Option<Camera> {
        let first = points.first()?;
        let (mut x0, mut y0) = mercator(*first);
        let (mut x1, mut y1) = (x0, y0);
        for &p in &points[1..] {
            let (x, y) = mercator(p);
            (x0, x1, y0, y1) = (x0.min(x), x1.max(x), y0.min(y), y1.max(y));
        }
        // MapLibre's world is 512 logical pixels wide at zoom 0.
        let room_x = (width - 2.0 * pad).max(1.0);
        let room_y = (height - 2.0 * pad).max(1.0);
        let fits = |span: f64, room: f64| {
            if span > 0.0 {
                (room / (span * 512.0)).log2()
            } else {
                most
            }
        };
        let zoom = fits(x1 - x0, room_x)
            .min(fits(y1 - y0, room_y))
            .min(most)
            .max(0.0);
        let (lat, lon) = unmercator((x0 + x1) / 2.0, (y0 + y1) / 2.0);
        Some(Camera { lat, lon, zoom })
    }
}

/// Project a geographic position onto the Web Mercator unit square, where both
/// coordinates run from 0 to 1 and `y` increases downward.
fn mercator(p: Position) -> (f64, f64) {
    let lat = p.latitude().clamp(-85.051_128, 85.051_128).to_radians();
    let x = (p.longitude() + 180.0) / 360.0;
    let y = (1.0 - (lat.tan() + 1.0 / lat.cos()).ln() / std::f64::consts::PI) / 2.0;
    (x, y)
}

/// Convert Web Mercator unit-square coordinates back to latitude and longitude
/// in degrees.
fn unmercator(x: f64, y: f64) -> (f64, f64) {
    let lon = x * 360.0 - 180.0;
    let n = std::f64::consts::PI * (1.0 - 2.0 * y);
    (n.sinh().atan().to_degrees(), lon)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(lat: f64, lon: f64) -> Position {
        Position::new(lat, lon, None).unwrap()
    }

    #[test]
    fn a_fit_takes_in_every_point() {
        assert_eq!(Camera::fitting(&[], 800.0, 600.0, 40.0, 15.0), None);
        let one = Camera::fitting(&[at(47.6, -122.3)], 800.0, 600.0, 40.0, 15.0).unwrap();
        assert!((one.lat - 47.6).abs() < 1e-9 && (one.lon + 122.3).abs() < 1e-9);
        assert_eq!(one.zoom, 15.0);
        // Seattle and Portland (about 2.1° apart in latitude) fit in 600 px at
        // around zoom 6.
        let two = Camera::fitting(
            &[at(47.6, -122.3), at(45.5, -122.7)],
            800.0,
            600.0,
            40.0,
            15.0,
        )
        .unwrap();
        assert!((two.lon + 122.5).abs() < 1e-9, "{two:?}");
        assert!(two.lat > 45.5 && two.lat < 47.6, "{two:?}");
        assert!(two.zoom > 5.5 && two.zoom < 7.0, "{two:?}");
        // A wide span across the globe zooms out to cover the whole world.
        let wide = Camera::fitting(
            &[at(60.0, -170.0), at(-40.0, 170.0)],
            800.0,
            600.0,
            40.0,
            15.0,
        )
        .unwrap();
        assert!(wide.zoom < 1.0, "{wide:?}");
    }

    #[test]
    fn a_fit_is_finite_at_the_poles_and_in_a_view_with_no_room() {
        let poles = [at(90.0, 0.0), at(-90.0, 0.0)];
        for (width, height, pad) in [(800.0, 600.0, 40.0), (50.0, 50.0, 40.0), (0.0, 0.0, 0.0)] {
            let camera = Camera::fitting(&poles, width, height, pad, 15.0).unwrap();
            assert!((0.0..0.1).contains(&camera.zoom), "{camera:?}");
            assert!(camera.lat.abs() < 1e-6 && camera.lon == 0.0, "{camera:?}");
        }
        // Two frames at the same position produce the same zoom as a single
        // frame.
        let same = Camera::fitting(&[at(1.0, 2.0); 2], 800.0, 600.0, 40.0, 15.0).unwrap();
        assert_eq!(same.zoom, 15.0);
    }
}
