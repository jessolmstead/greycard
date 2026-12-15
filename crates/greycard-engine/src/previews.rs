//! Local previews: a mid-size picture of each frame under a root, kept
//! in the thumbnail cache under the thumbnails' own key with a long
//! edge of [`SIZE`], so the culling loupe and the compare view can show
//! a frame whose file is out of reach (its root offline) or slow to
//! read (on a network mount) without reading it.
//!
//! A preview is what the thumbnails are made from, larger: the camera's
//! embedded JPEG, or the picture itself for a JPEG, PNG or TIFF, or the
//! raw's quick develop when the file has no preview in it, turned by
//! the camera's orientation tag and nothing of the edit. It is made
//! once a frame and made again only when the file's stamp moves, which
//! is the key's to see; the eviction takes it with the rest.
//!
//! Who makes it: the thumbnails' pool, behind the thumbnails. A
//! thumbnail's lookup already has the file's hash and stamp in hand,
//! and notes here a frame under a root with no preview kept
//! ([`Previews::note`]); the pool then makes it at its lowest priority
//! ([`Previews::make`]), for the frames near the screen, and while
//! culling for those within a long reach of the one shown. A frame
//! the culling loupe decodes from its file meanwhile has its preview
//! made from the picture in hand ([`Previews::make_from`]), with no
//! second read.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use greycard_core::raw::Orientation;
use greycard_library::thumbs::{Tag, Thumb};

use crate::worker::{ThumbCache, earlier_recipe, file_stat, thumb_recipe, thumb_tag, thumbnail};

/// A preview's long edge. Past a 1440p loupe's fitted view and half a
/// 4K one, so a fitted frame is not magnified on a desktop screen; at
/// 1:1 it is a preview and says so. A decision for the user to move:
/// 2560 would fill a 4K loupe at about 1.6 times the bytes.
pub const SIZE: u32 = 2048;

// A thumbnail is never made at a preview's size, so the two can never
// be each other's entry.
const _: () = assert!(SIZE > crate::made::MAX_RENDER);

/// A preview's JPEG quality: a little under the thumbnails' 90, where
/// the bytes of a picture this size start to count (about a third of a
/// megabyte for a 24 MP frame's preview), and still well past where
/// culling for focus and expression can see the difference.
pub const QUALITY: u8 = 88;

/// The share of the previews' own cap (`preview_cache_mb`, apart from
/// the thumbnails') a preview may be made into: past it, none is made,
/// so the previews never evict one another round and round to make room
/// for themselves at every open of the roots' view. At the default 8 GB
/// that is 6 GB of previews, some 13,000 frames at the 472 KB a frame
/// measured on the samples; the rest of a library larger than that
/// culls from its files as before.
pub const ROOM: f64 = 0.75;

/// A preview's bytes to reckon with before the cache holds enough of
/// them to say: the 472 KB a frame measured on the samples (see
/// [`ROOM`]).
pub const TYPICAL_BYTES: u64 = 472 * 1024;

/// How many previews kept make their mean a better reckoning than
/// [`TYPICAL_BYTES`].
const MEAN_FROM: usize = 20;

/// How many previews made from a picture the loupe decoded may be in
/// hand at once on rayon's pool. Each holds the whole camera picture
/// (72 MB at 24 MP, 135 at 45), and a develop begun meanwhile queues its
/// work behind them on the same pool; past this many the loupe skips
/// the preview, leaves it owed, and the thumbnails' pool makes it
/// later from the file.
pub const FROM_PICTURES_AT_ONCE: usize = 2;

/// A preview owed: the key the thumbnail's lookup found, and the
/// file's stat then, which a making checks again so a file changed
/// since is not kept under its old key.
#[derive(Debug, Clone)]
pub struct Owed {
    hash: String,
    tag: Tag,
    stat: (u64, u64),
}

/// A preview made and kept.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Made {
    pub width: u32,
    pub height: u32,
    /// The entry's bytes on disk.
    pub bytes: u64,
    pub seconds: f64,
}

/// The local previews: the cache they are kept in, the roots whose
/// frames get one, and the frames owed one.
pub struct Previews {
    cache: ThumbCache,
    roots: Mutex<Vec<PathBuf>>,
    owed: Mutex<HashMap<PathBuf, Owed>>,
    /// Previews being made from a picture in hand: see
    /// [`FROM_PICTURES_AT_ONCE`].
    from_pictures: AtomicUsize,
    /// A camera's JPEG beside its raw is a frame of its own (the
    /// Settings' Separate frames), not the raw's: a folder asked for
    /// ahead makes it a preview of its own then, and not otherwise.
    jpegs_apart: AtomicBool,
    /// Which frames show their edit, for the loupe, which reads the
    /// previews through this: an edited frame stands in for its develop,
    /// and is compared with its versions, on the picture of its edit
    /// (`edited`); Cull on the camera's JPEG asks for the camera's alone.
    edited: Option<Arc<crate::edited_pictures::Edited>>,
}

/// One preview being made from a picture in hand, counted while it is
/// held.
pub struct InHand(Arc<Previews>);

impl InHand {
    pub fn previews(&self) -> &Previews {
        &self.0
    }
}

impl Drop for InHand {
    fn drop(&mut self) {
        self.0.from_pictures.fetch_sub(1, Ordering::AcqRel);
    }
}

impl Previews {
    pub fn new(cache: ThumbCache) -> Self {
        Self {
            cache,
            roots: Mutex::new(Vec::new()),
            owed: Mutex::new(HashMap::new()),
            from_pictures: AtomicUsize::new(0),
            jpegs_apart: AtomicBool::new(false),
            edited: None,
        }
    }

    /// The same previews, with the frames that show their edit.
    pub fn with_edited(mut self, edited: Arc<crate::edited_pictures::Edited>) -> Self {
        self.edited = Some(edited);
        self
    }

    /// Whether a camera's JPEG beside its raw is a frame of its own, as
    /// the Settings say: see [`Previews::make_folder`].
    pub fn set_jpegs_apart(&self, apart: bool) {
        self.jpegs_apart.store(apart, Ordering::Release);
    }

    /// Which frames show their edit, when the previews were told.
    pub fn edited(&self) -> Option<&crate::edited_pictures::Edited> {
        self.edited.as_deref()
    }

    /// The preview owed `path`, taken to be made from a picture in hand
    /// on another thread, with its place among the
    /// [`FROM_PICTURES_AT_ONCE`]; `None`, and the preview left owed for
    /// the pool, when that many are in hand already.
    pub fn take_for_picture(self: &Arc<Self>, path: &Path) -> Option<(Owed, InHand)> {
        self.from_pictures
            .try_update(Ordering::AcqRel, Ordering::Acquire, |n| {
                (n < FROM_PICTURES_AT_ONCE).then_some(n + 1)
            })
            .ok()?;
        let in_hand = InHand(self.clone());
        let owed = self.take(path)?;
        Some((owed, in_hand))
    }

