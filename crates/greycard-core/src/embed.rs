// SPDX-License-Identifier: GPL-3.0-or-later
//! The XMP packet inside a JPEG or a TIFF put in place of the one that
//! is there, as a list of small edits to the file: every other byte is
//! copied as it is, so the picture is never decoded and never changes.
//!
//! | Format | The packet | How it goes in |
//! |---|---|---|
//! | JPEG | its XMP segment (APP1), the standard packet | over the segment; with none there, a segment after the JFIF and EXIF ones |
//! | TIFF | IFD0's `XMLPacket` (700) | over the old packet where it fits; else at the end of the file, IFD0's entry pointed at it, and with no entry a copy of IFD0 with one, at the end too |
//!
//! Nothing a TIFF already holds is moved, so no offset in it goes wrong.
//! A JPEG's segments follow each other, and a packet of another length
//! moves what is after it. The one table in the standard places that
//! says where something after it is, the MPF's of the other pictures in
//! the file, counts from its own place: it stays right while the packet
//! is before it, and a file where it is not is refused unless the length
//! stays.
//!
//! A packet is written with room after it ([`ROOM`]), so the next
//! change of a rating goes over it at the same length.
//!
//! The EXIF `Rating` and `RatingPercent` tags (0x4746, 0x4749), which
//! Windows writes beside the packet, are brought to the stars where the
//! file has them, and never added.
//!
//! What this cannot read for certain it refuses ([`Refused`]): the
//! caller leaves the file alone.

use std::io::{Read, Seek, SeekFrom, Write};
use std::ops::Range;

/// The room left after a new packet, as XMP's spec advises.
pub const ROOM: usize = 2048;

/// The longest packet read or written, as the reader has it.
const MOST: usize = crate::decode::PACKET_MOST as usize;

/// What opens a JPEG's XMP segment, and its EXIF one.
const JPEG_XMP: &[u8] = b"http://ns.adobe.com/xap/1.0/\0";
const JPEG_EXIF: &[u8] = b"Exif\0\0";
/// The longest packet one JPEG segment holds.
const JPEG_MOST: usize = 65_535 - 2 - JPEG_XMP.len();

/// The most segments a JPEG's walk passes: a large profile and a depth
/// map take some hundreds.
const MAX_SEGMENTS: usize = 4096;
/// The most entries IFD0 may hold.
const MAX_ENTRIES: usize = 4096;

const XML_PACKET: u16 = 700;
const RATING: u16 = 0x4746;
const RATING_PERCENT: u16 = 0x4749;

/// Why a file is left alone.
#[derive(Debug)]
pub enum Refused {
    Io(std::io::Error),
    /// Not a JPEG or a TIFF this can write into for certain: why.
    Shape(&'static str),
}

impl std::fmt::Display for Refused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Refused::Io(e) => e.fmt(f),
            Refused::Shape(why) => f.write_str(why),
        }
    }
}

impl std::error::Error for Refused {}

impl From<std::io::Error> for Refused {
    fn from(e: std::io::Error) -> Self {
        Refused::Io(e)
    }
}

type Result<T> = std::result::Result<T, Refused>;

fn no<T>(why: &'static str) -> Result<T> {
    Err(Refused::Shape(why))
}

/// Where a file keeps its packet, and what it says there.
#[derive(Debug)]
pub struct Found {
    /// The packet as the file holds it, its padding included; none when
    /// it has none.
    pub packet: Option<Vec<u8>>,
    /// A TIFF's EXIF `Rating`, which stands where the packet gives no
    /// rating. A JPEG's is not read by greycard, and not said here.
    pub tag: Option<u16>,
    len: u64,
    /// Each EXIF rating tag's value: where, and whether it is the
    /// percentage.
    tags: Vec<(u64, bool)>,
    little: bool,
    place: Place,
}

#[derive(Debug)]
enum Place {
    Jpeg {
        /// The XMP segment, its marker included, or where one goes.
        at: Range<u64>,
        /// An MPF table stands before the packet.
        pictures_before: bool,
    },
    Tiff {
        ifd: u64,
        /// IFD0 whole: its count, its entries, and the next one's place.
        bytes: Vec<u8>,
        /// The packet's entry, by its number, and where its bytes are.
        entry: Option<(usize, Range<u64>)>,
    },
}

