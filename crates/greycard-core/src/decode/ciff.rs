//! Minimal Canon CIFF metadata reader for the facts `rawler`'s CRW
//! decoder does not expose yet.
//!
//! Canon CRW files store a little-endian CIFF heap after an `II` head
//! with `HEAPCCDR` at bytes 6..14. The heap ends with a 32-bit offset
//! to its entry table; each entry is a 16-bit tag (storage location in
//! bits 14..15, data type in bits 11..13, id in bits 0..10), followed by
//! either a 32-bit length and offset into the heap or 8 bytes inline.
//!
//! Currently this reads `CameraSettings` (0x102d) index 29
//! (`FlashBits`: 0 = no flash bits set, nonzero = flash fired/used).

use std::collections::HashSet;

const CIFF_MAGIC: &[u8; 8] = b"HEAPCCDR";
const TAG_CAMERA_SETTINGS: u16 = 0x102d;
const TYPE_SHORT: u16 = 0x1000;
const TYPE_SUB1: u16 = 0x2800;
const TYPE_SUB2: u16 = 0x3000;
const STORAGE_IN_HEAP: u16 = 0x0000;
const STORAGE_IN_ENTRY: u16 = 0x4000;
const FLASH_BITS_INDEX: usize = 29;
const MAX_DEPTH: u32 = 10;

/// True when `file` is a Canon CIFF (CRW) whose `CameraSettings` tag
/// records nonzero `FlashBits` (index 29). Returns `false` for
/// non-CIFF files, malformed heaps, or files without the tag.
pub(super) fn flash_fired(file: &[u8]) -> bool {
    let Some(root_start) = ciff_root(file) else {
        return false;
    };
    let mut visited = HashSet::new();
    visited.insert((root_start, file.len()));
    let mut budget = file.len().saturating_mul(2).saturating_add(1024);
    find_camera_settings_flash(file, root_start, file.len(), 0, &mut visited, &mut budget)
        .is_some_and(|v| v != 0)
}

fn ciff_root(file: &[u8]) -> Option<usize> {
    if file.len() < 14 || !file.starts_with(b"II") || &file[6..14] != CIFF_MAGIC {
        return None;
    }
    let header_len = le_u32(file, 2)? as usize;
    (header_len >= 14 && header_len < file.len()).then_some(header_len)
}

fn find_camera_settings_flash(
    buf: &[u8],
    start: usize,
    end: usize,
    depth: u32,
    visited: &mut HashSet<(usize, usize)>,
    budget: &mut usize,
) -> Option<u16> {
    if depth > MAX_DEPTH || end > buf.len() {
        return None;
    }
    let table_end = end.checked_sub(4)?;
    if table_end < start {
        return None;
    }
    let value_len = le_u32(buf, table_end)? as usize;
    let table = start.checked_add(value_len)?;
    if table.checked_add(2)? > table_end {
        return None;
    }
    let count = le_u16(buf, table)? as usize;
    let entries_end = table.checked_add(2)?.checked_add(count.checked_mul(10)?)?;
    if entries_end > table_end {
        return None;
    }

    for i in 0..count {
        *budget = budget.checked_sub(10)?;
        let entry = table + 2 + i * 10;
        let tag = le_u16(buf, entry)?;
        let storage = tag & 0xc000;
        let typ = tag & 0x3800;
        let id = tag & 0x3fff;

        let (data_start, data_len) = match storage {
            STORAGE_IN_HEAP => {
                let len = le_u32(buf, entry + 2)? as usize;
                let off = le_u32(buf, entry + 6)? as usize;
                (start.checked_add(off)?, len)
            }
            STORAGE_IN_ENTRY => (entry + 2, 8),
            _ => continue,
        };
        let data_end = data_start.checked_add(data_len)?;
        if data_end > buf.len() {
            return None;
        }

        if typ == TYPE_SUB1 || typ == TYPE_SUB2 {
            if storage == STORAGE_IN_HEAP && visited.insert((data_start, data_end)) {
                let found = find_camera_settings_flash(
                    buf,
                    data_start,
                    data_end,
                    depth + 1,
                    visited,
                    budget,
                );
                if found.is_some() {
                    return found;
                }
            }
        } else if id == TAG_CAMERA_SETTINGS && typ == TYPE_SHORT {
            let byte_off = FLASH_BITS_INDEX * 2;
            if data_len >= byte_off + 2 {
                return le_u16(buf, data_start + byte_off);
            }
        }
    }
    None
}