    /// The roots whose frames get a preview: the ones online when the
    /// list was opened. A frame of a folder under no root gets none;
    /// its file is where the user put it and read from there.
    pub fn set_roots(&self, roots: Vec<PathBuf>) {
        *self.roots.lock().expect("preview roots") = roots;
        // What was owed was the last list's; this list's thumbnails
        // note their own.
        self.owed.lock().expect("previews owed").clear();
    }

    fn under_a_root(&self, path: &Path) -> bool {
        self.roots
            .lock()
            .expect("preview roots")
            .iter()
            .any(|r| path.starts_with(r))
    }

    /// A thumbnail's lookup found `path`'s key: note the frame as owed
    /// a preview when it is under a root and the cache has none for
    /// that key. One stat of the cache's own entry; nothing of the file.
    pub fn note(&self, path: &Path, stat: (u64, u64), hash: &str) {
        if !self.under_a_root(path) {
            return;
        }
        let tag = thumb_tag(path, stat);
        let kept = self
            .cache
            .lock()
            .expect("thumbnail cache")
            .as_ref()
            .is_none_or(|c| c.cap() == 0 || c.preview_cap() == 0 || c.has(hash, SIZE, tag));
        let mut owed = self.owed.lock().expect("previews owed");
        if kept {
            owed.remove(path);
        } else {
            owed.insert(
                path.to_path_buf(),
                Owed {
                    hash: hash.to_string(),
                    tag,
                    stat,
                },
            );
        }
    }

    /// Whether `path` is owed a preview: a question of memory.
    pub fn owes(&self, path: &Path) -> bool {
        self.owed.lock().expect("previews owed").contains_key(path)
    }

    /// The preview owed `path`, taken off the list, when it is still
    /// under a root and the cache is known to have room for it: see
    /// [`ROOM`]. Until the cache's startup count is in, nothing is
    /// made, so no preview's write walks the cache under its lock.
    pub fn take(&self, path: &Path) -> Option<Owed> {
        let owed = self.owed.lock().expect("previews owed").remove(path)?;
        if !self.under_a_root(path) {
            return None;
        }
        if !self.has_room() {
            tracing::debug!(
                "preview {}: the cache has no room for previews",
                path.display()
            );
            return None;
        }
        Some(owed)
    }

    /// Whether the cache is on, counted, and under [`ROOM`] of the
    /// previews' cap.
    fn has_room(&self) -> bool {
        self.cache
            .lock()
            .expect("thumbnail cache")
            .as_ref()
            .is_some_and(|c| {
                c.cap() > 0
                    && c.preview_cap() > 0
                    && c.known_split()
                        .is_some_and(|u| (u.previews.bytes as f64) < c.preview_cap() as f64 * ROOM)
            })
    }

    /// Make `path`'s preview now, owed or not, and the grid's and the
    /// strip's thumbnails beside it: for a folder asked for ahead
    /// ([`Previews::make_folder`]), whose frames no thumbnail has looked
    /// up. Offline the grid reads its thumbnails alone, at the sizes the
    /// pool makes them at ([`crate::made::MADE`]), never the preview, so
    /// a preview with none would cull offline in the loupe and leave the
    /// grid blank. Reads the file's head for its key, and the file only
    /// when no preview is kept under that key; a preview kept with its
    /// thumbnails missing has them made from it. Leaves the owed list
    /// alone, so a list the window sets meanwhile is not crossed.
    pub fn make_now(&self, path: &Path) -> anyhow::Result<Ahead> {
        if !self.under_a_root(path) {
            return Ok(Ahead::NotUnderARoot);
        }
        let stat = file_stat(path).ok_or_else(|| anyhow::anyhow!("no stat"))?;
        let hash = greycard_library::hash_file(path)?;
        let owed = Owed {
            hash,
            tag: thumb_tag(path, stat),
            stat,
        };
        let missing = self.thumbs_missing(&owed);
        if self.kept_already(&owed) {
            if missing.is_empty() {
                return Ok(Ahead::Kept { thumbs: 0 });
            }
            let Some(preview) = self.get_at(&owed.hash, owed.tag.recipe, owed.tag.stamp) else {
                return Ok(Ahead::Kept { thumbs: 0 });
            };
            let thumbs = self.keep_thumbs(path, &owed, &preview, &missing);
            return Ok(Ahead::Kept { thumbs });
        }
        if !self.has_room() {
            return Ok(Ahead::NoRoom);
        }
        self.owed.lock().expect("previews owed").remove(path);
        let started = Instant::now();
        let preview = from_file(path)?;
        let thumbs = self.keep_thumbs(path, &owed, &preview, &missing);
        Ok(match self.keep(path, &owed, preview, started) {
            Some(made) => Ahead::Made { made, thumbs },
            None => Ahead::Changed,
        })
    }

    /// The thumbnail sizes the pool makes ([`crate::made::MADE`]) with
    /// none kept under `owed`'s key; none with the thumbnails' cache
    /// off.
    fn thumbs_missing(&self, owed: &Owed) -> Vec<u32> {
        let cache = self.cache.lock().expect("thumbnail cache");
        let Some(c) = cache.as_ref().filter(|c| c.cap() > 0) else {
            return Vec::new();
        };
        crate::made::MADE
            .iter()
            .copied()
            .filter(|&size| !c.has(&owed.hash, size, owed.tag))
            .collect()
    }

    /// Keep `preview` brought down to each of `sizes` under `owed`'s
    /// key, as the pool would have kept the thumbnails it made from the
    /// camera's picture; nothing when the file changed meanwhile. How
    /// many were kept.
    fn keep_thumbs(&self, path: &Path, owed: &Owed, preview: &Thumb, sizes: &[u32]) -> usize {
        if sizes.is_empty() || file_stat(path) != Some(owed.stat) {
            return 0;
        }
        let Some(picture) =
            image::RgbImage::from_raw(preview.width, preview.height, preview.rgb.clone())
        else {
            return 0;
        };
        let mut kept = 0;
        for &size in sizes {
            let thumb = shrunk(&picture, size);
            let mut cache = self.cache.lock().expect("thumbnail cache");
            let Some(c) = cache.as_mut() else {
                break;
            };
            match c.put(&owed.hash, size, owed.tag, &thumb) {
                Ok(()) => kept += 1,
                Err(e) => tracing::debug!("thumbnail {} at {size}: not kept: {e}", path.display()),
            }
        }
        kept
    }