/// The file as it is to be: its own bytes with some put in their place.
#[derive(Debug)]
pub struct Plan {
    /// In the file's order, none over another.
    edits: Vec<(Range<u64>, Vec<u8>)>,
    len: u64,
}

fn read_at(file: &mut (impl Read + Seek), at: u64, n: usize) -> std::io::Result<Vec<u8>> {
    let mut bytes = vec![0; n];
    file.seek(SeekFrom::Start(at))?;
    file.read_exact(&mut bytes)?;
    Ok(bytes)
}

fn u16_in(little: bool, b: &[u8]) -> u16 {
    let b = [b[0], b[1]];
    if little {
        u16::from_le_bytes(b)
    } else {
        u16::from_be_bytes(b)
    }
}

fn u32_in(little: bool, b: &[u8]) -> u32 {
    let b = [b[0], b[1], b[2], b[3]];
    if little {
        u32::from_le_bytes(b)
    } else {
        u32::from_be_bytes(b)
    }
}

fn u16_out(little: bool, v: u16) -> [u8; 2] {
    if little {
        v.to_le_bytes()
    } else {
        v.to_be_bytes()
    }
}

fn u32_out(little: bool, v: u32) -> [u8; 4] {
    if little {
        v.to_le_bytes()
    } else {
        v.to_be_bytes()
    }
}

/// The EXIF rating tags among an IFD's `entries`, the first of which is
/// at `at` in the file.
fn rating_tags(entries: &[u8], little: bool, at: u64) -> Vec<(u64, bool)> {
    let mut found = Vec::new();
    for (i, e) in entries.as_chunks::<12>().0.iter().enumerate() {
        let tag = u16_in(little, e);
        // A SHORT, its value in the entry itself.
        if matches!(tag, RATING | RATING_PERCENT)
            && u16_in(little, &e[2..]) == 3
            && (1..=2).contains(&u32_in(little, &e[4..]))
        {
            found.push((at + i as u64 * 12 + 8, tag == RATING_PERCENT));
        }
    }
    found
}

/// Look at the JPEG or TIFF `file`, `len` bytes long, for where its
/// packet is or would go. Only its head and its packet are read.
pub fn find(file: &mut (impl Read + Seek), len: u64) -> Result<Found> {
    if len < 8 {
        return no("too short to be a picture");
    }
    let head = read_at(file, 0, 8)?;
    if head.starts_with(&[0xff, 0xd8, 0xff]) {
        jpeg(file, len)
    } else if head.starts_with(b"II") || head.starts_with(b"MM") {
        tiff(file, len, &head)
    } else {
        no("neither a JPEG nor a TIFF by its first bytes")
    }
}

fn jpeg(file: &mut (impl Read + Seek), len: u64) -> Result<Found> {
    let mut at = 2u64;
    // Where a new segment goes: past the JFIF and the EXIF segments,
    // which their specs want first.
    let (mut lead, mut leading) = (at, true);
    let mut pictures = None;
    let mut found: Option<(Range<u64>, Vec<u8>)> = None;
    let (mut tags, mut little, mut exif) = (Vec::new(), true, false);
    for _ in 0..MAX_SEGMENTS {
        if len - at < 4 {
            return no("its segments run past its end");
        }
        let marker = read_at(file, at, 4)?;
        let code = marker[1];
        if marker[0] != 0xff || matches!(code, 0x00 | 0x01 | 0xd0..=0xd9 | 0xff) {
            return no("its segments are not as a JPEG's are");
        }
        if code == 0xda {
            let (at, packet) = match found {
                Some((at, packet)) => (at, Some(packet)),
                None => (lead..lead, None),
            };
            return Ok(Found {
                packet,
                tag: None,
                len,
                tags,
                little,
                place: Place::Jpeg {
                    pictures_before: pictures.is_some_and(|p| p < at.start),
                    at,
                },
            });
        }
        let n = usize::from(u16::from_be_bytes([marker[2], marker[3]]));
        let end = at + 2 + n as u64;
        if n < 2 || end > len {
            return no("its segments run past its end");
        }
        if matches!(code, 0xe1 | 0xe2) {
            let body = read_at(file, at + 4, n - 2)?;
            if code == 0xe2 && body.starts_with(b"MPF\0") {
                pictures.get_or_insert(at);
            } else if code == 0xe1 && found.is_none() && body.starts_with(JPEG_XMP) {
                found = Some((at..end, body[JPEG_XMP.len()..].to_vec()));
            } else if code == 0xe1 && !exif && body.starts_with(JPEG_EXIF) {
                exif = true;
                (tags, little) = exif_tags(&body[JPEG_EXIF.len()..], at + 10);
                if leading {
                    lead = end;
                }
            }
        }
        // The JFIF segment and the EXIF one, whichever comes first.
        leading = leading && (code == 0xe0 || lead == end);
        if leading {
            lead = end;
        }
        at = end;
    }
    no("more segments than a JPEG has")
}

