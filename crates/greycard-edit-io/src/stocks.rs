//! The film stock directory: where stock curves live, what they
//! hold, and the curve a named stock and version resolve to.
//!
//! A stock is one JSON file, in the repo under
//! `assets/negative-stocks/` (shipped with the app, embedded at
//! build time, see `build.rs`) or in the user's configuration
//! directory ([`store_dir`]) for user-made stocks, following the
//! look and profile store pattern. Both hold the same format, the
//! spec's section 7.2: a name, an integer version, a film type, a
//! manufacturer, a `measured_from` naming the reference roll,
//! camera, light panel, and date, per-channel `[input, output]`
//! points in positive linear space 0 to 1, monotone, 5 to 33
//! points, and notes saying what the curve is for and what it is
//! not for. The menu shows repo stocks first, then user stocks,
//! with the version beside the name.
//!
//! No stock is added without reference frames. A stock with no
//! frame does not get a made-up curve: it is listed as unavailable
//! ([`UNAVAILABLE`]), with the reference frame it needs, and it
//! cannot be selected. A stock file that will not parse, or whose
//! curve will not validate, is passed over with a word in the log,
//! and an edit naming it renders neutral: a bad stock file must
//! never fail an open.
//!
//! Resolution is by name and version together, so a later curve
//! version never silently moves an old edit: an old edit keeps its
//! version number and renders with the old curve if it is still
//! present. Where both the repo and the user directory hold the
//! same name and version, the repo's wins: the shipped curve is
//! the truth, and a user file that collides with it is ignored
//! with a word in the log.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use greycard_core::develop::stock::StockCurve;

/// Where the user's stocks live: `$XDG_DATA_HOME/greycard/negative-stocks`
/// when that is set, else `greycard/negative-stocks` under the
/// platform's data directory, the same logic the profile and look
/// directories use.
pub fn store_dir() -> Option<PathBuf> {
    let base = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(dirs::data_dir)?;
    Some(base.join("greycard").join("negative-stocks"))
}

/// A stock's film type, as its file writes it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum StockFilmType {
    /// C-41 or ECN-2 color negative.
    ColorNegative,
    /// A mono negative: its curve is one adjustment, the same on
    /// all three channels, so it cannot tint the picture.
    BlackWhiteNegative,
}

impl StockFilmType {
    /// The type as the file writes it.
    pub fn serialized(self) -> &'static str {
        match self {
            StockFilmType::ColorNegative => "color-negative",
            StockFilmType::BlackWhiteNegative => "black-white-negative",
        }
    }

    /// The panel's word for it, in a sentence.
    pub fn name(self) -> &'static str {
        match self {
            StockFilmType::ColorNegative => "color",
            StockFilmType::BlackWhiteNegative => "black and white",
        }
    }
}

/// One stock file, as written: the spec's section 7.2 fields, in
/// the spec's names.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StockFile {
    /// The stock's name, as the edit stores it: "Portra 400".
    pub name: String,
    /// The curve's version, raised when the curve changes.
    pub version: u32,
    /// What kind of film the stock is.
    pub film_type: StockFilmType,
    /// Who made the film: "Kodak".
    pub manufacturer: String,
    /// The reference roll, camera, light panel, and date, free
    /// text: "Portra 400, 120, A7R V, 2026-11, roll 2026-11-14-A".
    /// "provisional" here means what it says: the curve is a
    /// first fit from the frames on hand, not a ColorChecker
    /// measurement, and the notes say so.
    pub measured_from: String,
    /// The curve, per channel, red, green, blue: `[input, output]`
    /// points in positive linear space, 0 to 1, monotone, 5 to 33
    /// points a channel.
    pub curve: [Vec<[f32; 2]>; 3],
    /// What the curve is for and what it is not for, and the
    /// verification: the per-patch error, and the frames used.
    pub notes: String,
}

impl StockFile {
    /// The curve this file resolves to, or why it does not. A
    /// black and white stock's channels must agree: a mono curve
    /// is one adjustment, and a file whose channels differ is a
    /// file that would tint a mono picture, so it is refused
    /// rather than averaged silently.
    pub fn curve(&self) -> Result<StockCurve, String> {
        if self.name.trim().is_empty() {
            return Err("the name is empty".into());
        }
        if self.version == 0 {
            return Err(format!("{}: the version must be at least 1", self.name));
        }
        let curve =
            StockCurve::from_points(&self.curve).map_err(|e| format!("{}: {e}", self.name))?;
        if self.film_type == StockFilmType::BlackWhiteNegative {
            for (a, b) in [(0, 1), (1, 2)] {
                for i in 0..greycard_core::develop::stock::GRID_POINTS {
                    if (curve.points[a][i] - curve.points[b][i]).abs() > 1e-6 {
                        return Err(format!(
                            "{}: a black and white stock's channels must agree",
                            self.name
                        ));
                    }
                }
            }
        }
        Ok(curve)
    }