    /// What [`Previews::make_folder`] would do, without making
    /// anything: the frames in `folder` (and below it when `below`),
    /// how many have their preview kept already, the bytes the rest
    /// would take, and how many of those the previews' room holds. Reads
    /// each frame's head for its key, as a making would, and nothing
    /// more; `stop` is read between files, and `progress` told after
    /// each, so a sheet can count a share as it goes.
    pub fn estimate_folder(
        &self,
        folder: &Path,
        below: bool,
        stop: &AtomicBool,
        mut progress: impl FnMut(&Estimate),
    ) -> Estimate {
        let files = frames_in(folder, below, self.jpegs_apart.load(Ordering::Acquire));
        let (room_left, per_frame) = self.room_and_size();
        let mut est = Estimate {
            frames: files.len(),
            per_frame,
            room_left,
            ..Estimate::default()
        };
        progress(&est);
        for file in &files {
            if stop.load(Ordering::Acquire) {
                est.stopped = true;
                break;
            }
            if !self.under_a_root(file) {
                est.outside += 1;
            } else {
                let key = file_stat(file).and_then(|stat| {
                    let hash = greycard_library::hash_file(file).ok()?;
                    Some(Owed {
                        hash,
                        tag: thumb_tag(file, stat),
                        stat,
                    })
                });
                match key {
                    Some(owed) if self.kept_already(&owed) => {
                        est.kept += 1;
                        if !self.thumbs_missing(&owed).is_empty() {
                            est.thumbs_owed += 1;
                        }
                    }
                    Some(_) => est.to_make += 1,
                    None => est.unread += 1,
                }
            }
            est.counted += 1;
            est.settle();
            progress(&est);
        }
        est.settle();
        est
    }

    /// The bytes the previews may still take before [`ROOM`] (`None`
    /// with the cache off or not counted yet), and a preview's size to
    /// reckon with: the mean of those kept, once there are enough of
    /// them to say, else [`TYPICAL_BYTES`].
    fn room_and_size(&self) -> (Option<u64>, u64) {
        let cache = self.cache.lock().expect("thumbnail cache");
        let Some(c) = cache.as_ref() else {
            return (None, TYPICAL_BYTES);
        };
        let Some(split) = c.known_split() else {
            return (None, TYPICAL_BYTES);
        };
        let per_frame = if split.previews.entries >= MEAN_FROM {
            (split.previews.bytes / split.previews.entries as u64).max(1)
        } else {
            TYPICAL_BYTES
        };
        if c.cap() == 0 || c.preview_cap() == 0 {
            return (Some(0), per_frame);
        }
        let room = (c.preview_cap() as f64 * ROOM) as u64;
        (Some(room.saturating_sub(split.previews.bytes)), per_frame)
    }

    /// Make the previews of every frame in `folder`, and in its
    /// folders below when `below`, ahead of any look at them: a shoot
    /// on a NAS made ready to cull before the drive is away or the
    /// link is slow. One file at a time, so the share is read as a
    /// copy would read it; `stop` is read between files, and the run
    /// ends early when the cache has no more room. `progress` is told
    /// after each file.
    pub fn make_folder(
        &self,
        folder: &Path,
        below: bool,
        stop: &AtomicBool,
        mut progress: impl FnMut(&AheadCount),
    ) -> AheadCount {
        let files = frames_in(folder, below, self.jpegs_apart.load(Ordering::Acquire));
        let mut count = AheadCount {
            total: files.len(),
            ..AheadCount::default()
        };
        progress(&count);
        for file in &files {
            if stop.load(Ordering::Acquire) {
                count.stopped = true;
                break;
            }
            match self.make_now(file) {
                Ok(Ahead::Made { made, thumbs }) => {
                    count.made += 1;
                    count.bytes += made.bytes;
                    count.thumbs += thumbs;
                }
                Ok(Ahead::Kept { thumbs }) => {
                    count.kept += 1;
                    count.thumbs += thumbs;
                }
                Ok(Ahead::NoRoom) => {
                    count.full = true;
                    break;
                }
                Ok(Ahead::NotUnderARoot) | Ok(Ahead::Changed) => count.skipped += 1,
                Err(e) => {
                    tracing::debug!("preview {}: not made: {e:#}", file.display());
                    count.failed += 1;
                }
            }
            count.done += 1;
            progress(&count);
        }
        tracing::info!(
            "previews of {}: {} made ({} KB), {} kept already, {} skipped, {} failed of {}{}{}",
            folder.display(),
            count.made,
            count.bytes / 1024,
            count.kept,
            count.skipped,
            count.failed,
            count.total,
            if count.stopped { ", stopped" } else { "" },
            if count.full {
                ", the cache is full"
            } else {
                ""
            },
        );
        count
    }

    /// Make `path`'s preview from its file, if it is owed one: the
    /// pool's work, behind the thumbnails. `None` when none was owed,
    /// the cache had no room, one was kept meanwhile, or the file
    /// changed under it.
    pub fn make(&self, path: &Path) -> anyhow::Result<Option<Made>> {
        let Some(owed) = self.take(path) else {
            return Ok(None);
        };
        if self.kept_already(&owed) || file_stat(path) != Some(owed.stat) {
            return Ok(None);
        }
        let started = Instant::now();
        let thumb = from_file(path)?;
        Ok(self.keep(path, &owed, thumb, started))
    }

    /// Make `path`'s preview from the camera's picture decoded for
    /// something else (the culling loupe), if it is owed one: no read
    /// of the file beyond a stat to see it has not changed.
    #[cfg(any(test, feature = "testing"))]
    pub fn make_from(
        &self,
        path: &Path,
        picture: &image::RgbImage,
        orientation: Orientation,
    ) -> Option<Made> {
        let owed = self.take(path)?;
        self.make_taken(path, &owed, picture, orientation)
    }

    /// Make a preview [`take`](Self::take)n off the list from a picture
    /// in hand: the cull threads take it, which is a question of
    /// memory, and hand this to another thread, so the next decode is
    /// not held up by the resize and the encode.
    pub fn make_taken(
        &self,
        path: &Path,
        owed: &Owed,
        picture: &image::RgbImage,
        orientation: Orientation,
    ) -> Option<Made> {
        if self.kept_already(owed) || file_stat(path) != Some(owed.stat) {
            return None;
        }
        let started = Instant::now();
        self.keep(path, owed, sized(picture, orientation), started)
    }

    fn kept_already(&self, owed: &Owed) -> bool {
        self.cache
            .lock()
            .expect("thumbnail cache")
            .as_ref()
            .is_some_and(|c| c.has(&owed.hash, SIZE, owed.tag))
    }

    /// Put a preview made under `owed`'s key, unless the file changed
    /// while it was made. The JPEG is encoded outside the cache's lock,
    /// which every thumbnail lookup and the window's delete take; only
    /// the write, the rename and the count are under it.
    fn keep(&self, path: &Path, owed: &Owed, thumb: Thumb, started: Instant) -> Option<Made> {
        if file_stat(path) != Some(owed.stat) {
            tracing::debug!(
                "preview {}: the file changed while it was made; not kept",
                path.display()
            );
            return None;
        }
        let entry = match greycard_library::thumbs::encode(&thumb, owed.tag, QUALITY) {
            Ok(entry) => entry,
            Err(e) => {
                tracing::debug!("preview {}: not encoded: {e}", path.display());
                return None;
            }
        };
        let mut cache = self.cache.lock().expect("thumbnail cache");
        let cache = cache.as_mut()?;
        if let Err(e) = cache.put_bytes(&owed.hash, SIZE, owed.tag, &entry) {
            tracing::debug!("preview {}: not kept: {e}", path.display());
            return None;
        }
        let bytes = entry.len() as u64;
        let made = Made {
            width: thumb.width,
            height: thumb.height,
            bytes,
            seconds: started.elapsed().as_secs_f64(),
        };
        tracing::debug!(
            "preview {}: {}x{}, {} KB in {:.0} ms",
            path.display(),
            made.width,
            made.height,
            made.bytes / 1024,
            made.seconds * 1e3
        );
        Some(made)
    }