/// The rating tags in an EXIF segment's IFD0, the TIFF in it at `at` in
/// the file, and its byte order; none where it will not read.
fn exif_tags(body: &[u8], at: u64) -> (Vec<(u64, bool)>, bool) {
    let little = body.starts_with(b"II");
    let read = || {
        let ifd = u32_in(little, body.get(4..8)?) as usize;
        let count = usize::from(u16_in(little, body.get(ifd..ifd.checked_add(2)?)?));
        let entries = body.get(ifd + 2..ifd + 2 + count * 12)?;
        Some(rating_tags(entries, little, at + ifd as u64 + 2))
    };
    if !little && !body.starts_with(b"MM") {
        return (Vec::new(), little);
    }
    (read().unwrap_or_default(), little)
}

fn tiff(file: &mut (impl Read + Seek), len: u64, head: &[u8]) -> Result<Found> {
    let little = head.starts_with(b"II");
    if u16_in(little, &head[2..]) != 42 {
        // A BigTIFF, or a raw's own kind.
        return no("not a TIFF of the plain kind");
    }
    let ifd = u64::from(u32_in(little, &head[4..]));
    if ifd < 8 || ifd + 2 > len {
        return no("its first directory is not in it");
    }
    let count = usize::from(u16_in(little, &read_at(file, ifd, 2)?));
    let whole = 2 + count * 12 + 4;
    if count == 0 || count > MAX_ENTRIES || ifd + whole as u64 > len {
        return no("its first directory is not in it");
    }
    let bytes = read_at(file, ifd, whole)?;
    let entries = &bytes[2..2 + count * 12];
    let tags = rating_tags(entries, little, ifd + 2);
    let tag = tags
        .iter()
        .find(|t| !t.1)
        .map(|t| u16_in(little, &bytes[(t.0 - ifd) as usize..]));
    let (mut packet, mut entry) = (None, None);
    for (i, e) in entries.as_chunks::<12>().0.iter().enumerate() {
        if u16_in(little, e) != XML_PACKET {
            continue;
        }
        let n = u32_in(little, &e[4..]) as usize;
        if !matches!(u16_in(little, &e[2..]), 1 | 7) || n > MOST {
            return no("its packet is not kept as one is");
        }
        let at = if n <= 4 {
            // In the entry itself, too short to be a packet.
            packet = Some(e[8..8 + n].to_vec());
            0..0
        } else {
            let at = u64::from(u32_in(little, &e[8..]));
            let end = at + n as u64;
            if at < 8 || end > len {
                return no("its packet is not in it");
            }
            packet = Some(read_at(file, at, n)?);
            at..end
        };
        entry = Some((i, at));
        break;
    }
    Ok(Found {
        packet,
        tag,
        len,
        tags,
        little,
        place: Place::Tiff { ifd, bytes, entry },
    })
}

/// `packet` with the room after it made or cut so it is `want` bytes
/// long, the spaces before its closing `<?xpacket end` as XMP's spec
/// has them; none when what it says is longer.
fn fitted(packet: &str, want: usize) -> Option<Vec<u8>> {
    let packet = packet.trim_end_matches(['\0', ' ', '\t', '\r', '\n']);
    let (body, tail) = match packet.rfind("<?xpacket end") {
        Some(at) => packet.split_at(at),
        None => (packet, ""),
    };
    let body = body.trim_end();
    let room = want.checked_sub(body.len() + tail.len())?;
    let mut out = Vec::with_capacity(want);
    out.extend(body.as_bytes());
    // Lines of a hundred, the last ending just before the tail.
    out.extend((0..room).map(|i| if (room - i) % 100 == 1 { b'\n' } else { b' ' }));
    out.extend(tail.as_bytes());
    Some(out)
}