    /// The menu's line for this stock: its name and its version.
    pub fn label(&self) -> String {
        format!("{} v{}", self.name, self.version)
    }
}

/// Where a catalog entry came from: the repo's shipped stocks, or
/// the user's own.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StockSource {
    /// Shipped with the app, under `assets/negative-stocks/`.
    Repo,
    /// In the user's configuration directory.
    User,
}

/// One stock in the menu: its file, and where it came from. Repo
/// stocks first, then user stocks.
#[derive(Debug, Clone, PartialEq)]
pub struct CatalogEntry {
    pub file: StockFile,
    pub source: StockSource,
}

/// A stock in scope with no reference frame, so no curve: listed
/// in the menu but unselectable, with the frame it needs. A stock
/// is never given a made-up curve to fill the menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UnavailableStock {
    /// The stock's name, as the menu shows it.
    pub name: &'static str,
    /// What kind of film it is.
    pub film_type: StockFilmType,
    /// The reference frame it needs before a curve can be
    /// measured for it.
    pub needs: &'static str,
}

/// The stocks in scope with no reference frame on hand: no
/// ColorChecker frame for any of them, and no frame at all for
/// Portra 160, Gold 200, or HP5 Plus. Each needs a ColorChecker
/// and a grey card shot on the stock, daylight and tungsten, at
/// box speed, developed normally, camera scanned on the A7R V
/// with the film base border in frame.
pub const UNAVAILABLE: &[UnavailableStock] = &[
    UnavailableStock {
        name: "Portra 400",
        film_type: StockFilmType::ColorNegative,
        needs: "ColorChecker + grey card on Portra 400, daylight and tungsten (frames on hand have no reference)",
    },
    UnavailableStock {
        name: "Ektar 100",
        film_type: StockFilmType::ColorNegative,
        needs: "ColorChecker + grey card on Ektar 100, daylight and tungsten (frames on hand have no reference)",
    },
    UnavailableStock {
        name: "Portra 160",
        film_type: StockFilmType::ColorNegative,
        needs: "ColorChecker + grey card on Portra 160, daylight and tungsten",
    },
    UnavailableStock {
        name: "Gold 200",
        film_type: StockFilmType::ColorNegative,
        needs: "ColorChecker + grey card on Gold 200, daylight and tungsten",
    },
    UnavailableStock {
        name: "HP5 Plus",
        film_type: StockFilmType::BlackWhiteNegative,
        needs: "Grey card on HP5 Plus, daylight and tungsten",
    },
    UnavailableStock {
        name: "Delta 3200",
        film_type: StockFilmType::BlackWhiteNegative,
        needs: "Grey card on Delta 3200, daylight and tungsten",
    },
    UnavailableStock {
        name: "Superia 400",
        film_type: StockFilmType::ColorNegative,
        needs: "ColorChecker + grey card on Superia 400, daylight and tungsten",
    },
    UnavailableStock {
        name: "Cinestill 800T",
        film_type: StockFilmType::ColorNegative,
        needs: "ColorChecker + grey card on Cinestill 800T, tungsten",
    },
];

// The repo's shipped stocks, embedded at build time: the file
// name and its contents. A build from a tree without the assets
// directory ships none.
include!(concat!(env!("OUT_DIR"), "/repo_stocks.rs"));

/// The repo's stocks, parsed: a file that will not parse is
/// passed over with a word in the log, so one bad shipped file
/// does not take the rest with it.
pub fn repo_stocks() -> Vec<StockFile> {
    let mut stocks = Vec::new();
    for (name, contents) in REPO_STOCKS {
        match serde_json::from_str::<StockFile>(contents) {
            Ok(file) => stocks.push(file),
            Err(e) => log::warn!("stock {name}: {e}"),
        }
    }
    stocks
}