    /// The preview kept under the hash and stamp of the file at `path`,
    /// under its recipe ([`thumb_recipe`]), or, the file out of reach,
    /// under the one it had before ([`earlier_recipe`]): from the cache
    /// alone, nothing of the file read but a stat after a miss. The
    /// entry is read under the cache's lock and decoded outside it.
    pub fn get(&self, path: &Path, hash: &str, stamp: u64) -> Option<Thumb> {
        self.get_at(hash, thumb_recipe(path), stamp).or_else(|| {
            let earlier = earlier_recipe(path)?;
            self.get_at(hash, earlier, stamp)
        })
    }

    fn get_at(&self, hash: &str, recipe: u16, stamp: u64) -> Option<Thumb> {
        let tag = Tag { recipe, stamp };
        let bytes = self
            .cache
            .lock()
            .expect("thumbnail cache")
            .as_ref()?
            .read(hash, SIZE, tag)?;
        let thumb = greycard_library::thumbs::decode(&bytes, tag);
        if let Some(cache) = self.cache.lock().expect("thumbnail cache").as_mut() {
            cache.settle(hash, SIZE, tag, thumb.is_some(), bytes.len() as u64);
        }
        thumb
    }

    /// The hash and stamp a file's preview is kept under: a stat and a
    /// read of its first 64 KB, for a frame with no row to say them.
    #[cfg(any(test, feature = "testing"))]
    pub fn key_of(path: &Path) -> Option<(String, u64)> {
        crate::worker::thumb_key(path)
    }
}

/// What [`Previews::make_now`] did with one file.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Ahead {
    /// The preview made, and how many thumbnails beside it.
    Made { made: Made, thumbs: usize },
    /// A preview was kept under the file's key already; the thumbnails
    /// it lacked made from it.
    Kept { thumbs: usize },
    /// The cache is off, not counted yet, or past [`ROOM`].
    NoRoom,
    /// The file is under no root: it gets no preview.
    NotUnderARoot,
    /// The file changed while it was made; nothing kept.
    Changed,
}

/// Where a [`Previews::make_folder`] has got.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct AheadCount {
    /// The frames found in the folder.
    pub total: usize,
    /// The frames looked at so far.
    pub done: usize,
    pub made: usize,
    /// Bytes the previews made take in the cache.
    pub bytes: u64,
    pub kept: usize,
    /// Thumbnails made beside the previews, at the grid's and the
    /// strip's sizes.
    pub thumbs: usize,
    pub skipped: usize,
    pub failed: usize,
    /// Ended by `stop`.
    pub stopped: bool,
    /// Ended because the cache has no more room.
    pub full: bool,
}

/// A preview read from `path`: the camera's picture, or the picture
/// file itself; a raw with neither goes the thumbnail's way, through a
/// quick develop.
fn from_file(path: &Path) -> anyhow::Result<Thumb> {
    match crate::camera::camera_picture_at_least(path, SIZE) {
        Ok((picture, orientation)) => Ok(sized(&picture, orientation)),
        // A picture's thumbnail is the same decode of the same file,
        // so what refused it here would refuse it again.
        Err(e) if greycard_core::picture::is_picture_path(path) => Err(e),
        Err(_) => {
            let (width, height, rgb) = thumbnail(path, SIZE)?;
            Ok(Thumb { width, height, rgb })
        }
    }
}

/// What [`Previews::estimate_folder`] found.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Estimate {
    /// The frames found in the folder.
    pub frames: usize,
    /// The frames looked at so far.
    pub counted: usize,
    /// With a preview kept under their key already.
    pub kept: usize,
    /// Owed a preview.
    pub to_make: usize,
    /// Of those `kept`, the ones owed a thumbnail all the same, made
    /// from the preview kept: a preview made ahead by an earlier build
    /// that made it alone.
    pub thumbs_owed: usize,
    /// Under no root: they get no preview.
    pub outside: usize,
    /// Their head could not be read.
    pub unread: usize,
    /// The bytes a preview is reckoned at.
    pub per_frame: u64,
    /// `to_make` previews at `per_frame`.
    pub bytes: u64,
    /// The bytes the previews may still take before [`ROOM`]; `None`
    /// with the cache off or not counted yet.
    pub room_left: Option<u64>,
    /// How many of `to_make` the room holds.
    pub fits: usize,
    /// Ended by `stop`: the counts are of the files looked at.
    pub stopped: bool,
}

impl Estimate {
    fn settle(&mut self) {
        self.bytes = self.to_make as u64 * self.per_frame;
        self.fits = match self.room_left {
            Some(room) => self.to_make.min(
                (room / self.per_frame.max(1))
                    .try_into()
                    .unwrap_or(usize::MAX),
            ),
            None => 0,
        };
    }
}

/// The frames in `folder`, and below it when `below`, in name order:
/// raws and pictures, no hidden files or folders (a Mac's `._` files
/// on a share among them). A picture beside a raw of its stem is the
/// raw's, and left out, unless `jpegs_apart` (the Settings' Separate
/// frames) makes it a frame of its own.
fn frames_in(folder: &Path, below: bool, jpegs_apart: bool) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut folders = vec![folder.to_path_buf()];
    while let Some(dir) = folders.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        let mut here = Vec::new();
        for entry in entries.flatten() {
            let path = entry.path();
            if path
                .file_name()
                .and_then(|n| n.to_str())
                .is_none_or(|n| n.starts_with('.'))
            {
                continue;
            }
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            if kind.is_dir() {
                if below {
                    folders.push(path);
                }
            } else if greycard_core::decode::is_frame_path(&path) {
                here.push(path);
            }
        }
        let stem = |p: &Path| p.file_stem().map(|s| s.to_string_lossy().to_lowercase());
        let raws: std::collections::HashSet<String> = here
            .iter()
            .filter(|p| greycard_core::decode::is_raw_path(p))
            .filter_map(|p| stem(p))
            .collect();
        out.extend(here.into_iter().filter(|p| {
            jpegs_apart
                || greycard_core::decode::is_raw_path(p)
                || stem(p).is_none_or(|s| !raws.contains(&s))
        }));
    }
    out.sort();
    out
}

