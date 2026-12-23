//! What a user's own raws and the DNGs Adobe DNG Converter made of them
//! teach: where each body's raws open at an ISO so that a raw and its
//! DNG open alike ([`greycard_edit::learned`]).
//!
//! A DNG is put with its raw by the name it keeps of it
//! (`OriginalRawFileName`), the body, and the capture time, all three.
//! The number then comes from the DNG's `BaselineExposure` and the two
//! files' levels ([`zero`]), which holds only where the DNG kept the
//! raw's own numbers. So both files are decoded and the numbers
//! compared, photosite by photosite ([`numbers_apart`]): a linear DNG
//! has no photosites left, and a lossy one may be on another scale.
//! What cannot be shown is refused with its reason, never guessed.
//!
//! The pieces the files' metadata is in say which pairs there are, and a
//! few of each body and ISO are decoded ([`TRIED`]), so a library whose
//! every raw has its DNG is learned from in minutes.

use std::collections::{BTreeMap, HashMap};
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use greycard_core::RawFrame;
use greycard_core::decode::{self, Decoder, Probe, RawlerDecoder};
use greycard_core::raw::{LevelPattern, Rect, Samples, SensorLayout, camera_name};
use greycard_edit::baseline::{FILE_LIFT_FLOOR, for_body, key};
use greycard_edit::learned::{Learned, zero};

/// How far apart the two files' numbers may be, as a share of the raw's
/// own at the median photosite: a hundredth, 0.014 stops. A lossless DNG
/// is at nought.
const APART: f32 = 0.01;

/// How far apart the two files' blacks may be, as a share of the raw's
/// range: a thousandth, under 0.03 stops down to 5% of white. A
/// Fujifilm's are a count or two apart.
const BLACK_APART: f32 = 0.001;

/// The most stops a body's learned zero may sit from its own number.
/// Adobe's tags put every body measured within 0.7; past a stop the tag
/// holds a setting of that one frame's that we do not read (a dynamic
/// range mode of an older Fujifilm), which another frame may not have.
const MOST: f32 = 1.0;

/// The pairs of a body at an ISO that are decoded, taken evenly over
/// what is there: Adobe's tag is one number for them all, so the rest
/// only say it again.
const TRIED: usize = 5;

/// How many more of them are decoded in the place of those refused: a
/// folder of lossy DNGs with a few lossless ones among them still
/// teaches, and one of lossy ones alone comes to an end.
const SPARE: usize = 15;

/// Why a DNG teaches nothing.
#[derive(Debug, Clone, PartialEq)]
pub enum Refused {
    /// No Adobe program wrote it: a camera's own DNG, as a rule, which
    /// was never one of a pair.
    NotAdobes,
    /// It cannot be shown to hold its raw's own numbers, or its raw is
    /// not here: the reason.
    Doubtful(String),
}

impl fmt::Display for Refused {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Refused::NotAdobes => f.write_str("not written by an Adobe program"),
            Refused::Doubtful(why) => f.write_str(why),
        }
    }
}

impl From<String> for Refused {
    fn from(why: String) -> Self {
        Refused::Doubtful(why)
    }
}

impl From<&str> for Refused {
    fn from(why: &str) -> Self {
        Refused::Doubtful(why.into())
    }
}

/// What one DNG came to.
#[derive(Debug, Clone, PartialEq)]
pub struct Read {
    pub dng: PathBuf,
    pub result: Result<Pair, Refused>,
}

/// What [`learn`] says as it goes.
#[derive(Debug)]
pub enum Step<'a> {
    /// The DNGs whose heads are read, to find their raws.
    Finding { done: usize, of: usize },
    /// The pairs decoded and compared.
    Comparing { done: usize, of: usize },
    /// One DNG done with.
    Read(&'a Read),
}

/// A raw and its DNG, and the zero they give.
#[derive(Debug, Clone, PartialEq)]
pub struct Pair {
    pub raw: PathBuf,
    pub camera: String,
    pub iso: u32,
    /// The stops the body's raws open at, at this ISO.
    pub zero: f32,
}

