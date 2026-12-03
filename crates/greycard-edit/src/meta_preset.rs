//! The metadata presets on disk (§789): each a JSON file of its
//! own, `<slug>.gcm`, in the configuration directory's `metadata
//! presets` folder, beside the develop presets' and apart from them.
//! A file holds the preset's name and the fields it ticks
//! ([`crate::meta::Preset`]).

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::meta::Preset;
use crate::preset::slug;

/// A metadata preset file's extension.
pub const EXTENSION: &str = "gcm";

/// One preset as its file holds it.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Named {
    pub name: String,
    pub fields: Preset,
}

/// The folder the metadata presets are kept in.
#[derive(Debug, Clone)]
pub struct Store {
    dir: PathBuf,
}

impl Store {
    /// `greycard/metadata presets` under `$XDG_CONFIG_HOME` when that is
    /// set, else under the platform's configuration directory, as the
    /// develop presets' [`crate::preset::Store::user`].
    pub fn user() -> Option<Self> {
        let base = std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .or_else(dirs::config_dir)?;
        Some(Self::at(base.join("greycard").join("metadata presets")))
    }

    pub fn at(dir: PathBuf) -> Self {
        Self { dir }
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// Where the preset `name` is kept: the file that holds it, else
    /// `<slug>.gcm`, or `<slug>-2.gcm` and on when another preset's
    /// name has the same slug ("My Copyright", "my-copyright!") and
    /// holds that file.
    pub fn path_for(&self, name: &str) -> PathBuf {
        let name = name.trim();
        let entries = self.entries();
        if let Some((p, _)) = entries.iter().find(|(_, n)| n.name == name) {
            return p.clone();
        }
        let base = slug(name);
        let taken = |p: &Path| entries.iter().any(|(q, _)| q == p) || p.exists();
        let first = self.dir.join(format!("{base}.{EXTENSION}"));
        if !taken(&first) {
            return first;
        }
        (2..)
            .map(|k| self.dir.join(format!("{base}-{k}.{EXTENSION}")))
            .find(|p| !taken(p))
            .expect("a free file name")
    }

    /// Every preset, by name; a file that will not read is passed over
    /// with a word in the log.
    pub fn list(&self) -> Vec<Named> {
        let mut out: Vec<Named> = self.entries().into_iter().map(|(_, n)| n).collect();
        out.sort_by_key(|n| n.name.to_lowercase());
        out
    }

    /// Every preset that reads, with the file it was read from.
    fn entries(&self) -> Vec<(PathBuf, Named)> {
        let Ok(dir) = std::fs::read_dir(&self.dir) else {
            return Vec::new();
        };
        dir.flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|e| e == EXTENSION))
            .filter_map(|p| {
                let read = std::fs::read_to_string(&p)
                    .map_err(|e| e.to_string())
                    .and_then(|t| serde_json::from_str::<Named>(&t).map_err(|e| e.to_string()));
                match read {
                    Ok(mut n) => {
                        if n.name.trim().is_empty() {
                            n.name = p
                                .file_stem()
                                .map(|s| s.to_string_lossy().into_owned())
                                .unwrap_or_default();
                        }
                        n.fields = n.fields.settled();
                        Some((p, n))
                    }
                    Err(e) => {
                        log::warn!("metadata preset {}: {e}", p.display());
                        None
                    }
                }
            })
            .collect()
    }

    /// The preset `name`, if there is one.
    pub fn get(&self, name: &str) -> Option<Named> {
        self.list().into_iter().find(|n| n.name == name)
    }

    /// `preset` kept as `name`, over one of that name; beside, never
    /// over, one of another name whose file name would be the same.
    pub fn save(&self, name: &str, preset: &Preset) -> std::io::Result<PathBuf> {
        std::fs::create_dir_all(&self.dir)?;
        let named = Named {
            name: name.trim().to_string(),
            fields: preset.clone().settled(),
        };
        let path = self.path_for(name);
        let text = serde_json::to_string_pretty(&named).map_err(std::io::Error::other)?;
        let tmp = path.with_extension(format!("{EXTENSION}.tmp"));
        std::fs::write(&tmp, text)?;
        std::fs::rename(&tmp, &path)?;
        Ok(path)
    }

    /// The preset `name` gone: the file that holds it, whatever that
    /// file is called. Not found when no file holds it.
    pub fn remove(&self, name: &str) -> std::io::Result<()> {
        let held = self.entries().into_iter().find(|(_, n)| n.name == name);
        match held {
            Some((p, _)) => std::fs::remove_file(p),
            None => Err(std::io::Error::new(
                std::io::ErrorKind::NotFound,
                format!("no metadata preset called {name}"),
            )),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A preset saved is listed by its name with its fields, saved
    /// again over itself, and removed.
    #[test]
    fn a_preset_is_saved_listed_and_removed() {
        let dir =
            std::env::temp_dir().join(format!("greycard-meta-presets-{}", std::process::id()));
        greycard_core::testing::remove_dir_retry(&dir);
        let store = Store::at(dir.clone());
        assert!(store.list().is_empty());
        let mine = Preset {
            copyright: Some(" © A ".into()),
            ..Preset::default()
        };
        let path = store.save("My Copyright", &mine).unwrap();
        assert_eq!(path.extension().unwrap(), EXTENSION);
        let listed = store.list();
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].name, "My Copyright");
        assert_eq!(listed[0].fields.copyright.as_deref(), Some("© A"));
        let city = Preset {
            city: Some("Lisbon".into()),
            ..Preset::default()
        };
        store.save("My Copyright", &city).unwrap();
        assert_eq!(store.list().len(), 1, "over itself");
        assert_eq!(store.get("My Copyright").unwrap().fields, city);
        store.save("Another", &mine).unwrap();
        let names: Vec<String> = store.list().into_iter().map(|n| n.name).collect();
        assert_eq!(names, ["Another", "My Copyright"]);
        store.remove("Another").unwrap();
        assert_eq!(store.list().len(), 1);
        greycard_core::testing::remove_dir_retry(&dir);
    }

    /// Two names with one slug are two presets in two files, each
    /// saved over itself and removed alone; so are names with no
    /// letter or digit, which all slug to "preset".
    #[test]
    fn names_with_one_slug_are_kept_apart() {
        let dir =
            std::env::temp_dir().join(format!("greycard-meta-presets-slug-{}", std::process::id()));
        greycard_core::testing::remove_dir_retry(&dir);
        let store = Store::at(dir.clone());
        let with = |c: &str| Preset {
            copyright: Some(c.into()),
            ..Preset::default()
        };
        let a = store.save("My Copyright", &with("A")).unwrap();
        let b = store.save("my-copyright!", &with("B")).unwrap();
        assert_ne!(a, b);
        store.save("©", &with("C")).unwrap();
        store.save("***", &with("D")).unwrap();
        assert_eq!(store.list().len(), 4);
        store.save("my-copyright!", &with("B2")).unwrap();
        assert_eq!(store.list().len(), 4, "over itself");
        assert_eq!(store.get("My Copyright").unwrap().fields, with("A"));
        assert_eq!(store.get("my-copyright!").unwrap().fields, with("B2"));
        store.remove("My Copyright").unwrap();
        assert!(store.get("My Copyright").is_none());
        assert!(store.get("my-copyright!").is_some());
        store.remove("***").unwrap();
        assert_eq!(store.get("©").unwrap().fields, with("C"));
        assert!(store.remove("***").is_err());
        greycard_core::testing::remove_dir_retry(&dir);
    }
}