/// `picture` brought down to `size` on its long edge, area-averaged,
/// or left as it is when no larger.
fn shrunk(picture: &image::RgbImage, size: u32) -> Thumb {
    let (w, h) = picture.dimensions();
    let long = w.max(h);
    if long <= size {
        return Thumb {
            width: w,
            height: h,
            rgb: picture.as_raw().clone(),
        };
    }
    let scale = size as f64 / long as f64;
    let (sw, sh) = (
        ((w as f64 * scale).round() as u32).clamp(1, size),
        ((h as f64 * scale).round() as u32).clamp(1, size),
    );
    let small = image::imageops::thumbnail(picture, sw, sh);
    Thumb {
        width: sw,
        height: sh,
        rgb: small.into_raw(),
    }
}

/// A picture brought to [`SIZE`] on its long edge (area-averaged, so
/// the long edge is the size and not the nearest whole factor under
/// it: a 24 MP frame's 6000 would be 1500 by a whole factor), left as
/// it is when smaller, and turned as the camera says.
fn sized(picture: &image::RgbImage, orientation: Orientation) -> Thumb {
    let (w, h) = (picture.width(), picture.height());
    let long = w.max(h);
    let small;
    let picture = if long > SIZE {
        let scale = SIZE as f64 / long as f64;
        let (sw, sh) = (
            ((w as f64 * scale).round() as u32).clamp(1, SIZE),
            ((h as f64 * scale).round() as u32).clamp(1, SIZE),
        );
        small = image::imageops::thumbnail(picture, sw, sh);
        &small
    } else {
        picture
    };
    let (width, height, rgb) = crate::camera::turn_rgb8(
        picture.width(),
        picture.height(),
        picture.as_raw(),
        orientation,
    );
    Thumb { width, height, rgb }
}

#[cfg(test)]
mod tests {
    use super::*;
    use greycard_library::thumbs::Thumbs;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "greycard-previews-{name}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// A PNG of `w` by `h`, a smooth ramp: a picture file the
    /// thumbnail's maker reads whole, as it reads a camera's preview.
    fn png(path: &Path, w: u32, h: u32) {
        let img = image::RgbImage::from_fn(w, h, |x, y| {
            image::Rgb([(x * 255 / w) as u8, (y * 255 / h) as u8, 90])
        });
        img.save(path).unwrap();
    }

    /// Previews over a cache of the test's own, its count seeded as the
    /// editor's startup seeds it.
    fn previews_at(dir: &Path, cap: u64) -> Previews {
        let mut thumbs = Thumbs::at(dir.join("thumbs"), cap).with_previews(SIZE, cap);
        thumbs.seed_split(greycard_library::thumbs::split_at(thumbs.root(), SIZE));
        let cache: ThumbCache = Arc::new(Mutex::new(Some(thumbs)));
        Previews::new(cache)
    }

    /// The key is the thumbnails' own with a long edge of `SIZE`: the
    /// file's content hash, the recipe and the file's mtime stamp.
    #[test]
    fn a_preview_is_kept_under_the_thumbnails_key_at_its_own_size() {
        let dir = scratch("key");
        let root = dir.join("root");
        std::fs::create_dir_all(&root).unwrap();
        let file = root.join("a.png");
        png(&file, 4000, 3000);
        let previews = previews_at(&dir, greycard_library::thumbs::DEFAULT_CAP);
        previews.set_roots(vec![root.clone()]);
        let (hash, stamp) = Previews::key_of(&file).unwrap();
        previews.note(&file, file_stat(&file).unwrap(), &hash);
        assert!(previews.owes(&file));
        let made = previews.make(&file).unwrap().expect("made");
        assert_eq!(
            (made.width, made.height),
            (2048, 1536),
            "to the size, not a whole factor"
        );
        assert!(made.bytes > 0);
        let cache = previews.cache.lock().unwrap();
        let entry = cache
            .as_ref()
            .unwrap()
            .entry_path(&hash, SIZE, thumb_tag(&file, (0, stamp)));
        assert!(
            entry.ends_with(format!(
                "{hash}-2048-r{}-{stamp}.thumb",
                thumb_recipe(&file)
            )),
            "{}",
            entry.display()
        );
        assert_eq!(std::fs::metadata(&entry).unwrap().len(), made.bytes);
        drop(cache);
        assert!(!previews.owes(&file), "made once");
        crate::testing::remove_dir_retry(&dir);
    }

    /// Made, then read back from the cache alone with the file gone:
    /// the round trip the offline loupe rests on. Noted again, a frame
    /// with its preview kept is owed nothing; and a file changed since
    /// its note is not kept under the old key.
    #[test]
    fn a_preview_made_is_read_back_with_the_file_gone() {
        let dir = scratch("round");
        let root = dir.join("root");
        std::fs::create_dir_all(&root).unwrap();
        let file = root.join("b.png");
        png(&file, 3000, 2000);
        let previews = previews_at(&dir, greycard_library::thumbs::DEFAULT_CAP);
        previews.set_roots(vec![root.clone()]);
        let stat = file_stat(&file).unwrap();
        let (hash, stamp) = Previews::key_of(&file).unwrap();
        previews.note(&file, stat, &hash);
        previews.make(&file).unwrap().expect("made");
        previews.note(&file, stat, &hash);
        assert!(!previews.owes(&file), "kept already");
        std::fs::remove_file(&file).unwrap();
        let got = previews
            .get(&file, &hash, stamp)
            .expect("read from the cache");
        assert_eq!((got.width, got.height), (2048, 1365));
        assert!(
            previews.get(&file, &hash, stamp + 1).is_none(),
            "another stamp"
        );

        // A second file, changed after its note: not kept.
        let other = root.join("c.png");
        png(&other, 1000, 800);
        let (hash, _) = Previews::key_of(&other).unwrap();
        previews.note(&other, (1, 1), &hash);
        assert_eq!(previews.make(&other).unwrap(), None);
        crate::testing::remove_dir_retry(&dir);
    }

    /// A picture's preview kept before its profile was read, under the
    /// raws' recipe: read for a file out of reach, which cannot be made
    /// again until it is back; never for one in reach, which is made
    /// again the new way.
    #[test]
    fn a_pictures_preview_kept_before_profiles_stands_in_offline_only() {
        let dir = scratch("earlier");
        let file = dir.join("exported.png");
        png(&file, 300, 200);
        let previews = previews_at(&dir, greycard_library::thumbs::DEFAULT_CAP);
        let (hash, stamp) = Previews::key_of(&file).unwrap();
        let kept = Thumb {
            width: 3,
            height: 2,
            rgb: vec![60; 18],
        };
        let before = Tag {
            recipe: crate::worker::THUMB_RECIPE,
            stamp,
        };
        previews
            .cache
            .lock()
            .unwrap()
            .as_mut()
            .unwrap()
            .put_at(&hash, SIZE, before, &kept, QUALITY)
            .unwrap();
        assert!(earlier_recipe(&file).is_none());
        assert!(previews.get(&file, &hash, stamp).is_none(), "in reach");
        std::fs::remove_file(&file).unwrap();
        assert_eq!(earlier_recipe(&file), Some(crate::worker::THUMB_RECIPE));
        let got = previews.get(&file, &hash, stamp).expect("out of reach");
        assert_eq!((got.width, got.height), (3, 2));
        // A raw has no earlier recipe: its own is the same.
        assert!(earlier_recipe(&dir.join("gone.CR3")).is_none());
        crate::testing::remove_dir_retry(&dir);
    }

