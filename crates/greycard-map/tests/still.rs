//! Offscreen map rendering, pins, clusters, and hit testing.

use greycard_map::{Camera, Error, Hit, Palette, Picture, Pin, Position, Still};

/// A 256 by 256 logical-pixel map, or `None` on a machine with no GPU so the
/// test skips rendering. When `GREYCARD_REQUIRE_GPU` is set, as in Linux CI, a
/// missing GPU fails the test.
fn drawing(pixel_ratio: f32) -> Option<Still> {
    match Still::new(256, 256, pixel_ratio, &Palette::DARK) {
        Ok(map) => Some(map),
        Err(Error(e)) if e.contains("No adapter found") => {
            let required = std::env::var_os("GREYCARD_REQUIRE_GPU").is_some_and(|v| !v.is_empty());
            assert!(!required, "GREYCARD_REQUIRE_GPU is set: {e}");
            eprintln!("skipped: no device to draw on: {e}");
            None
        }
        Err(e) => panic!("a still map: {e}"),
    }
}

fn pin(id: i64, lat: f64, lon: f64, selected: bool) -> Pin {
    Pin {
        id,
        at: Position::new(lat, lon, None).unwrap(),
        selected,
    }
}

fn look(lat: f64, lon: f64, zoom: f64) -> Camera {
    Camera { lat, lon, zoom }
}

fn pixel(p: &Picture, x: u32, y: u32) -> [u8; 3] {
    let at = (y as usize * p.width as usize + x as usize) * 4;
    p.rgba[at..at + 3].try_into().unwrap()
}

/// Whether two RGB colors match within two steps per channel.
fn close(a: [u8; 3], b: [u8; 3]) -> bool {
    a.iter().zip(b).all(|(a, b)| a.abs_diff(b) <= 2)
}

// The RGB values in `Palette::DARK`.
const GROUND: [u8; 3] = [0x16, 0x19, 0x1c];
const LAND: [u8; 3] = [0x23, 0x28, 0x2d];
const PIN: [u8; 3] = [0xec, 0xec, 0xec];
const CHOSEN: [u8; 3] = [0x5b, 0x8d, 0xef];

#[test]
fn a_pin_is_drawn_where_its_frame_was_taken_and_answers_a_click() {
    let Some(mut map) = drawing(1.0) else {
        return;
    };
    map.jump(look(5.0, 5.0, 4.0)).unwrap();
    // This id exceeds 2^53, which an IEEE 754 double would round.
    let id = i64::MAX - 1;
    map.set_pins(&[pin(id, 5.0, 5.0, true)]).unwrap();
    let picture = map.render().unwrap();
    assert_eq!((picture.width, picture.height), (256, 256));
    let center = pixel(&picture, 128, 128);
    assert!(close(center, CHOSEN), "the pin is {center:?}");
    assert_eq!(map.hit(128.0, 128.0).unwrap(), Hit::Pin(id));
    assert_eq!(map.hit(20.0, 20.0).unwrap(), Hit::Nothing);

    // A new set of pins replaces the old one.
    map.set_pins(&[pin(-7, 5.0, 5.0, false)]).unwrap();
    let picture = map.render().unwrap();
    let center = pixel(&picture, 128, 128);
    assert!(close(center, PIN), "the pin is {center:?}");
    assert_eq!(map.hit(128.0, 128.0).unwrap(), Hit::Pin(-7));
}

#[test]
fn a_map_at_two_pixels_a_point_is_twice_the_size_and_clicked_in_points() {
    let Some(mut map) = drawing(2.0) else {
        return;
    };
    map.jump(look(5.0, 5.0, 4.0)).unwrap();
    map.set_pins(&[pin(1, 5.0, 5.0, true)]).unwrap();
    let picture = map.render().unwrap();
    assert_eq!((picture.width, picture.height), (512, 512));
    let center = pixel(&picture, 256, 256);
    assert!(close(center, CHOSEN), "the pin is {center:?}");
    assert_eq!(map.hit(128.0, 128.0).unwrap(), Hit::Pin(1));
}

#[test]
fn the_land_and_the_sea_are_where_they_are_on_the_earth() {
    let Some(mut map) = drawing(1.0) else {
        return;
    };
    // Each coordinate lies away from the 10° graticule lines.
    for (what, at, color) in [
        ("the Sahara", look(24.0, 15.0, 5.0), LAND),
        ("the Pacific", look(5.0, -145.0, 5.0), GROUND),
        ("Australia", look(-25.0, 135.0, 5.0), LAND),
    ] {
        map.jump(at).unwrap();
        let center = pixel(&map.render().unwrap(), 128, 128);
        assert!(close(center, color), "{what} is {center:?}");
    }
}

#[test]
fn pins_close_together_gather_into_a_cluster_of_them_all() {
    let Some(mut map) = drawing(1.0) else {
        return;
    };
    // Twelve frames are placed a few meters apart with one selected, and a
    // thirteenth frame is placed far away so it stays outside the cluster.
    let mut pins: Vec<Pin> = (1..=12)
        .rev()
        .map(|id| pin(id, 47.6553 + id as f64 * 1e-5, -122.3035, id == 3))
        .collect();
    pins.push(pin(13, 47.6553, -112.3035, false));
    map.set_pins(&pins).unwrap();
    map.jump(look(47.6553, -122.3035, 3.0)).unwrap();
    let picture = map.render().unwrap();
    assert_eq!(
        map.hit(128.0, 128.0).unwrap(),
        Hit::Cluster((1..=12).collect())
    );
    // Away from the count's text, the disc has the selected color.
    let disc = pixel(&picture, 128, 116);
    assert!(close(disc, CHOSEN), "the disc is {disc:?}");
}

#[test]
fn a_click_answers_for_the_pins_last_drawn() {
    let Some(mut map) = drawing(1.0) else {
        return;
    };
    let pair = |a, b| [pin(a, 5.0, 5.0, false), pin(b, 5.0001, 5.0, false)];
    map.jump(look(5.0, 5.0, 3.0)).unwrap();
    map.set_pins(&pair(1, 2)).unwrap();
    map.render().unwrap();
    for pins in [&pair(100, 101)[..], &[]] {
        map.set_pins(pins).unwrap();
        assert_eq!(map.hit(128.0, 128.0).unwrap(), Hit::Cluster(vec![1, 2]));
    }
    map.render().unwrap();
    assert_eq!(map.hit(128.0, 128.0).unwrap(), Hit::Nothing);
}