/// What the pairs taught about one body at one ISO.
#[derive(Debug, Clone, PartialEq)]
pub struct Lesson {
    pub camera: String,
    pub iso: u32,
    pub pairs: usize,
    /// The zero; or, of pairs that disagree, the lowest and the highest.
    pub zero: Result<f32, (f32, f32)>,
    /// The body's own number, where its raws opened with nothing learned.
    pub body: f32,
}

/// Read the DNGs among `paths` (files, and folders' files but not their
/// subfolders') against the raws among them, and what they teach
/// ([`learn`]).
pub fn learn_from(
    paths: &[PathBuf],
    stop: &AtomicBool,
    said: impl FnMut(Step),
) -> std::io::Result<Vec<Lesson>> {
    Ok(learn(&listed(paths)?, stop, said))
}

/// Read the DNGs among `files` against the raws among them, each step
/// told to `said`, and what they teach together. Nothing once `stop` is
/// set: half the pairs could miss the one that disagrees.
pub fn learn(files: &[PathBuf], stop: &AtomicBool, mut said: impl FnMut(Step)) -> Vec<Lesson> {
    let mut dngs = Vec::new();
    let mut raws: HashMap<String, Vec<PathBuf>> = HashMap::new();
    for path in files {
        if decode::may_be_dng(path) {
            dngs.push(path);
        } else if decode::is_raw_path(path)
            && let Some(name) = path.file_name().and_then(|n| n.to_str())
        {
            raws.entry(name.to_lowercase())
                .or_default()
                .push(path.clone());
        }
    }
    let mut found: BTreeMap<(String, u32), Vec<Found>> = BTreeMap::new();
    for (i, dng) in dngs.iter().enumerate() {
        if stop.load(Ordering::Relaxed) {
            return Vec::new();
        }
        match find(dng, &raws) {
            Ok(f) => found.entry((f.camera.clone(), f.iso)).or_default().push(f),
            Err(why) => said(Step::Read(&Read {
                dng: dng.to_path_buf(),
                result: Err(why),
            })),
        }
        said(Step::Finding {
            done: i + 1,
            of: dngs.len(),
        });
    }
    let mut pairs = Vec::new();
    let mut done = 0;
    let mut of: usize = found.values().map(|group| group.len().min(TRIED)).sum();
    for group in found.values() {
        let order = in_turn(group);
        // How many of `order` are to be compared as things stand: one
        // more for each refused, while there are more.
        let mut wanted = order.len().min(TRIED);
        let mut i = 0;
        while i < wanted {
            if stop.load(Ordering::Relaxed) {
                return Vec::new();
            }
            let read = Read {
                dng: order[i].dng.clone(),
                result: compare(order[i]),
            };
            said(Step::Read(&read));
            i += 1;
            done += 1;
            match read.result {
                Ok(pair) => pairs.push(pair),
                Err(_) if wanted < order.len() => {
                    wanted += 1;
                    of += 1;
                }
                Err(_) => {}
            }
            said(Step::Comparing { done, of });
        }
    }
    lessons(&pairs)
}

/// The pairs of `group` in the order they are decoded: [`TRIED`] over the
/// whole of it, then [`SPARE`] over the rest.
fn in_turn<T>(group: &[T]) -> Vec<&T> {
    let all: Vec<usize> = (0..group.len()).collect();
    let mut order: Vec<usize> = evenly(&all, TRIED).copied().collect();
    let rest: Vec<usize> = all.into_iter().filter(|i| !order.contains(i)).collect();
    order.extend(evenly(&rest, SPARE));
    order.into_iter().map(|i| &group[i]).collect()
}

/// `most` of `all` at the most, the first and the last with them.
fn evenly<T>(all: &[T], most: usize) -> impl Iterator<Item = &T> {
    let n = all.len().min(most);
    (0..n).map(move |i| &all[i * (all.len() - 1) / (n - 1).max(1)])
}

