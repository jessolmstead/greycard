//! Known bad photosites for one body, supplied for one CLI run.

use std::path::Path;

use anyhow::{Context, Result, ensure};
use greycard_core::RawFrame;
use greycard_core::opcodes::{BadPixels, MosaicOp, OpcodeList};
use greycard_core::raw::SensorLayout;
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FileMap {
    model: String,
    body_serial: String,
    raw_width: usize,
    raw_height: usize,
    pixels: Vec<[u32; 2]>,
}

/// A validated map. Keep the serial out of diagnostics and edit history.
pub struct DefectMap {
    map: FileMap,
    pub(crate) digest: blake3::Hash,
}

impl DefectMap {
    pub fn read(path: &Path) -> Result<Self> {
        std::fs::read(path)
            .map_err(anyhow::Error::from)
            .and_then(|bytes| Self::parse(&bytes))
            .with_context(|| format!("reading defect map {}", path.display()))
    }

    fn parse(bytes: &[u8]) -> Result<Self> {
        // A byte order mark, which some editors put on the front, is not JSON.
        let bytes = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes);
        // A serde type error can echo the serial supplied by the user.
        let map: FileMap = serde_json::from_slice(bytes).map_err(|e| {
            anyhow::anyhow!(
                "invalid defect map at line {}, column {}. Expected model and body_serial strings, raw_width, raw_height, and pixels as [x, y] pairs",
                e.line(), e.column()
            )
        })?;
        ensure!(
            !map.model.trim().is_empty() && !map.body_serial.trim().is_empty(),
            "model and body_serial must not be blank"
        );
        ensure!(
            map.raw_width > 0 && map.raw_height > 0,
            "RAW dimensions must be positive"
        );
        for &[x, y] in &map.pixels {
            ensure!(
                (x as usize) < map.raw_width
                    && (y as usize) < map.raw_height
                    && i32::try_from(x).is_ok()
                    && i32::try_from(y).is_ok(),
                "invalid full RAW coordinate [{x}, {y}]"
            );
        }
        Ok(Self {
            map,
            digest: blake3::hash(bytes),
        })
    }

    fn mismatch(&self, frame: &RawFrame, serial: Option<&str>) -> Option<&'static str> {
        if matches!(frame.layout, SensorLayout::Linear) {
            return Some("linear image");
        }
        let map = &self.map;
        let model = frame
            .shot
            .camera
            .as_ref()
            .map(|c| c.model.trim())
            .unwrap_or_default();
        let serial = serial.unwrap_or_default().trim();
        if model.is_empty() {
            Some("missing camera model")
        } else if model != map.model.trim() {
            Some("different camera model")
        } else if serial.is_empty() {
            Some("missing body serial")
        } else if serial != map.body_serial.trim() {
            Some("different body serial")
        } else if (frame.width, frame.height) != (map.raw_width, map.raw_height) {
            Some("different RAW dimensions")
        } else {
            None
        }
    }

    /// List one counts from the full mosaic's origin, row first. Let
    /// preparation place the list on the crop before taking measurements.
    pub fn apply(&self, path: &Path, frame: &mut RawFrame, serial: Option<&str>) {
        if let Some(reason) = self.mismatch(frame, serial) {
            tracing::warn!("{}: skipping defect map ({reason})", path.display());
            return;
        }
        if self.map.pixels.is_empty() {
            return;
        }
        // Share the first explicit full-mosaic list's mask so its bad
        // sites and ours cannot feed one another. Leave any later
        // camera operations in their original order.
        let listed = self.map.pixels.iter().map(|&[x, y]| [y as i32, x as i32]);
        let ops = &mut frame.dng.mosaic;
        if let Some(points) = ops.iter_mut().find_map(|op| match op {
            MosaicOp::BadPixels(OpcodeList::One, BadPixels::List { points, .. }) => Some(points),
            _ => None,
        }) {
            points.extend(listed);
        } else {
            ops.insert(
                0,
                MosaicOp::BadPixels(
                    OpcodeList::One,
                    BadPixels::List {
                        phase: 0,
                        points: listed.collect(),
                        rects: vec![],
                    },
                ),
            );
        }
        tracing::info!(
            "{}: defect map matched ({} sites)",
            path.display(),
            self.map.pixels.len()
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use greycard_core::develop::{DevelopSettings, prepare_before_ca};
    use greycard_core::raw::{CameraTags, Rect, Samples};

    const MAP: &str = r#"{"model":"Test Cam","body_serial":"001","raw_width":160,"raw_height":120,"pixels":[[0,0],[12,8],[52,30],[53,30],[54,30],[159,119]]}"#;

    fn frame() -> RawFrame {
        let mut frame = (*crate::walk::tests::frame()).clone();
        frame.shot.camera = CameraTags::new("Test", "Test Cam");
        frame
    }

    #[test]
    fn invalid_defect_maps_fail_before_developing() {
        for bad in [
            MAP.replace("001", " "),
            MAP.replace("Test Cam", ""),
            MAP.replace("159", "160"),
            MAP.replace("119", "120"),
            MAP.replace("[0,0]", "[0,-1]"),
            MAP.replace("[0,0]", "[1]"),
            MAP.replace("body_serial", "serial"),
            MAP.replace("\"001\"", "1234567"),
        ] {
            let Err(error) = DefectMap::parse(bad.as_bytes()) else {
                panic!("accepted invalid map")
            };
            assert!(!error.to_string().contains("1234567"));
        }
    }

    #[test]
    fn a_defect_map_may_begin_with_a_byte_order_mark() {
        let plain = DefectMap::parse(MAP.as_bytes()).unwrap();
        let marked = DefectMap::parse(format!("\u{feff}{MAP}").as_bytes()).unwrap();
        assert_eq!(marked.map.pixels, plain.map.pixels);
        assert_eq!(marked.digest, plain.digest);
    }

    #[test]
    fn defect_map_requires_the_same_body_and_full_mosaic() {
        let map = DefectMap::parse(MAP.as_bytes()).unwrap();
        let mut raw = frame();
        for serial in [None, Some(""), Some("1"), Some("002")] {
            map.apply(Path::new("test.nef"), &mut raw, serial);
            assert!(raw.dng.mosaic.is_empty());
        }
        let check = |raw: &RawFrame| map.mismatch(raw, Some("001"));
        assert_eq!(check(&raw), None);
        raw.width -= 1;
        assert!(check(&raw).is_some());
        raw.width += 1;
        raw.height -= 1;
        assert!(check(&raw).is_some());
        raw.height += 1;
        raw.shot.camera = CameraTags::new("Test", "Other");
        assert!(check(&raw).is_some());
        raw.shot.camera = None;
        assert!(check(&raw).is_some());
    }

    #[test]
    fn defect_map_uses_full_mosaic_rows_before_the_second_list() {
        let mut raw = frame();
        raw.dng.mosaic.push(MosaicOp::BadPixels(
            OpcodeList::Two,
            BadPixels::Constant { value: 0, phase: 0 },
        ));
        let map = DefectMap::parse(MAP.as_bytes()).unwrap();
        map.apply(Path::new("test.nef"), &mut raw, Some("001"));
        let MosaicOp::BadPixels(OpcodeList::One, BadPixels::List { points, .. }) =
            &raw.dng.mosaic[0]
        else {
            panic!("expected a first-list repair")
        };
        assert_eq!(
            points,
            &[[0, 0], [8, 12], [30, 52], [30, 53], [30, 54], [119, 159]]
        );
        assert_eq!(raw.dng.mosaic.len(), 2);
    }

    #[test]
    fn defect_map_and_dng_neighbors_are_repaired_as_one_cluster() {
        let mut raw = frame();
        let Samples::U16(samples) = &mut raw.samples else {
            unreachable!()
        };
        for x in 52..=56 {
            samples[30 * raw.width + x] = 4000;
        }
        let list = |points| {
            MosaicOp::BadPixels(
                OpcodeList::One,
                BadPixels::List {
                    phase: 0,
                    points,
                    rects: vec![],
                },
            )
        };
        let mut reference = raw.clone();
        reference.dng.mosaic.push(list(vec![
            [0, 0],
            [8, 12],
            [30, 52],
            [30, 53],
            [30, 54],
            [30, 55],
            [30, 56],
            [119, 159],
        ]));
        raw.dng.mosaic.push(list(vec![[30, 55], [30, 56]]));
        let map = DefectMap::parse(MAP.as_bytes()).unwrap();
        map.apply(Path::new("test.nef"), &mut raw, Some("001"));
        let prepare = |raw: &RawFrame| {
            prepare_before_ca(raw, &DevelopSettings::default(), false)
                .unwrap()
                .samples
        };
        assert!(prepare(&raw) == prepare(&reference));
    }

    #[test]
    fn defect_map_repairs_the_cropped_corner_and_cluster_without_automatic_repair() {
        let map = DefectMap::parse(MAP.as_bytes()).unwrap();
        let mut raw = frame();
        raw.crop = Some(Rect {
            x: 12,
            y: 8,
            width: 136,
            height: 104,
        });
        raw.samples = Samples::U16(vec![500; raw.width * raw.height]);
        let settings = DevelopSettings {
            hot_pixels: None,
            ..Default::default()
        };
        let prepare = |raw: &RawFrame| prepare_before_ca(raw, &settings, false).unwrap().samples;
        let clean = prepare(&raw);
        let Samples::U16(samples) = &mut raw.samples else {
            unreachable!()
        };
        for (x, y) in [(12, 8), (52, 30), (53, 30), (54, 30)] {
            samples[y * raw.width + x] = 4000;
        }
        assert!(prepare(&raw) != clean);
        map.apply(Path::new("test.nef"), &mut raw, Some("001"));
        assert_eq!(raw.dng.mosaic.len(), 1);
        let repaired = prepare(&raw);
        assert!(
            repaired
                .iter()
                .zip(&clean)
                .all(|(a, b)| (a - b).abs() < 1e-6)
        );
    }
}
