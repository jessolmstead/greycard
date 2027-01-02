//! A frame's stars and label put into the picture's own file, a JPEG
//! or a TIFF, for the library tools that read no sidecar: its XMP
//! packet changed ([`crate::xmp`]) and put back
//! ([`greycard_core::embed`]), the picture's bytes copied as they are.
//!
//! The file is one the user cannot make again, so the new one is
//! written whole and synced beside it, read back, and only then renamed
//! over it, and only while the old one is still the file that was read.

use std::path::{Path, PathBuf};

use greycard_core::embed::{self, Refused};
use greycard_edit::meta::Meta;

/// What became of a file asked to say a frame's stars and label.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Put {
    /// It says them already, and was not touched.
    Same,
    /// It says them now.
    Written,
    /// The caller held it back, asked once the file was known to need a
    /// write.
    Held,
    /// The caller ended the write, and the old file is as it was.
    Stopped,
}

/// Whether the file at `path` is one the stars and the label can be put
/// into, by its name: a JPEG or a TIFF.
pub fn takes_marks(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| ["jpg", "jpeg", "tif", "tiff"].contains(&e.to_ascii_lowercase().as_str()))
        && greycard_core::picture::is_picture_path(path)
}

fn refused(e: Refused) -> std::io::Error {
    match e {
        Refused::Io(e) => e,
        Refused::Shape(why) => std::io::Error::new(std::io::ErrorKind::InvalidData, why),
    }
}

/// What the file `file` is to become to say `meta`'s stars and label;
/// none when it says them.
fn plan(file: &mut std::fs::File, meta: &Meta) -> std::io::Result<Option<embed::Plan>> {
    let len = file.metadata()?.len();
    let found = embed::find(&mut std::io::BufReader::new(&mut *file), len).map_err(refused)?;
    // A packet in another encoding is not one to change as text.
    let packet = found
        .packet
        .as_deref()
        .map(std::str::from_utf8)
        .transpose()
        .map_err(std::io::Error::other)?;
    let Some(new) =
        crate::xmp::marks_into(packet, found.tag, meta).map_err(std::io::Error::other)?
    else {
        return Ok(None);
    };
    found
        .with(new.as_deref(), meta.rating)
        .map(Some)
        .map_err(refused)
}

/// Put `meta`'s stars and label into the picture at `path`. `may` is
/// asked once the file is known to need it, with nothing written yet;
/// `go_on` is asked as the copy goes on and before the new file takes
/// the old one's name, and its no leaves the old one.
///
/// A link stays a link and the file it names is the one written; the
/// file's permissions, extended attributes, and creation date stay
/// ([`carry_over`]); one that may not be written is refused. The file's
/// time is the write's, so a backup sees it changed.
pub fn put_marks(
    path: &Path,
    meta: &Meta,
    may: impl FnOnce() -> bool,
    mut go_on: impl FnMut() -> bool,
) -> std::io::Result<Put> {
    let mut file = std::fs::File::open(path)?;
    let was = file.metadata()?;
    let Some(plan) = plan(&mut file, meta)? else {
        return Ok(Put::Same);
    };
    if !may() {
        return Ok(Put::Held);
    }
    // Opened for writing and not cut: only whether it may be.
    drop(std::fs::OpenOptions::new().write(true).open(path)?);
    let target: PathBuf = if path.is_symlink() {
        std::fs::canonicalize(path)?
    } else {
        path.to_path_buf()
    };
    let mut stopped = false;
    let staged = greycard_edit::Staged::write_with(&target, |to| {
        plan.write(&mut file, to, || {
            stopped = !go_on();
            if stopped {
                return Err(std::io::Error::other("stopped"));
            }
            Ok(())
        })
    });
    if stopped {
        return Ok(Put::Stopped);
    }
    let staged = staged?;
    if self::plan(&mut std::fs::File::open(staged.temp())?, meta)?.is_some() {
        return Err(std::io::Error::other(
            "the file written does not say the rating; the old one is left",
        ));
    }
    carry_over(&file, &was, staged.temp());
    // A volume with no permissions to set still takes the write.
    if let Err(e) = std::fs::set_permissions(staged.temp(), was.permissions()) {
        log::debug!("{}: its permissions not kept: {e}", target.display());
    }
    let now = std::fs::metadata(&target)?;
    if now.len() != was.len() || now.modified().ok() != was.modified().ok() {
        return Err(std::io::Error::other(
            "the file changed while its rating was written; it is left as it is",
        ));
    }
    drop(file);
    Ok(if staged.commit_while(go_on)? {
        Put::Written
    } else {
        Put::Stopped
    })
}