/// The files `paths` name, a folder by the files in it, in order, each
/// once.
fn listed(paths: &[PathBuf]) -> std::io::Result<Vec<PathBuf>> {
    let mut out = Vec::new();
    for path in paths {
        if path.is_dir() {
            for entry in std::fs::read_dir(path)? {
                let entry = entry?.path();
                if entry.is_file() {
                    out.push(entry);
                }
            }
        } else {
            std::fs::metadata(path)?;
            out.push(path.clone());
        }
    }
    out.sort();
    out.dedup();
    Ok(out)
}

/// A DNG and the raw it was made from, by what their metadata says.
#[derive(Debug)]
struct Found {
    dng: PathBuf,
    raw: PathBuf,
    camera: String,
    iso: u32,
    /// The DNG's `BaselineExposure`.
    tag: f32,
    /// The stops the raw's own dynamic range setting lifts it.
    capture: f32,
}

/// The raw `dng` was made from, among `raws` by their lowercased names.
fn find(dng: &Path, raws: &HashMap<String, Vec<PathBuf>>) -> Result<Found, Refused> {
    let head = decode::dng_start_path(dng);
    if !head.software.starts_with("Adobe ") {
        return Err(Refused::NotAdobes);
    }
    let tag = head.makers_baseline.ok_or("no BaselineExposure")?;
    let name = head.original.ok_or("does not name its raw")?;
    let named = raws.get(&name.to_lowercase()).map_or(&[][..], |v| v);
    if named.is_empty() {
        return Err(format!("its raw, {name}, is not here").into());
    }
    let probe = |p: &Path| {
        decode::probe_pieces_counted(p)
            .map(|(probe, _)| probe)
            .map_err(|e| format!("{}: {e}", p.display()))
    };
    let of = probe(dng)?;
    let mut same = Vec::new();
    for raw in named {
        let p = probe(raw)?;
        if same_shot(&p, &of) {
            same.push((raw, p));
        }
    }
    let (raw, shot) = match same.as_slice() {
        [one] => one,
        [] => {
            return Err(format!("{name} here is another body's, or of another time").into());
        }
        _ => return Err(format!("{} files here are its raw, {name}", same.len()).into()),
    };
    let iso = shot.iso.ok_or("its raw does not say its ISO")?;
    let is_raf = raw
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("raf"));
    let capture = match shot.exposure_lift {
        None if is_raf => return Err("its raw does not say its dynamic range".into()),
        lift => lift.unwrap_or(0.0),
    };
    Ok(Found {
        dng: dng.to_path_buf(),
        raw: raw.to_path_buf(),
        camera: camera_name(&shot.make, &shot.model),
        iso,
        tag,
        capture,
    })
}

/// The zero a DNG and its raw give, both decoded.
fn compare(found: &Found) -> Result<Pair, Refused> {
    let frame = |p: &Path| {
        RawlerDecoder
            .decode_path(p)
            .map_err(|e| format!("{}: {e}", p.display()))
    };
    let zero = zero_of(
        found.tag,
        &frame(&found.dng)?,
        &frame(&found.raw)?,
        found.capture,
    )?;
    let off = zero - for_body(Some(&found.camera));
    if off.abs() > MOST {
        return Err(format!("{off:+.2} stops from the body's own number, which no body is").into());
    }
    Ok(Pair {
        raw: found.raw.clone(),
        camera: found.camera.clone(),
        iso: found.iso,
        zero,
    })
}

/// Whether a raw's probe and a DNG's are of one shot: the body and the
/// capture time, to the second, both said.
fn same_shot(raw: &Probe, dng: &Probe) -> bool {
    let camera = |p: &Probe| key(&camera_name(&p.make, &p.model));
    raw.taken.is_some() && raw.taken == dng.taken && camera(raw) == camera(dng)
}