/// The stocks in `dir`: every `.json` file, in file-name order, a
/// file that will not parse passed over with a word in the log. No
/// directory, or no files, is an empty list, not an error.
pub fn load_dir(dir: &Path) -> Vec<StockFile> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut paths: Vec<PathBuf> = entries
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|e| e == "json"))
        .collect();
    paths.sort();
    let mut stocks = Vec::new();
    for path in paths {
        match std::fs::read_to_string(&path) {
            Ok(contents) => match serde_json::from_str::<StockFile>(&contents) {
                Ok(file) => stocks.push(file),
                Err(e) => log::warn!("stock {}: {e}", path.display()),
            },
            Err(e) => log::warn!("stock {}: {e}", path.display()),
        }
    }
    stocks
}

/// The menu: the repo's stocks first, then the user's, each with
/// where it came from. A user file naming a stock and version the
/// repo already ships is ignored, with a word in the log: the
/// shipped curve is the truth.
pub fn catalog(user_dir: Option<&Path>) -> Vec<CatalogEntry> {
    catalog_in(&repo_stocks(), user_dir)
}

/// [`catalog`] over the repo stocks given, so a test can name its
/// own.
pub fn catalog_in(repo: &[StockFile], user_dir: Option<&Path>) -> Vec<CatalogEntry> {
    let mut entries: Vec<CatalogEntry> = repo
        .iter()
        .cloned()
        .map(|file| CatalogEntry {
            file,
            source: StockSource::Repo,
        })
        .collect();
    let user = user_dir.map(load_dir).unwrap_or_default();
    for file in user {
        if entries
            .iter()
            .any(|e| e.file.name == file.name && e.file.version == file.version)
        {
            log::warn!(
                "stock {} v{}: the user file is ignored, the repo ships that version",
                file.name,
                file.version
            );
            continue;
        }
        entries.push(CatalogEntry {
            file,
            source: StockSource::User,
        });
    }
    entries
}

/// The curve for the stock `name` at `version`, repo first, then
/// the user's directory. None where no file names it, or where
/// the file that does will not validate: a bad file renders
/// neutral, it does not fail the open.
pub fn resolve(name: &str, version: u32) -> Option<StockCurve> {
    resolve_in(&repo_stocks(), store_dir().as_deref(), name, version)
}

/// [`resolve`] over the repo stocks and user directory given, so
/// a test can name its own. One find, through [`find_in`]: the
/// file, then its curve, so the two paths cannot drift apart.
pub fn resolve_in(
    repo: &[StockFile],
    user_dir: Option<&Path>,
    name: &str,
    version: u32,
) -> Option<StockCurve> {
    let found = find_in(repo, user_dir, name, version)?;
    match found.curve() {
        Ok(curve) => Some(curve),
        Err(e) => {
            log::warn!("stock {} v{version}: {e}", found.name);
            None
        }
    }
}

/// The stock the edit names, as the menu holds it: its file, or
/// None where no file names it.
pub fn find_in(
    repo: &[StockFile],
    user_dir: Option<&Path>,
    name: &str,
    version: u32,
) -> Option<StockFile> {
    repo.iter()
        .find(|f| f.name == name && f.version == version)
        .cloned()
        .or_else(|| {
            user_dir
                .map(load_dir)
                .unwrap_or_default()
                .into_iter()
                .find(|f| f.name == name && f.version == version)
        })
}