    /// The cost of a preview on the frames of `GREYCARD_SAMPLES`: made
    /// from each file as the pool makes it, into a cache of the test's
    /// own, the bytes and the time of each and the whole folder's.
    /// Nothing is written beside the samples. Run with `--release
    /// --ignored --nocapture`.
    #[test]
    #[ignore = "reads the folder named by GREYCARD_SAMPLES"]
    fn the_samples_previews() {
        let Some(samples) = std::env::var_os("GREYCARD_SAMPLES").map(PathBuf::from) else {
            eprintln!("set GREYCARD_SAMPLES to a folder of raws");
            return;
        };
        let dir = scratch("samples");
        let previews = previews_at(&dir, greycard_library::thumbs::DEFAULT_CAP);
        previews.set_roots(vec![samples.clone()]);
        let mut files: Vec<PathBuf> = std::fs::read_dir(&samples)
            .unwrap()
            .flatten()
            .map(|e| e.path())
            .filter(|p| {
                p.is_file()
                    && (greycard_core::picture::is_picture_path(p)
                        || p.extension().and_then(|e| e.to_str()).is_some_and(|e| {
                            greycard_core::decode::RAW_EXTENSIONS
                                .iter()
                                .any(|r| r.eq_ignore_ascii_case(e))
                        }))
            })
            .collect();
        files.sort();
        let (mut bytes, mut seconds, mut made, mut read) = (0u64, 0.0f64, 0usize, 0.0f64);
        for f in &files {
            let (hash, stamp) = Previews::key_of(f).unwrap();
            previews.note(f, file_stat(f).unwrap(), &hash);
            match previews.make(f) {
                Ok(Some(m)) => {
                    // Read back as the offline loupe reads it.
                    let started = Instant::now();
                    previews.get(f, &hash, stamp).expect("kept");
                    let back = started.elapsed().as_secs_f64();
                    println!(
                        "{}: {}x{}, {} KB, made in {:.0} ms, read in {:.1} ms",
                        f.file_name().unwrap().to_string_lossy(),
                        m.width,
                        m.height,
                        m.bytes / 1024,
                        m.seconds * 1e3,
                        back * 1e3
                    );
                    bytes += m.bytes;
                    seconds += m.seconds;
                    read += back;
                    made += 1;
                }
                other => println!("{}: {other:?}", f.display()),
            }
        }
        let n = made.max(1) as f64;
        println!(
            "{made} of {} made: {:.1} MB, {:.0} KB, {:.0} ms to make and {:.1} ms to read a frame, \
             {:.2} s in all",
            files.len(),
            bytes as f64 / 1e6,
            bytes as f64 / n / 1024.0,
            seconds * 1e3 / n,
            read * 1e3 / n,
            seconds
        );
        crate::testing::remove_dir_retry(&dir);
    }

    /// Only frames under a root are owed one; none is made with the
    /// cache off or past its share of the cap; one made from a picture
    /// in hand reads nothing of the file but its stat.
    #[test]
    fn previews_are_owed_under_a_root_and_made_only_with_room() {
        let dir = scratch("room");
        let root = dir.join("root");
        std::fs::create_dir_all(&root).unwrap();
        let (inside, outside) = (root.join("in.png"), dir.join("out.png"));
        png(&inside, 600, 400);
        png(&outside, 600, 400);
        let previews = previews_at(&dir, greycard_library::thumbs::DEFAULT_CAP);
        previews.set_roots(vec![root.clone()]);
        for f in [&inside, &outside] {
            let (hash, _) = Previews::key_of(f).unwrap();
            previews.note(f, file_stat(f).unwrap(), &hash);
        }
        assert!(previews.owes(&inside));
        assert!(!previews.owes(&outside), "under no root");

        // From a picture in hand: nothing of the file read for it.
        let picture = image::RgbImage::from_pixel(600, 400, image::Rgb([10, 20, 30]));
        let made = previews
            .make_from(&inside, &picture, Orientation::Rotate90)
            .expect("made from the picture in hand");
        assert_eq!((made.width, made.height), (400, 600), "turned");
        assert!(
            !crate::camera::FILE_READS
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .contains(&inside),
            "the file's picture is not read"
        );

        // The cache off: owed nothing.
        let off = previews_at(&dir.join("off"), 0);
        off.set_roots(vec![root.clone()]);
        let (hash, _) = Previews::key_of(&outside).unwrap();
        off.note(&inside, file_stat(&inside).unwrap(), &hash);
        assert!(!off.owes(&inside));

        // A cache whose count is not in yet: owed, and not made, so no
        // write walks the cache under its lock; and one past its share
        // of the cap: owed, and not made.
        let unknown = |cap: u64| {
            let cache: ThumbCache = Arc::new(Mutex::new(Some(
                Thumbs::at(dir.join(format!("fresh-{cap}")), cap).with_previews(SIZE, cap),
            )));
            let previews = Previews::new(cache);
            previews.set_roots(vec![root.clone()]);
            previews
        };
        let (hash, _) = Previews::key_of(&inside).unwrap();
        let uncounted = unknown(greycard_library::thumbs::DEFAULT_CAP);
        uncounted.note(&inside, file_stat(&inside).unwrap(), &hash);
        assert!(uncounted.owes(&inside));
        assert_eq!(uncounted.make(&inside).unwrap(), None, "not counted yet");
        let tiny = unknown(4);
        tiny.cache
            .lock()
            .unwrap()
            .as_mut()
            .unwrap()
            .seed_split(greycard_library::thumbs::Split {
                previews: greycard_library::thumbs::Usage {
                    bytes: 3,
                    entries: 1,
                },
                ..Default::default()
            });
        tiny.note(&inside, file_stat(&inside).unwrap(), &hash);
        assert!(tiny.owes(&inside));
        assert_eq!(tiny.make(&inside).unwrap(), None, "no room");
        // The previews' room is their own cap's: thumbnails filling the
        // thumbnails' cap leave it, and previews filling theirs take it,
        // whatever the thumbnails hold.
        let own = |thumbs_mb: u64, previews_mb: u64, thumbs_held: u64, previews_held: u64| {
            let mb = 1024 * 1024;
            let mut cache = Thumbs::at(
                dir.join(format!("own-{thumbs_mb}-{previews_mb}")),
                thumbs_mb * mb,
            )
            .with_previews(SIZE, previews_mb * mb);
            cache.seed_split(greycard_library::thumbs::Split {
                thumbs: greycard_library::thumbs::Usage {
                    bytes: thumbs_held * mb,
                    entries: 1,
                },
                previews: greycard_library::thumbs::Usage {
                    bytes: previews_held * mb,
                    entries: 1,
                },
            });
            let previews = Previews::new(Arc::new(Mutex::new(Some(cache))));
            previews.set_roots(vec![root.clone()]);
            previews.note(&inside, file_stat(&inside).unwrap(), &hash);
            previews.take(&inside).is_some()
        };
        assert!(
            own(300, 8192, 299, 0),
            "a full thumbnail cap leaves the previews room"
        );
        assert!(own(300, 8192, 0, 6000), "under three quarters of their own");
        assert!(!own(300, 8192, 0, 6200), "past three quarters of their own");
        assert!(!own(300, 0, 0, 0), "a previews' cap of nothing keeps none");
        crate::testing::remove_dir_retry(&dir);
    }