/// The zero `raw` opens at to be as bright as `dng`, whose tag is `tag`
/// ([`zero`]), once the DNG is shown to hold the raw's own numbers.
fn zero_of(tag: f32, dng: &RawFrame, raw: &RawFrame, capture: f32) -> Result<f32, String> {
    let apart = numbers_apart(dng, raw)?;
    if apart > APART {
        return Err(format!(
            "its samples are not the raw's own ({:.1}% apart): lossy, or rescaled",
            apart * 100.0
        ));
    }
    let levels = |f: &RawFrame| -> Result<(f32, f32), String> {
        Ok((one_level(&f.levels.black)?, one_level(&f.levels.white)?))
    };
    let ((d0, d1), (r0, r1)) = (levels(dng)?, levels(raw)?);
    // Another black under the same numbers moves the dark and not the
    // bright, which no one number of stops says.
    if (d0 - r0).abs() > BLACK_APART * (r1 - r0) {
        return Err(format!("its black is {d0:.0}, its raw's {r0:.0}"));
    }
    zero(tag, d1 - d0, r1 - r0, capture).ok_or("its levels are no range".into())
}

/// A level that is one over the sensor, to a few numbers of the pattern:
/// its mean.
fn one_level(level: &LevelPattern) -> Result<f32, String> {
    let (low, high) = level
        .values
        .iter()
        .fold((f32::MAX, f32::MIN), |(l, h), &v| (l.min(v), h.max(v)));
    let mean = level.values.iter().sum::<f32>() / level.values.len() as f32;
    if high - low > (high * 0.01).max(16.0) {
        return Err("its levels differ from color to color".into());
    }
    Ok(mean)
}

/// How far a DNG's numbers sit from its raw's at the same photosite, as
/// a share of the raw's, at the median of a grid over the picture. The
/// two are laid on each other by their crops, which the converter keeps
/// while it may cut the borders. An error where they cannot be: a DNG
/// already demosaiced, a picture of another size, or another color under
/// the crop's corner.
fn numbers_apart(dng: &RawFrame, raw: &RawFrame) -> Result<f32, String> {
    if matches!(dng.layout, SensorLayout::Linear) || dng.channels != 1 {
        return Err("a linear DNG, already demosaiced".into());
    }
    if raw.channels != 1 {
        return Err("its raw is already demosaiced".into());
    }
    let (Samples::U16(d), Samples::U16(r)) = (&dng.samples, &raw.samples) else {
        return Err("its samples are not whole numbers".into());
    };
    let whole = |f: &RawFrame| {
        f.crop.unwrap_or(Rect {
            x: 0,
            y: 0,
            width: f.width,
            height: f.height,
        })
    };
    let (dc, rc) = (whole(dng), whole(raw));
    if (dc.width, dc.height) != (rc.width, rc.height) {
        return Err("a picture of another size than its raw's".into());
    }
    let color = |f: &RawFrame, c: Rect, x: usize, y: usize| match &f.layout {
        SensorLayout::Cfa(p) => Some(p.color_at(c.y + y, c.x + x)),
        _ => None,
    };
    if (0..6).any(|y| (0..6).any(|x| color(dng, dc, x, y) != color(raw, rc, x, y))) {
        return Err("another color at the same photosite than its raw's".into());
    }
    // About a quarter of a million photosites, a step that is a multiple
    // of neither mosaic's repeat, so every color is read.
    let step = ((dc.width * dc.height / 250_000) as f32).sqrt() as usize;
    let step = (step.max(1)..).find(|s| s % 2 == 1 && s % 3 != 0).unwrap();
    let mut apart = Vec::new();
    for y in (0..dc.height).step_by(step) {
        for x in (0..dc.width).step_by(step) {
            let a = f32::from(d[(dc.y + y) * dng.width + dc.x + x]);
            let b = f32::from(r[(rc.y + y) * raw.width + rc.x + x]);
            apart.push((a - b).abs() / b.max(1.0));
        }
    }
    if apart.is_empty() {
        return Err("no samples".into());
    }
    let mid = apart.len() / 2;
    let (_, median, _) = apart.select_nth_unstable_by(mid, f32::total_cmp);
    Ok(*median)
}