fn le_u16(buf: &[u8], at: usize) -> Option<u16> {
    let bytes = buf.get(at..at.checked_add(2)?)?;
    Some(u16::from_le_bytes([bytes[0], bytes[1]]))
}

fn le_u32(buf: &[u8], at: usize) -> Option<u32> {
    let bytes = buf.get(at..at.checked_add(4)?)?;
    Some(u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn heap(values: &[u8], entries: &[(u16, u32, u32)]) -> Vec<u8> {
        let mut out = values.to_vec();
        out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
        for &(tag, len, off) in entries {
            out.extend_from_slice(&tag.to_le_bytes());
            out.extend_from_slice(&len.to_le_bytes());
            out.extend_from_slice(&off.to_le_bytes());
        }
        out.extend_from_slice(&(values.len() as u32).to_le_bytes());
        out
    }

    fn crw(root_heap: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(b"II");
        out.extend_from_slice(&26u32.to_le_bytes());
        out.extend_from_slice(CIFF_MAGIC);
        out.resize(26, 0);
        out.extend_from_slice(root_heap);
        out
    }

    fn camera_settings(flash_bits: u16) -> Vec<u8> {
        let mut shorts = [0u16; 32];
        shorts[FLASH_BITS_INDEX] = flash_bits;
        shorts.iter().flat_map(|s| s.to_le_bytes()).collect()
    }

    fn nested_crw(flash_bits: u16) -> Vec<u8> {
        let cs = camera_settings(flash_bits);
        let exif = heap(&cs, &[(TAG_CAMERA_SETTINGS, cs.len() as u32, 0)]);
        let props = heap(&exif, &[(0x300b, exif.len() as u32, 0)]);
        let root = heap(&props, &[(0x300a, props.len() as u32, 0)]);
        crw(&root)
    }

    #[test]
    fn reads_flash_bits_from_nested_ciff() {
        assert!(!flash_fired(&nested_crw(0x0000)));
        assert!(flash_fired(&nested_crw(0x2008))); // built-in E-TTL
        assert!(flash_fired(&nested_crw(0x2088))); // built-in E-TTL + 2nd curtain
        assert!(flash_fired(&nested_crw(0x4001))); // external manual
    }

    #[test]
    fn rejects_non_ciff_short_and_cyclic_inputs() {
        assert!(!flash_fired(&[]));
        assert!(!flash_fired(b"II*\0\x08\0\0\0\0\0\0\0\0\0"));
        assert!(!flash_fired(&crw(&[])));

        // Self-referencing sub-heap must terminate cleanly.
        let len = (2 + 10 + 4) as u32;
        let cyclic = heap(&[], &[(0x300a, len, 0)]);
        assert!(!flash_fired(&crw(&cyclic)));

        // Truncated CameraSettings tag (fewer than 30 shorts).
        let short_cs = vec![1u8; 20];
        let root = heap(
            &short_cs,
            &[(TAG_CAMERA_SETTINGS, short_cs.len() as u32, 0)],
        );
        assert!(!flash_fired(&crw(&root)));

        // Wrong type (BYTE instead of SHORT) is ignored.
        let bytes = camera_settings(1);
        let root = heap(&bytes, &[(0x002d, bytes.len() as u32, 0)]);
        assert!(!flash_fired(&crw(&root)));
    }
}