/// The length of `packet` with no room in it.
fn bare(packet: &str) -> usize {
    let whole = packet.trim_end_matches(['\0', ' ', '\t', '\r', '\n']);
    match whole.rfind("<?xpacket end") {
        Some(at) => whole[..at].trim_end().len() + 1 + whole.len() - at,
        None => whole.len(),
    }
}

impl Found {
    /// The file with `packet` in place of its own, its own left where it
    /// is with none, and any EXIF rating tag it has saying `stars`.
    pub fn with(&self, packet: Option<&str>, stars: u8) -> Result<Plan> {
        let mut edits: Vec<(Range<u64>, Vec<u8>)> = self
            .tags
            .iter()
            .map(|&(at, percent)| {
                let v = if percent {
                    // Windows' own steps for one to five stars.
                    [0, 1, 25, 50, 75, 99][usize::from(stars.min(5))]
                } else {
                    u16::from(stars)
                };
                (at..at + 2, u16_out(self.little, v).to_vec())
            })
            .collect();
        if let Some(packet) = packet {
            if bare(packet) > MOST {
                return no("the packet is too long");
            }
            match &self.place {
                Place::Jpeg {
                    at,
                    pictures_before,
                } => edits.push((at.clone(), self.segment(packet, *pictures_before)?)),
                Place::Tiff { ifd, bytes, entry } => {
                    self.tiff_edits(packet, *ifd, bytes, entry.as_ref(), &mut edits)?;
                }
            }
        }
        edits.sort_by_key(|(at, _)| at.start);
        Ok(Plan {
            edits,
            len: self.len,
        })
    }

    /// A JPEG's XMP segment holding `packet`, as long as the one it has
    /// where that will do.
    fn segment(&self, packet: &str, pictures_before: bool) -> Result<Vec<u8>> {
        let same = self
            .packet
            .as_ref()
            .and_then(|old| fitted(packet, old.len()));
        let packet = match same {
            Some(p) => p,
            None if pictures_before => {
                return no(
                    "its other pictures are found from before its packet, which has no room",
                );
            }
            None => {
                let bare = bare(packet);
                if bare > JPEG_MOST {
                    return no("the packet is longer than a JPEG's segment");
                }
                fitted(packet, (bare + ROOM).min(JPEG_MOST)).unwrap_or_default()
            }
        };
        let n = 2 + JPEG_XMP.len() + packet.len();
        let mut out = vec![0xff, 0xe1];
        out.extend((n as u16).to_be_bytes());
        out.extend(JPEG_XMP);
        out.extend(packet);
        Ok(out)
    }

    fn tiff_edits(
        &self,
        packet: &str,
        ifd: u64,
        bytes: &[u8],
        entry: Option<&(usize, Range<u64>)>,
        edits: &mut Vec<(Range<u64>, Vec<u8>)>,
    ) -> Result<()> {
        let little = self.little;
        if let Some((_, at)) = entry
            && let Some(p) = fitted(packet, (at.end - at.start) as usize)
        {
            edits.push((at.clone(), p));
            return Ok(());
        }
        let packet = fitted(packet, bare(packet) + ROOM).unwrap_or_default();
        // At the end, on a word boundary as the spec wants.
        let end = self.len + self.len % 2;
        let mut tail = vec![0; (end - self.len) as usize];
        // The packet's entry, its bytes at `at`.
        let pointed = |at: u64| -> Result<Vec<u8>> {
            let Ok(offset) = u32::try_from(at) else {
                return no("a TIFF this long has no room for a packet");
            };
            if at + packet.len() as u64 > u64::from(u32::MAX) {
                return no("a TIFF this long has no room for a packet");
            }
            let mut e = u16_out(little, XML_PACKET).to_vec();
            e.extend(u16_out(little, 1));
            e.extend(u32_out(little, packet.len() as u32));
            e.extend(u32_out(little, offset));
            Ok(e)
        };
        if let Some((i, _)) = entry {
            let at = ifd + 2 + *i as u64 * 12;
            edits.push((at..at + 12, pointed(end)?));
        } else {
            // IFD0 again with the entry in its order, and the header
            // pointed at it. The old one is left, read by nobody.
            let old = &bytes[2..bytes.len() - 4];
            let mut entries: Vec<[u8; 12]> = old.as_chunks::<12>().0.to_vec();
            // The ratings go into the new one.
            for (at, value) in edits.drain(..) {
                let at = (at.start - ifd - 2) as usize;
                entries[at / 12][at % 12..at % 12 + 2].copy_from_slice(&value);
            }
            let to = entries
                .iter()
                .position(|e| u16_in(little, e) > XML_PACKET)
                .unwrap_or(entries.len());
            let long = 2 + (entries.len() as u64 + 1) * 12 + 4;
            let mut new = [0; 12];
            new.copy_from_slice(&pointed(end + long)?);
            entries.insert(to, new);
            tail.extend(u16_out(little, entries.len() as u16));
            tail.extend(entries.as_flattened());
            tail.extend(&bytes[bytes.len() - 4..]);
            edits.push((4..8, u32_out(little, end as u32).to_vec()));
        }
        tail.extend(packet);
        edits.push((self.len..self.len, tail));
        Ok(())
    }
}