/// What `pairs` teach, body by body and ISO by ISO: the median of their
/// zeros where all agree to the stops nobody sees ([`FILE_LIFT_FLOOR`]),
/// and nothing where they do not.
fn lessons(pairs: &[Pair]) -> Vec<Lesson> {
    let mut by: BTreeMap<(String, u32), Vec<f32>> = BTreeMap::new();
    for p in pairs {
        by.entry((p.camera.clone(), p.iso))
            .or_default()
            .push(p.zero);
    }
    by.into_iter()
        .map(|((camera, iso), mut zeros)| {
            zeros.sort_by(f32::total_cmp);
            let (low, high) = (zeros[0], zeros[zeros.len() - 1]);
            Lesson {
                body: for_body(Some(&camera)),
                camera,
                iso,
                pairs: zeros.len(),
                zero: if high - low > FILE_LIFT_FLOOR {
                    Err((low, high))
                } else {
                    Ok(zeros[zeros.len() / 2])
                },
            }
        })
        .collect()
}

/// Lay `lessons` on `learned`, over what was there for the same body and
/// ISO; how many changed.
pub fn keep(lessons: &[Lesson], learned: &mut Learned) -> usize {
    let mut changed = 0;
    for l in lessons {
        if let Ok(zero) = l.zero {
            let was = learned.set(&l.camera, l.iso, zero);
            changed += usize::from(was != learned.zero_of(&l.camera, l.iso));
        }
    }
    changed
}

#[cfg(test)]
mod tests {
    use super::*;
    use greycard_core::testing::Scratch;
    use greycard_core::testing::converted::File;
    use greycard_core::testing::own_render::{Linear, linear_dng};
    use greycard_edit::baseline::{DEFAULT, NEUTRAL};

    /// What the DNG `dng` of the raw `raw` comes to, side by side in a
    /// folder, and the folder's lessons.
    fn taught(name: &str, raw: &[u8], dng: &[u8]) -> (Result<Pair, Refused>, Vec<Lesson>) {
        let dir = Scratch::new(name);
        std::fs::write(dir.path().join("IMG_0001.nef"), raw).unwrap();
        std::fs::write(dir.path().join("a converted one.dng"), dng).unwrap();
        let mut reads = Vec::new();
        let stop = AtomicBool::new(false);
        let lessons = learn_from(&[dir.path().to_path_buf()], &stop, |step| {
            if let Step::Read(r) = step {
                reads.push(r.clone());
            }
        })
        .unwrap();
        assert_eq!(reads.len(), 1);
        (reads.remove(0).result, lessons)
    }

    const DNG: File = File::dng("IMG_0001.NEF");

    /// A raw and its DNG, found by the name the DNG keeps whatever its
    /// own is, teach the zero that makes the two alike.
    #[test]
    fn a_raw_and_its_dng_teach_their_body_at_their_iso() {
        let (pair, lessons) = taught("learn-pair", &File::RAW.bytes(), &DNG.bytes());
        let want = NEUTRAL + 0.43 - ((16384.0 - 512.0) / (14008.0 - 512.0_f32)).log2();
        let pair = pair.unwrap();
        assert!((pair.zero - want).abs() < 1e-5, "{}", pair.zero);
        assert_eq!((pair.camera.as_str(), pair.iso), ("Synthetic Taught", 100));
        let mut learned = Learned::default();
        assert_eq!(keep(&lessons, &mut learned), 1);
        assert_eq!(keep(&lessons, &mut learned), 0, "nothing new");
        let lift = learned.lift_for("Synthetic", "Taught", Some(100)).unwrap();
        assert!((lift - (want - DEFAULT)).abs() < 0.006, "{lift}");
    }