    /// Past `FROM_PICTURES_AT_ONCE` previews in hand from pictures, the
    /// next is skipped and left owed for the pool; one let go makes room.
    #[test]
    fn previews_from_pictures_past_the_limit_are_left_for_the_pool() {
        let dir = scratch("at-once");
        let root = dir.join("root");
        std::fs::create_dir_all(&root).unwrap();
        let previews = Arc::new(previews_at(&dir, greycard_library::thumbs::DEFAULT_CAP));
        previews.set_roots(vec![root.clone()]);
        let files: Vec<PathBuf> = (0..3).map(|i| root.join(format!("{i}.png"))).collect();
        for f in &files {
            png(f, 64, 48);
            let (hash, _) = Previews::key_of(f).unwrap();
            previews.note(f, file_stat(f).unwrap(), &hash);
        }
        let first = previews.take_for_picture(&files[0]).expect("room");
        let second = previews.take_for_picture(&files[1]).expect("room");
        assert_eq!(FROM_PICTURES_AT_ONCE, 2);
        assert!(previews.take_for_picture(&files[2]).is_none(), "skipped");
        assert!(previews.owes(&files[2]), "left owed for the pool");
        drop(first);
        assert!(previews.take_for_picture(&files[2]).is_some(), "room again");
        drop(second);
        crate::testing::remove_dir_retry(&dir);
    }

    /// What was owed is the last list's: new roots clear it, and a
    /// frame whose root is no longer one is not made, whoever takes it.
    #[test]
    fn a_preview_owed_under_a_root_gone_is_not_made() {
        let dir = scratch("stale");
        let root = dir.join("root");
        std::fs::create_dir_all(&root).unwrap();
        let file = root.join("s.png");
        png(&file, 500, 300);
        let previews = previews_at(&dir, greycard_library::thumbs::DEFAULT_CAP);
        previews.set_roots(vec![root.clone()]);
        let (hash, _) = Previews::key_of(&file).unwrap();
        previews.note(&file, file_stat(&file).unwrap(), &hash);
        assert!(previews.owes(&file));
        previews.set_roots(vec![dir.join("elsewhere")]);
        assert!(!previews.owes(&file), "cleared with the roots");
        // Noted under the old roots and taken under the new.
        previews.set_roots(vec![root.clone()]);
        previews.note(&file, file_stat(&file).unwrap(), &hash);
        *previews.roots.lock().unwrap() = Vec::new();
        assert!(previews.take(&file).is_none());
        crate::testing::remove_dir_retry(&dir);
    }

    /// A folder asked for ahead: every frame in it and below it made
    /// with no thumbnail looked up, a hidden file and a file under no
    /// root left alone, and a second run finds them all kept.
    #[test]
    fn a_folder_asked_for_ahead_has_every_preview_made() {
        let dir = scratch("folder");
        let root = dir.join("root");
        let shoot = root.join("2026").join("Skye");
        std::fs::create_dir_all(shoot.join("day2")).unwrap();
        png(&shoot.join("a.png"), 3000, 2000);
        png(&shoot.join("b.png"), 2000, 3000);
        png(&shoot.join("day2").join("c.png"), 1200, 800);
        png(&shoot.join("._a.png"), 10, 10);
        std::fs::write(shoot.join("notes.txt"), "not a frame").unwrap();
        let previews = previews_at(&dir, greycard_library::thumbs::DEFAULT_CAP);
        previews.set_roots(vec![root.clone()]);
        let stop = AtomicBool::new(false);

        let mut told = Vec::new();
        let flat = previews.make_folder(&shoot, false, &stop, |c| told.push(c.done));
        assert_eq!((flat.total, flat.made, flat.failed), (2, 2, 0));
        assert_eq!(told, [0, 1, 2], "told after each file");

        let deep = previews.make_folder(&shoot, true, &stop, |_| {});
        assert_eq!((deep.total, deep.made, deep.kept), (3, 1, 2));

        for file in ["a.png", "b.png", "day2/c.png"] {
            let file = shoot.join(file);
            let (hash, stamp) = Previews::key_of(&file).unwrap();
            assert!(previews.get(&file, &hash, stamp).is_some(), "{file:?}");
        }

        let elsewhere = dir.join("elsewhere");
        std::fs::create_dir_all(&elsewhere).unwrap();
        png(&elsewhere.join("d.png"), 800, 600);
        let outside = previews.make_folder(&elsewhere, false, &stop, |_| {});
        assert_eq!((outside.made, outside.skipped), (0, 1), "under no root");
        crate::testing::remove_dir_retry(&dir);
    }

    /// A stop is read between files, and a cache with no room ends the
    /// run at once rather than failing file after file.
    #[test]
    fn a_folder_ahead_stops_when_told_and_when_the_cache_is_full() {
        let dir = scratch("folder-stop");
        let root = dir.join("root");
        std::fs::create_dir_all(&root).unwrap();
        for n in 0..3 {
            png(&root.join(format!("{n}.png")), 1600, 1200);
        }
        let previews = previews_at(&dir, greycard_library::thumbs::DEFAULT_CAP);
        previews.set_roots(vec![root.clone()]);
        let stop = AtomicBool::new(false);
        let count = previews.make_folder(&root, false, &stop, |c| {
            if c.done == 1 {
                stop.store(true, Ordering::Release);
            }
        });
        assert!(count.stopped);
        assert_eq!((count.done, count.made), (1, 1));

        // A cache whose previews fill their room: the run ends before
        // the first file is read.
        let cap = 1024 * 1024;
        let mut thumbs = Thumbs::at(dir.join("full"), cap).with_previews(SIZE, cap);
        thumbs.seed_split(greycard_library::thumbs::Split {
            previews: greycard_library::thumbs::Usage {
                bytes: cap,
                entries: 1,
            },
            ..Default::default()
        });
        let full_cache = Previews::new(Arc::new(Mutex::new(Some(thumbs))));
        full_cache.set_roots(vec![root.clone()]);
        let full = full_cache.make_folder(&root, false, &AtomicBool::new(false), |_| {});
        assert!(full.full, "{full:?}");
        assert_eq!((full.total, full.done, full.made), (3, 0, 0));
        crate::testing::remove_dir_retry(&dir);
    }