impl Plan {
    /// Write the file as it is to be: `from`, the file it was found in,
    /// copied to `to` with the edits in their places. `moved` is called
    /// at each piece copied, for a wait that gives up on a stall; its
    /// error ends the copy.
    pub fn write(
        &self,
        from: &mut (impl Read + Seek),
        to: &mut impl Write,
        mut moved: impl FnMut() -> std::io::Result<()>,
    ) -> std::io::Result<()> {
        let mut buf = vec![0; 1 << 20];
        let mut copy = |range: Range<u64>, to: &mut dyn Write| -> std::io::Result<()> {
            from.seek(SeekFrom::Start(range.start))?;
            let mut left = range.end - range.start;
            while left > 0 {
                let n = left.min(buf.len() as u64) as usize;
                from.read_exact(&mut buf[..n])?;
                to.write_all(&buf[..n])?;
                left -= n as u64;
                moved()?;
            }
            Ok(())
        };
        let mut at = 0;
        for (range, bytes) in &self.edits {
            copy(at..range.start, to)?;
            to.write_all(bytes)?;
            at = range.end;
        }
        copy(at..self.len, to)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    fn packet(stars: u8) -> String {
        format!(
            "<?xpacket begin=\"\u{feff}\" id=\"W5M0MpCehiHzreSzNTczkc9d\"?>\n<x:xmpmeta \
             xmlns:x=\"adobe:ns:meta/\"><r>{stars}</r></x:xmpmeta>\n<?xpacket end=\"w\"?>\n"
        )
    }

    fn segment(code: u8, body: &[u8]) -> Vec<u8> {
        let mut s = vec![0xff, code];
        s.extend((body.len() as u16 + 2).to_be_bytes());
        s.extend(body);
        s
    }

    fn put(file: &[u8], packet: Option<&str>, stars: u8) -> Result<Vec<u8>> {
        let mut from = Cursor::new(file);
        let plan = find(&mut from, file.len() as u64)?.with(packet, stars)?;
        let mut out = Vec::new();
        plan.write(&mut from, &mut out, || Ok(()))?;
        Ok(out)
    }

    fn found(file: &[u8]) -> Found {
        find(&mut Cursor::new(file), file.len() as u64).unwrap()
    }

    /// The packet's words, its room left out.
    fn says(file: &[u8]) -> String {
        let p = String::from_utf8(found(file).packet.unwrap()).unwrap();
        p[p.find("<r>").unwrap()..p.find("</r>").unwrap()].to_string()
    }

    /// An EXIF segment's body with `Rating` and `RatingPercent` in it.
    fn exif(stars: u16, percent: u16) -> Vec<u8> {
        let mut b = b"Exif\0\0MM\0*\0\0\0\x08\0\x02".to_vec();
        for (tag, v) in [(RATING, stars), (RATING_PERCENT, percent)] {
            b.extend(tag.to_be_bytes());
            b.extend([0, 3, 0, 0, 0, 1]);
            b.extend(v.to_be_bytes());
            b.extend([0, 0]);
        }
        b.extend([0; 4]);
        b
    }

    /// The scan and what comes after the picture.
    const SCAN: &[u8] = b"\xff\xda\x00\x02picture\xff\x00data\xff\xd9and what follows it";

    fn jpeg_of(segments: &[Vec<u8>]) -> Vec<u8> {
        let mut f = vec![0xff, 0xd8];
        f.extend(segments.concat());
        f.extend(SCAN);
        f
    }

    fn xmp_body(p: &str) -> Vec<u8> {
        [JPEG_XMP, p.as_bytes()].concat()
    }

    #[test]
    fn a_jpeg_with_no_packet_takes_one_after_its_exif() {
        let (jfif, ex) = (segment(0xe0, b"JFIF\0"), segment(0xe1, &exif(2, 25)));
        let mpf = segment(0xe2, b"MPF\0table");
        let file = jpeg_of(&[jfif.clone(), ex, mpf.clone()]);
        let out = put(&file, Some(&packet(4)), 4).unwrap();
        assert_eq!(says(&out), "<r>4");
        // The EXIF's own tags follow; the MPF is after the packet; the
        // rest is byte for byte what it was.
        let ex = segment(0xe1, &exif(4, 75));
        let lead = 2 + jfif.len() + ex.len();
        assert_eq!(out[2..lead], [jfif, ex].concat());
        assert!(out.ends_with(&[mpf.as_slice(), SCAN].concat()));
        assert_eq!(&out[lead..lead + 2], [0xff, 0xe1]);
    }

    #[test]
    fn a_jpeg_s_next_change_keeps_every_length() {
        let file = jpeg_of(&[segment(0xdb, b"tables")]);
        let first = put(&file, Some(&packet(1)), 1).unwrap();
        let second = put(&first, Some(&packet(5)), 5).unwrap();
        assert_eq!(first.len(), second.len());
        let changed = first.iter().zip(&second).filter(|(a, b)| a != b).count();
        assert_eq!(changed, 1, "the one digit");
        // With no EXIF, it is the first segment.
        assert_eq!(&first[2..4], [0xff, 0xe1]);
        assert!(first.ends_with(&file[2..]));
    }

    #[test]
    fn a_packet_that_would_move_an_mpf_s_pictures_is_refused() {
        let tight = packet(3);
        let mpf = segment(0xe2, b"MPF\0table");
        let file = jpeg_of(&[mpf, segment(0xe1, &xmp_body(&tight))]);
        let longer = tight.replace("<r>", "<r>and more ");
        assert!(matches!(
            put(&file, Some(&longer), 3),
            Err(Refused::Shape(_))
        ));
        // At the same length nothing moves, and it goes.
        let same = put(&file, Some(&packet(4)), 4).unwrap();
        assert_eq!(same.len(), file.len());
        assert_eq!(says(&same), "<r>4");
    }

    #[test]
    fn a_jpeg_cut_short_or_with_too_long_a_packet_is_refused() {
        let file = jpeg_of(&[segment(0xe1, &xmp_body(&packet(3)))]);
        for n in [0, 3, 9, 60, 100] {
            assert!(put(&file[..n], Some(&packet(4)), 4).is_err(), "{n}");
        }
        let long = packet(3).replace("<r>", &format!("<r>{}", "x".repeat(JPEG_MOST)));
        assert!(put(&file, Some(&long), 3).is_err());
        assert!(put(b"\x89PNG\r\n\x1a\nand more", Some(&packet(4)), 4).is_err());
    }

    /// A TIFF of `order` whose IFD0 has a width, a tag past the
    /// packet's, the packet when given, and a rating when given, then a
    /// strip.
    fn tiff_of(little: bool, packet: Option<&str>, stars: Option<u16>) -> Vec<u8> {
        let mut entries: Vec<(u16, u16, u32, Vec<u8>)> =
            vec![(256, 4, 1, u32_out(little, 9).to_vec())];
        let short = |v: u16| [u16_out(little, v), [0, 0]].concat();
        if let Some(p) = packet {
            entries.push((XML_PACKET, 1, p.len() as u32, Vec::new()));
        }
        if let Some(s) = stars {
            entries.push((RATING, 3, 1, short(s)));
        }
        entries.push((0x8000, 3, 1, short(7)));
        let data = 8 + 2 + entries.len() * 12 + 4;
        let mut f = if little { b"II*\0" } else { b"MM\0*" }.to_vec();
        f.extend(u32_out(little, 8));
        f.extend(u16_out(little, entries.len() as u16));
        for (tag, kind, n, value) in &entries {
            f.extend(u16_out(little, *tag));
            f.extend(u16_out(little, *kind));
            f.extend(u32_out(little, *n));
            if value.is_empty() {
                f.extend(u32_out(little, data as u32));
            } else {
                f.extend(value);
            }
        }
        f.extend(u32_out(little, 0x1234));
        f.extend(packet.unwrap_or_default().as_bytes());
        f.extend(b"the strip's pixels");
        f
    }

    /// Every byte of `file` past its header is where it was in `out`,
    /// but for `may` of them.
    fn stays(file: &[u8], out: &[u8], may: usize) {
        let moved = file[8..].iter().zip(&out[8..]).filter(|(a, b)| a != b);
        assert!(moved.count() <= may);
        assert!(out.len() >= file.len());
    }

    #[test]
    fn a_tiff_with_no_packet_takes_one_at_its_end() {
        for little in [true, false] {
            for stars in [None, Some(2)] {
                let file = tiff_of(little, None, stars);
                let out = put(&file, Some(&packet(4)), 4).unwrap();
                stays(&file, &out, 0);
                assert_eq!(says(&out), "<r>4");
                let now = found(&out);
                assert_eq!(now.tag, stars.map(|_| 4));
                let Place::Tiff { bytes, .. } = &now.place else {
                    panic!("a TIFF");
                };
                let n = bytes.len();
                let tags: Vec<u16> = bytes[2..n - 4]
                    .as_chunks::<12>()
                    .0
                    .iter()
                    .map(|e| u16_in(little, e))
                    .collect();
                assert!(tags.is_sorted(), "{tags:?}");
                assert_eq!(u32_in(little, &bytes[n - 4..]), 0x1234, "the next IFD");
                // And the next change goes over it.
                let again = put(&out, Some(&packet(5)), 5).unwrap();
                assert_eq!(again.len(), out.len());
                assert_eq!(says(&again), "<r>5");
            }
        }
    }

    #[test]
    fn a_tiff_s_packet_with_no_room_goes_to_the_end() {
        for little in [true, false] {
            let file = tiff_of(little, Some(&packet(3)), Some(3));
            // The same length goes over it.
            let same = put(&file, Some(&packet(1)), 1).unwrap();
            assert_eq!(same.len(), file.len());
            assert_eq!((says(&same).as_str(), found(&same).tag), ("<r>1", Some(1)));
            // A longer one moves, and nothing else does.
            let longer = packet(2).replace("<r>", "<r>and more ");
            let out = put(&file, Some(&longer), 2).unwrap();
            stays(&file, &out, 12 + 2);
            assert_eq!(says(&out), "<r>and more 2");
        }
    }

    #[test]
    fn the_tag_alone_changes_two_bytes() {
        let file = tiff_of(true, None, Some(4));
        let out = put(&file, None, 0).unwrap();
        assert_eq!(out.len(), file.len());
        assert_eq!(found(&out).tag, Some(0));
        assert!(found(&out).packet.is_none());
    }

    #[test]
    fn a_tiff_that_is_not_plain_is_refused() {
        let file = tiff_of(true, Some(&packet(3)), None);
        let mut big = file.clone();
        big[2] = 43;
        assert!(put(&big, Some(&packet(4)), 4).is_err());
        // An IFD, or a packet, past the end.
        let mut far = file.clone();
        far[4..8].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(put(&far, Some(&packet(4)), 4).is_err());
        assert!(put(&file[..80], Some(&packet(4)), 4).is_err());
    }

    /// Any bytes at all are refused or written, and never a panic.
    #[test]
    fn no_flipped_byte_panics() {
        for file in [
            jpeg_of(&[
                segment(0xe1, &exif(2, 25)),
                segment(0xe1, &xmp_body(&packet(3))),
            ]),
            tiff_of(true, Some(&packet(3)), Some(3)),
            tiff_of(false, None, Some(3)),
        ] {
            for i in 0..file.len() {
                for v in [0, 1, 0x7f, 0xff] {
                    let mut f = file.clone();
                    f[i] = v;
                    let _ = put(&f, Some(&packet(4)), 4);
                }
            }
        }
    }
}