    /// A DNG that cannot be shown to be the raw's own numbers, or its
    /// raw's at all, teaches nothing and says why.
    #[test]
    fn a_doubtful_pair_is_refused() {
        let refused = |name: &str, raw: File, dng: Vec<u8>, why: &str| {
            let (result, lessons) = taught(&format!("learn-{name}"), &raw.bytes(), &dng);
            let said = result.expect_err(name).to_string();
            assert!(said.contains(why), "{name}: {said}");
            assert!(lessons.is_empty());
        };
        let raw = File::RAW;
        // As a lossy DNG on its own scale: each sample half as much again.
        let scaled = File { scale: 1.5, ..DNG };
        refused("scaled", raw.clone(), scaled.bytes(), "not the raw's");
        let other = File { black: 550, ..DNG };
        refused("black", raw.clone(), other.bytes(), "its black is 550");
        let other = File {
            taken: "2026:09:02 08:00:01",
            ..DNG
        };
        refused("time", raw.clone(), other.bytes(), "another time");
        let other = File {
            body: ("Synthetic", "Other"),
            ..DNG
        };
        refused("body", raw.clone(), other.bytes(), "another body's");
        let other = File::dng("IMG_0002.NEF");
        refused("name", raw.clone(), other.bytes(), "is not here");
        let other = File {
            software: Some("SomeConverter 1.0"),
            ..DNG
        };
        refused("program", raw.clone(), other.bytes(), "Adobe");
        let other = File {
            baseline: None,
            ..DNG
        };
        refused("tag", raw.clone(), other.bytes(), "BaselineExposure");
        let other = File {
            baseline: Some(1.51 + 1.0),
            ..DNG
        };
        refused("far", raw, other.bytes(), "no body is");
    }

    /// A linear DNG has no photosites to compare, and a picture of
    /// another size or color order is not laid on its raw's.
    #[test]
    fn numbers_are_compared_photosite_by_photosite() {
        let decoded = |bytes: Vec<u8>| RawlerDecoder.decode_bytes(&bytes).unwrap();
        let raw = decoded(File::RAW.bytes());
        assert_eq!(numbers_apart(&decoded(DNG.bytes()), &raw), Ok(0.0));
        let linear = decoded(linear_dng(Linear {
            level: 1500,
            gain: None,
            curve: false,
            baseline: Some(0.43),
        }));
        assert!(numbers_apart(&linear, &raw).unwrap_err().contains("linear"));
        // The borders cut, as the converter cuts a Fujifilm's: the crop
        // still lays the two on each other.
        let mut cut = decoded(DNG.bytes());
        let Samples::U16(all) = &raw.samples else {
            panic!("whole numbers")
        };
        let inner = Rect {
            x: 3,
            y: 1,
            width: 18,
            height: 14,
        };
        cut.samples = Samples::U16(
            (0..inner.height)
                .flat_map(|y| (0..inner.width).map(move |x| (x, y)))
                .map(|(x, y)| all[(inner.y + y) * raw.width + inner.x + x])
                .collect(),
        );
        (cut.width, cut.height) = (inner.width, inner.height);
        cut.crop = None;
        let mut framed = raw.clone();
        framed.crop = Some(inner);
        assert!(numbers_apart(&cut, &framed).unwrap_err().contains("color"));
        if let SensorLayout::Cfa(p) = &cut.layout {
            cut.layout = SensorLayout::Cfa(p.shifted(inner.x, inner.y));
        }
        assert_eq!(numbers_apart(&cut, &framed), Ok(0.0));
        assert!(numbers_apart(&cut, &raw).unwrap_err().contains("size"));
    }

    /// Two DNGs of one body at one ISO that agree teach one number; two
    /// that do not teach none, and an ISO beside them is its own.
    #[test]
    fn pairs_that_disagree_teach_nothing() {
        let pair = |iso, zero| Pair {
            raw: "a.nef".into(),
            camera: "Synthetic Taught".into(),
            iso,
            zero,
        };
        let taught = lessons(&[
            pair(100, 0.6),
            pair(100, 0.61),
            pair(200, 0.6),
            pair(200, 0.7),
        ]);
        assert_eq!(taught.len(), 2);
        assert_eq!((taught[0].iso, taught[0].pairs), (100, 2));
        assert_eq!(taught[0].zero, Ok(0.61));
        assert_eq!(taught[1].zero, Err((0.6, 0.7)));
    }