/// What the file `from` carries beside its bytes and its permissions,
/// put on the one at `to`: its extended attributes, where a Mac keeps
/// the Finder's tags and comments and Linux the access lists; and, where
/// the system has a way to set it (a Mac, Windows), its creation date
/// from `was`. What the volume at `to` does not take is left out, with a
/// line in the log: the rating is not worth less for it, and the
/// system's own attributes are refused as a rule.
fn carry_over(from: &std::fs::File, was: &std::fs::Metadata, to: &Path) {
    #[cfg(unix)]
    {
        use xattr::FileExt;
        let names = from.list_xattr().map(Iterator::collect::<Vec<_>>);
        for name in names.unwrap_or_default() {
            let put = match from.get_xattr(&name) {
                Ok(Some(value)) => xattr::set(to, &name, &value),
                Ok(None) => Ok(()),
                Err(e) => Err(e),
            };
            if let Err(e) = put {
                log::debug!("{}: its {name:?} not kept: {e}", to.display());
            }
        }
    }
    #[cfg(not(unix))]
    let _ = from;
    #[cfg(any(target_os = "macos", windows))]
    {
        #[cfg(target_os = "macos")]
        use std::os::macos::fs::FileTimesExt;
        #[cfg(windows)]
        use std::os::windows::fs::FileTimesExt;
        let put = was.created().and_then(|made| {
            std::fs::OpenOptions::new()
                .write(true)
                .open(to)?
                .set_times(std::fs::FileTimes::new().set_created(made))
        });
        if let Err(e) = put {
            log::debug!("{}: its creation date not kept: {e}", to.display());
        }
    }
    #[cfg(not(any(target_os = "macos", windows)))]
    let _ = was;
}

#[cfg(test)]
mod tests {
    use super::*;
    use greycard_core::testing::Scratch;
    use greycard_edit::meta::{Flag, Label};
    use image::ImageEncoder;

    fn meta(rating: u8, label: Label) -> Meta {
        Meta {
            rating,
            label,
            ..Meta::default()
        }
    }

    fn put(path: &Path, meta: &Meta) -> Put {
        put_marks(path, meta, || true, || true).unwrap()
    }

    /// The stars and the label as greycard reads them inside a file.
    fn said(path: &Path) -> (Option<u8>, Label) {
        let inside = crate::on_disk::inside_read(path).unwrap();
        (inside.stars, inside.words.label)
    }

    /// A picture of each kind, as an encoder writes one.
    fn pictures(dir: &Path) -> [PathBuf; 2] {
        let picture = image::RgbImage::from_fn(64, 48, |x, y| {
            image::Rgb([(x * 3) as u8, (y * 5) as u8, (x + y) as u8])
        });
        let (jpeg, tiff) = (dir.join("a.jpg"), dir.join("a.tif"));
        let mut bytes = Vec::new();
        image::codecs::jpeg::JpegEncoder::new(&mut bytes)
            .write_image(&picture, 64, 48, image::ExtendedColorType::Rgb8)
            .unwrap();
        std::fs::write(&jpeg, bytes).unwrap();
        picture.save(&tiff).unwrap();
        [jpeg, tiff]
    }