/// The message for an edit naming a stock that is not there: the
/// exact sentence the spec's section 7.2 asks for, so the panel
/// and the engine say the same thing. The edit renders neutral
/// with it, and does not fail to open.
pub fn missing_message(name: &str, version: Option<u32>) -> String {
    match version {
        Some(version) => format!("Stock {name} v{version} not found. Using neutral conversion."),
        None => format!("Stock {name} not found. Using neutral conversion."),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use greycard_core::testing::remove_dir_retry;

    /// A stock file's text: the identity curve, the shape a mono
    /// stock ships.
    fn stock_json(name: &str, version: u32, film_type: &str) -> String {
        let points = "[0.0, 0.0], [0.25, 0.25], [0.5, 0.5], [0.75, 0.75], [1.0, 1.0]";
        format!(
            r#"{{
              "name": "{name}", "version": {version}, "film_type": "{film_type}",
              "manufacturer": "Kodak", "measured_from": "test",
              "curve": [[{points}], [{points}], [{points}]],
              "notes": "test"
            }}"#
        )
    }

    fn scratch(what: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("greycard-stock-{what}-{}", std::process::id()));
        remove_dir_retry(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn a_stock_file_parses_and_its_curve_resolves() {
        let file: StockFile =
            serde_json::from_str(&stock_json("Tri-X 400", 1, "black-white-negative"))
                .expect("it parses");
        assert_eq!(file.label(), "Tri-X 400 v1");
        assert!(file.curve().expect("it validates").is_identity());
        // And it round trips through JSON.
        let again: StockFile =
            serde_json::from_str(&serde_json::to_string(&file).unwrap()).unwrap();
        assert_eq!(again, file);
    }

    #[test]
    fn a_mono_stock_whose_channels_differ_is_refused() {
        let mut file: StockFile =
            serde_json::from_str(&stock_json("Tri-X 400", 1, "black-white-negative")).unwrap();
        file.curve[0][1] = [0.25, 0.35];
        let err = file.curve().unwrap_err();
        assert!(err.contains("must agree"), "{err}");
        // The same split on a color stock is fine: its channels
        // are its color.
        let mut file: StockFile =
            serde_json::from_str(&stock_json("Portra 400", 1, "color-negative")).unwrap();
        file.curve[0][1] = [0.25, 0.35];
        assert!(file.curve().is_ok());
    }

    #[test]
    fn a_user_stock_resolves_after_the_repo_and_a_missing_one_is_none() {
        let dir = scratch("resolve");
        std::fs::write(
            dir.join("gold.json"),
            stock_json("Gold 200", 1, "color-negative"),
        )
        .unwrap();
        std::fs::write(dir.join("junk.json"), "not json").unwrap();
        assert!(resolve_in(&[], Some(&dir), "Gold 200", 1).is_some());
        assert!(resolve_in(&[], Some(&dir), "Gold 200", 2).is_none());
        assert!(resolve_in(&[], Some(&dir), "Portra 400", 1).is_none());
        // A user file colliding with a repo version is ignored in
        // the catalog, and the repo's curve is the one that
        // resolves.
        let repo: Vec<StockFile> =
            vec![serde_json::from_str(&stock_json("Gold 200", 1, "color-negative")).unwrap()];
        let entries = catalog_in(&repo, Some(&dir));
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].source, StockSource::Repo);
        remove_dir_retry(&dir);
    }

    #[test]
    fn version_pinning_keeps_an_old_edit_on_its_old_curve() {
        // Two versions of one stock in the user directory: the
        // old edit asks for v1 and gets v1's curve, not v2's.
        let dir = scratch("versions");
        let mut v1 = stock_json("Gold 200", 1, "color-negative");
        let mut v2 = stock_json("Gold 200", 2, "color-negative");
        // v2 lifts the quarter on red; v1 does not.
        v2 = v2.replacen("[0.25, 0.25]", "[0.25, 0.35]", 1);
        let _ = &mut v1;
        std::fs::write(dir.join("gold-v1.json"), &v1).unwrap();
        std::fs::write(dir.join("gold-v2.json"), &v2).unwrap();
        let old = resolve_in(&[], Some(&dir), "Gold 200", 1).expect("v1 resolves");
        let new = resolve_in(&[], Some(&dir), "Gold 200", 2).expect("v2 resolves");
        assert!(old.is_identity());
        assert!(!new.is_identity());
        assert!((new.sample(0, 0.25) - 0.35).abs() < 1e-6);
        assert!((old.sample(0, 0.25) - 0.25).abs() < 1e-6);
        remove_dir_retry(&dir);
    }

    #[test]
    fn the_missing_message_is_the_specs_sentence() {
        assert_eq!(
            missing_message("Portra 400", Some(1)),
            "Stock Portra 400 v1 not found. Using neutral conversion."
        );
        assert_eq!(
            missing_message("Portra 400", None),
            "Stock Portra 400 not found. Using neutral conversion."
        );
    }

    #[test]
    fn the_shipped_tri_x_is_there_and_is_the_identity() {
        let repo = repo_stocks();
        let tri_x = repo
            .iter()
            .find(|f| f.name == "Tri-X 400" && f.version == 1)
            .expect("Tri-X 400 v1 ships");
        assert_eq!(tri_x.film_type, StockFilmType::BlackWhiteNegative);
        assert!(tri_x.curve().expect("it validates").is_identity());
    }

    #[test]
    fn the_unavailable_list_names_what_each_stock_needs() {
        assert!(UNAVAILABLE.iter().any(|s| s.name == "Portra 400"));
        assert!(UNAVAILABLE.iter().any(|s| s.name == "Ektar 100"));
        assert!(UNAVAILABLE.iter().any(|s| s.name == "Gold 200"));
        assert!(UNAVAILABLE.iter().any(|s| s.name == "Portra 160"));
        assert!(UNAVAILABLE.iter().any(|s| s.name == "HP5 Plus"));
        assert!(UNAVAILABLE.iter().all(|s| !s.needs.is_empty()));
    }
}