    /// Of a body's many pairs at one ISO a few are compared, over the
    /// whole of them; the pairs of every ISO are; and a run stopped
    /// teaches nothing.
    #[test]
    fn a_few_pairs_of_each_iso_are_compared() {
        assert_eq!(evenly(&[1], 5).copied().collect::<Vec<_>>(), [1]);
        assert_eq!(
            evenly(&[1, 2, 3], 5).copied().collect::<Vec<_>>(),
            [1, 2, 3]
        );
        let many: Vec<usize> = (0..11).collect();
        assert_eq!(
            evenly(&many, 5).copied().collect::<Vec<_>>(),
            [0, 2, 5, 7, 10]
        );
        assert_eq!(evenly::<usize>(&[], 5).count(), 0);
        assert_eq!(
            in_turn(&many),
            [&0, &2, &5, &7, &10, &1, &3, &4, &6, &8, &9]
        );
        assert_eq!(in_turn(&vec![0; 100]).len(), TRIED + SPARE);

        let dir = Scratch::new("learn-many");
        for i in 0..8 {
            let iso = if i == 7 { 200 } else { 100 };
            let raw = File { iso, ..File::RAW };
            let name: &'static str = format!("IMG_{i}.NEF").leak();
            let dng = File {
                iso,
                ..File::dng(name)
            };
            std::fs::write(dir.path().join(name), raw.bytes()).unwrap();
            std::fs::write(dir.path().join(format!("{i}.dng")), dng.bytes()).unwrap();
        }
        let paths = [dir.path().to_path_buf()];
        let stop = AtomicBool::new(false);
        let mut counts = Vec::new();
        let lessons = learn_from(&paths, &stop, |step| match step {
            Step::Finding { done, of } => counts.push(("finding", done, of)),
            Step::Comparing { done, of } => counts.push(("comparing", done, of)),
            Step::Read(r) => assert!(r.result.is_ok(), "{r:?}"),
        })
        .unwrap();
        assert_eq!(counts[7], ("finding", 8, 8));
        assert_eq!(counts.last(), Some(&("comparing", 6, 6)));
        let taught: Vec<_> = lessons.iter().map(|l| (l.iso, l.pairs)).collect();
        assert_eq!(taught, [(100, 5), (200, 1)]);
        let half = learn_from(&paths, &stop, |step| {
            if let Step::Comparing { .. } = step {
                stop.store(true, Ordering::Relaxed);
            }
        });
        assert_eq!(half.unwrap(), []);
    }

    /// A pair refused gives its place to another of its body and ISO, so
    /// the one good DNG among many that are no use still teaches; the
    /// count grows by those, and the bar never goes back.
    #[test]
    fn a_pair_refused_gives_its_place_to_another() {
        let dir = Scratch::new("learn-refused");
        // The last to be tried.
        let good = "IMG_6.NEF";
        for i in 0..8 {
            let name: &'static str = format!("IMG_{i}.NEF").leak();
            std::fs::write(dir.path().join(name), File::RAW.bytes()).unwrap();
            // Its samples at another scale than the raw's, as a lossy
            // one's may be.
            let mut dng = File::dng(name);
            if name != good {
                dng.scale = 1.25;
            }
            std::fs::write(dir.path().join(format!("{i}.dng")), dng.bytes()).unwrap();
        }
        let mut counts = Vec::new();
        let lessons = learn_from(
            &[dir.path().to_path_buf()],
            &AtomicBool::new(false),
            |step| {
                if let Step::Comparing { done, of } = step {
                    counts.push((done, of));
                }
            },
        )
        .unwrap();
        assert_eq!(lessons.len(), 1);
        assert_eq!((lessons[0].iso, lessons[0].pairs), (100, 1));
        assert_eq!(counts.last(), Some(&(8, 8)));
        assert!(
            counts
                .windows(2)
                .all(|w| w[0].0 * w[1].1 <= w[1].0 * w[0].1),
            "{counts:?}"
        );
    }
}