    /// The stars and the label go into a JPEG and a TIFF, change, and go
    /// again, and the picture decodes to the same pixels throughout.
    #[test]
    fn a_rating_goes_into_the_file_and_the_picture_stays() {
        let dir = Scratch::new("round");
        for path in pictures(&dir) {
            let pixels = image::open(&path).unwrap();
            assert_eq!(put(&path, &meta(0, Label::None)), Put::Same);
            for (stars, label) in [
                (4, Label::Red),
                (2, Label::Red),
                (2, Label::None),
                (0, Label::Blue),
                (0, Label::None),
            ] {
                let m = meta(stars, label);
                assert_eq!(put(&path, &m), Put::Written, "{path:?} {stars}");
                assert_eq!(said(&path), ((stars > 0).then_some(stars), label));
                assert_eq!(image::open(&path).unwrap(), pixels);
                let before = std::fs::read(&path).unwrap();
                assert_eq!(put(&path, &m), Put::Same);
                assert_eq!(std::fs::read(&path).unwrap(), before);
            }
        }
        // Nothing left beside them.
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 2);
    }

    const THEIRS: &str = "<?xpacket begin=\"\" id=\"W5M0MpCehiHzreSzNTczkc9d\"?><x:xmpmeta \
        xmlns:x=\"adobe:ns:meta/\" x:xmptk=\"Adobe XMP Core 7.0\"><rdf:RDF \
        xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\"><rdf:Description \
        rdf:about=\"\" xmlns:xmp=\"http://ns.adobe.com/xap/1.0/\" \
        xmlns:dc=\"http://purl.org/dc/elements/1.1/\" \
        xmlns:crs=\"http://ns.adobe.com/camera-raw-settings/1.0/\" \
        xmp:Rating=\"2\" xmp:Label=\"Review\" xmp:CreateDate=\"2026-01-02T03:04:05\" \
        crs:Exposure2012=\"+0.35\"><dc:subject><rdf:Bag><rdf:li>Sea</rdf:li></rdf:Bag>\
        </dc:subject></rdf:Description></rdf:RDF></x:xmpmeta><?xpacket end=\"w\"?>";

    /// Another program's packet changes at the rating alone: its
    /// keywords, its develop, its dates, and a label that is none of
    /// ours stay as written, whatever the frame's meta says of them.
    #[test]
    fn only_the_rating_and_the_label_of_a_packet_change() {
        let new = |m: &Meta| crate::xmp::marks_into(Some(THEIRS), None, m).unwrap();
        let mut m = meta(5, Label::None);
        m.set_keywords(vec!["Other".into()]);
        m.set_caption("Not theirs");
        m.time_shift = 60;
        m.flag = Flag::Pick;
        assert_eq!(
            new(&m),
            Some(Some(THEIRS.replace("Rating=\"2\"", "Rating=\"5\"")))
        );
        m.rating = 2;
        assert_eq!(new(&m), None);
        m.label = Label::Green;
        assert_eq!(new(&m), Some(Some(THEIRS.replace("Review", "Green"))));
    }

    /// A reject is no rating: another tool's -1 stands, and ours is not
    /// written.
    #[test]
    fn a_reject_is_not_written() {
        let minus = THEIRS.replace("Rating=\"2\"", "Rating=\"-1\"");
        let mut m = meta(0, Label::None);
        m.flag = Flag::Reject;
        let into = |p| crate::xmp::marks_into(p, None, &m).unwrap();
        assert_eq!(into(None), None);
        assert_eq!(into(Some(&minus)), None);
    }

    /// A file held back, one whose packet will not parse, one that is no
    /// JPEG for all its name, and one changed meanwhile keep every byte,
    /// and leave nothing beside them.
    #[test]
    fn a_file_not_written_keeps_every_byte() {
        let dir = Scratch::new("kept");
        let [jpeg, tiff] = pictures(&dir);
        std::fs::remove_file(tiff).unwrap();
        let m = meta(3, Label::None);
        let good = std::fs::read(&jpeg).unwrap();
        assert_eq!(put_marks(&jpeg, &m, || false, || true).unwrap(), Put::Held);
        assert_eq!(std::fs::read(&jpeg).unwrap(), good);

        let mut torn = vec![0xff, 0xd8, 0xff, 0xe1, 0, 37];
        torn.extend(b"http://ns.adobe.com/xap/1.0/\0<x:xmp");
        torn[5] = (torn.len() - 4) as u8;
        torn.extend(&good[2..]);
        for bytes in [torn, b"not a picture at all".to_vec()] {
            std::fs::write(&jpeg, &bytes).unwrap();
            assert!(put_marks(&jpeg, &m, || true, || true).is_err());
            assert_eq!(std::fs::read(&jpeg).unwrap(), bytes);
        }

        std::fs::write(&jpeg, &good).unwrap();
        let theirs = [good.as_slice(), b"more"].concat();
        let meanwhile = || {
            std::fs::write(&jpeg, &theirs).unwrap();
            true
        };
        assert!(put_marks(&jpeg, &m, meanwhile, || true).is_err());
        assert_eq!(std::fs::read(&jpeg).unwrap(), theirs);
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
    }

    /// A link stays one, its file written; the permissions stay; a file
    /// that may not be written is refused.
    #[cfg(unix)]
    #[test]
    fn a_link_and_the_permissions_stay() {
        use std::os::unix::fs::PermissionsExt;
        let dir = Scratch::new("link");
        let [jpeg, _] = pictures(&dir);
        let mode = |m: u32| std::fs::set_permissions(&jpeg, PermissionsExt::from_mode(m)).unwrap();
        mode(0o640);
        let link = dir.join("link.jpg");
        std::os::unix::fs::symlink(&jpeg, &link).unwrap();
        assert_eq!(put(&link, &meta(3, Label::None)), Put::Written);
        assert!(link.is_symlink());
        assert_eq!(said(&jpeg).0, Some(3));
        let now = std::fs::metadata(&jpeg).unwrap().permissions().mode();
        assert_eq!(now & 0o777, 0o640);
        mode(0o440);
        // Root may write any file, and is not refused.
        if std::fs::OpenOptions::new().write(true).open(&jpeg).is_err() {
            let e = put_marks(&jpeg, &meta(4, Label::None), || true, || true).unwrap_err();
            assert_eq!(e.kind(), std::io::ErrorKind::PermissionDenied);
            assert_eq!(said(&jpeg).0, Some(3));
        }
    }

    /// The new file has the old one's extended attributes, and its
    /// creation date where the system lets one be set.
    #[test]
    fn what_a_file_carries_beside_its_bytes_stays() {
        let dir = Scratch::new("carried");
        for path in pictures(&dir) {
            #[cfg(unix)]
            let has = {
                let names = [
                    "user.greycard.test",
                    #[cfg(target_os = "macos")]
                    "com.apple.metadata:_kMDItemUserTags",
                ];
                // Some file systems keep none, a test's own among them.
                let put = |n: &&str| xattr::set(&path, n, b"red\n6").is_ok();
                let has: Vec<&str> = names.into_iter().filter(put).collect();
                assert!(!has.is_empty() || !cfg!(target_os = "macos"));
                has
            };
            #[cfg(any(target_os = "macos", windows))]
            let made = {
                #[cfg(target_os = "macos")]
                use std::os::macos::fs::FileTimesExt;
                #[cfg(windows)]
                use std::os::windows::fs::FileTimesExt;
                let made = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_600_000_000);
                let file = std::fs::OpenOptions::new().write(true).open(&path).unwrap();
                file.set_times(std::fs::FileTimes::new().set_created(made))
                    .unwrap();
                made
            };
            assert_eq!(put(&path, &meta(3, Label::Red)), Put::Written);
            #[cfg(unix)]
            for name in has {
                let kept = xattr::get(&path, name).unwrap();
                assert_eq!(kept.as_deref(), Some(b"red\n6".as_slice()), "{name}");
            }
            #[cfg(any(target_os = "macos", windows))]
            assert_eq!(std::fs::metadata(&path).unwrap().created().unwrap(), made);
        }
    }

    /// A write told to stop, in the copy or just before the new file
    /// would take its place, leaves the old one and nothing beside it.
    #[test]
    fn a_write_told_to_stop_leaves_the_file() {
        let dir = Scratch::new("stopped");
        for path in pictures(&dir) {
            let before = std::fs::read(&path).unwrap();
            let files = || std::fs::read_dir(path.parent().unwrap()).unwrap().count();
            let there = files();
            let mut asked = 0;
            let count = |stop_at: usize, asked: &mut usize| {
                *asked = 0;
                put_marks(
                    &path,
                    &meta(4, Label::None),
                    || true,
                    || {
                        *asked += 1;
                        *asked != stop_at
                    },
                )
                .unwrap()
            };
            assert_eq!(count(1, &mut asked), Put::Stopped);
            // The last ask of a write let through is the one at the end.
            let copy = dir.join("whole").with_extension(path.extension().unwrap());
            std::fs::copy(&path, &copy).unwrap();
            let mut asks = 0;
            let put = put_marks(
                &copy,
                &meta(4, Label::None),
                || true,
                || {
                    asks += 1;
                    true
                },
            );
            assert_eq!(put.unwrap(), Put::Written);
            std::fs::remove_file(&copy).unwrap();
            assert!(asks > 1);
            assert_eq!(count(asks, &mut asked), Put::Stopped);
            assert_eq!(asked, asks);
            assert_eq!(std::fs::read(&path).unwrap(), before);
            assert_eq!(files(), there);
        }
    }
}