    /// An estimate makes nothing: it counts the frames, finds those
    /// kept already, reckons the rest at the typical size while the
    /// cache holds too few to say, and says how many fit.
    #[test]
    fn an_estimate_counts_what_a_folder_would_take_and_makes_nothing() {
        let dir = scratch("estimate");
        let root = dir.join("root");
        let shoot = root.join("Skye");
        std::fs::create_dir_all(shoot.join("day2")).unwrap();
        for name in ["a.png", "b.png", "day2/c.png"] {
            png(&shoot.join(name), 1600, 1200);
        }
        let previews = previews_at(&dir, greycard_library::thumbs::DEFAULT_CAP);
        previews.set_roots(vec![root.clone()]);
        let stop = AtomicBool::new(false);

        let mut told = Vec::new();
        let first = previews.estimate_folder(&shoot, true, &stop, |e| told.push(e.counted));
        assert_eq!(told, [0, 1, 2, 3], "told after each file");
        assert_eq!((first.frames, first.kept, first.to_make), (3, 0, 3));
        assert_eq!(first.per_frame, TYPICAL_BYTES, "too few kept to say");
        assert_eq!(first.bytes, 3 * TYPICAL_BYTES);
        assert_eq!(first.fits, 3);
        let again = previews.estimate_folder(&shoot, true, &stop, |_| {});
        assert_eq!(again.to_make, 3, "the estimate made nothing");

        previews.make_folder(&shoot, false, &stop, |_| {});
        let after = previews.estimate_folder(&shoot, true, &stop, |_| {});
        assert_eq!((after.kept, after.to_make), (2, 1));
        let flat = previews.estimate_folder(&shoot, false, &stop, |_| {});
        assert_eq!((flat.frames, flat.kept, flat.to_make), (2, 2, 0));
        crate::testing::remove_dir_retry(&dir);
    }

    /// The room left is the previews' [`ROOM`] less what they hold, and
    /// a preview is reckoned at the mean of those kept once there are
    /// enough of them; a frame under no root is owed nothing.
    #[test]
    fn an_estimate_says_how_many_fit_the_room_left() {
        let dir = scratch("estimate-room");
        let root = dir.join("root");
        std::fs::create_dir_all(&root).unwrap();
        for n in 0..4 {
            png(&root.join(format!("{n}.png")), 800, 600);
        }
        let cap = 1000 * 1024;
        let mut thumbs = Thumbs::at(dir.join("thumbs"), cap).with_previews(SIZE, cap);
        // 700 KB held in 20 previews: 35 KB a frame, 50 KB of room
        // left under 75 % of the cap (750 KB).
        thumbs.seed_split(greycard_library::thumbs::Split {
            previews: greycard_library::thumbs::Usage {
                bytes: 700 * 1024,
                entries: 20,
            },
            ..Default::default()
        });
        let previews = Previews::new(Arc::new(Mutex::new(Some(thumbs))));
        previews.set_roots(vec![root.clone()]);
        let est = previews.estimate_folder(&root, false, &AtomicBool::new(false), |_| {});
        assert_eq!(est.per_frame, 35 * 1024);
        assert_eq!(est.room_left, Some(50 * 1024));
        assert_eq!((est.to_make, est.fits), (4, 1));

        let elsewhere = dir.join("elsewhere");
        std::fs::create_dir_all(&elsewhere).unwrap();
        png(&elsewhere.join("d.png"), 800, 600);
        let outside = previews.estimate_folder(&elsewhere, false, &AtomicBool::new(false), |_| {});
        assert_eq!((outside.outside, outside.to_make), (1, 0));

        let unknown = Previews::new(Arc::new(Mutex::new(Some(
            Thumbs::at(dir.join("uncounted"), cap).with_previews(SIZE, cap),
        ))));
        unknown.set_roots(vec![root.clone()]);
        let blind = unknown.estimate_folder(&root, false, &AtomicBool::new(false), |_| {});
        assert_eq!((blind.room_left, blind.fits), (None, 0), "not counted yet");
        crate::testing::remove_dir_retry(&dir);
    }

    /// A folder made ahead has the grid's and the strip's thumbnails
    /// beside each preview, under the key the offline grid reads them
    /// by; a preview made without them (an earlier build's) has them
    /// made from it on the next run, and the file is not read again.
    #[test]
    fn a_folder_ahead_makes_the_grids_thumbnails_too() {
        let dir = scratch("folder-thumbs");
        let root = dir.join("root");
        std::fs::create_dir_all(&root).unwrap();
        let file = root.join("a.png");
        png(&file, 3000, 2000);
        let previews = previews_at(&dir, greycard_library::thumbs::DEFAULT_CAP);
        previews.set_roots(vec![root.clone()]);
        let stop = AtomicBool::new(false);
        let count = previews.make_folder(&root, false, &stop, |_| {});
        assert_eq!((count.made, count.thumbs), (1, crate::made::MADE.len()));

        let (hash, _) = Previews::key_of(&file).unwrap();
        let tag = thumb_tag(&file, file_stat(&file).unwrap());
        for size in crate::made::MADE {
            let mut cache = previews.cache.lock().unwrap();
            let thumb = cache.as_mut().unwrap().get(&hash, size, tag).expect("kept");
            assert_eq!(thumb.width.max(thumb.height), size, "{size}");
        }

        // An earlier run's preview alone: its thumbnails made from it,
        // the preview left as it was.
        for size in crate::made::MADE {
            let entry = previews
                .cache
                .lock()
                .unwrap()
                .as_ref()
                .unwrap()
                .entry_path(&hash, size, tag);
            std::fs::remove_file(entry).unwrap();
        }
        let preview = previews
            .cache
            .lock()
            .unwrap()
            .as_ref()
            .unwrap()
            .entry_path(&hash, SIZE, tag);
        let before = std::fs::read(&preview).unwrap();
        assert_eq!(
            previews.make_now(&file).unwrap(),
            Ahead::Kept {
                thumbs: crate::made::MADE.len()
            }
        );
        assert_eq!(std::fs::read(&preview).unwrap(), before, "not made again");
        assert_eq!(previews.make_now(&file).unwrap(), Ahead::Kept { thumbs: 0 });
        crate::testing::remove_dir_retry(&dir);
    }

    /// A camera's JPEG beside a raw of its stem is the raw's frame and
    /// gets no preview of its own, unless the Settings make it a frame
    /// apart; a JPEG with no raw is a frame either way.
    #[test]
    fn a_jpeg_beside_its_raw_is_left_to_the_raw() {
        let dir = scratch("pairs");
        for name in ["P1.ORF", "P1.JPG", "p2.orf", "P2.jpg", "P3.JPG"] {
            std::fs::write(dir.join(name), b"x").unwrap();
        }
        let names = |apart| {
            frames_in(&dir, false, apart)
                .iter()
                .map(|p| p.file_name().unwrap().to_string_lossy().into_owned())
                .collect::<Vec<_>>()
        };
        assert_eq!(names(false), ["P1.ORF", "P3.JPG", "p2.orf"]);
        assert_eq!(
            names(true),
            ["P1.JPG", "P1.ORF", "P2.jpg", "P3.JPG", "p2.orf"]
        );
        crate::testing::remove_dir_retry(&dir);
    }
}
