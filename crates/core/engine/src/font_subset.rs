//! Pure-Rust deterministic TrueType (`glyf`/`loca`) font subsetter.
//!
//! Preserves original glyph IDs (zeroing unused `glyf` entries with a canonical
//! 32-bit `loca` table) so PDF `Identity-H`, `/W`, and `/ToUnicode` tables remain
//! exact, while normalizing `head` timestamps and sorting SFNT tables canonically.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use sha2::{Digest, Sha256};

use crate::fonts::FontFaceData;

/// Deterministically subsetted TrueType font binary and its ISO 32000-1 §9.6.4 prefix tag.
#[derive(Debug, Clone, Eq, PartialEq)]
pub struct SubsetFont {
    pub bytes: Vec<u8>,
    pub subset_tag: String,
}

const CANONICAL_TABLES: &[[u8; 4]] = &[
    *b"OS/2", *b"cmap", *b"cvt ", *b"fpgm", *b"glyf", *b"head", *b"hhea", *b"hmtx", *b"loca",
    *b"maxp", *b"name", *b"post", *b"prep",
];

// Composite glyph flags (OpenType `glyf` specification).
const ARG_1_AND_2_ARE_WORDS: u16 = 0x0001;
const WE_HAVE_A_SCALE: u16 = 0x0008;
const MORE_COMPONENTS: u16 = 0x0020;
const WE_HAVE_AN_X_AND_Y_SCALE: u16 = 0x0040;
const WE_HAVE_A_TWO_BY_TWO: u16 = 0x0080;

/// Produces a deterministic TrueType subset containing `.notdef` (GID 0), `used_gids`,
/// and any transitively referenced composite component glyphs.
///
/// Returns `None` for non-TrueType (e.g. CFF/OTF) or malformed font binaries so callers
/// can fall back to embedding the full face safely.
pub fn subset_truetype_deterministic(
    face: &FontFaceData,
    used_gids: &BTreeSet<u16>,
) -> Option<SubsetFont> {
    let data = face.bytes.as_slice();
    if data.len() < 12 {
        return None;
    }

    let sfnt_version = &data[0..4];
    if sfnt_version != [0x00, 0x01, 0x00, 0x00] && sfnt_version != b"true" {
        return None;
    }

    let num_tables = usize::from(read_u16_be(data, 4)?);
    if num_tables < 4 {
        return None;
    }
    let dir_end = 12usize.checked_add(num_tables.checked_mul(16)?)?;
    if dir_end > data.len() {
        return None;
    }

    let mut source_tables: BTreeMap<[u8; 4], &[u8]> = BTreeMap::new();
    for i in 0..num_tables {
        let entry = 12 + i * 16;
        let tag: [u8; 4] = data[entry..entry + 4].try_into().ok()?;
        let offset = read_u32_be(data, entry + 8)? as usize;
        let length = read_u32_be(data, entry + 12)? as usize;
        let end = offset.checked_add(length)?;
        if end > data.len() {
            return None;
        }
        source_tables.insert(tag, &data[offset..end]);
    }

    let head = *source_tables.get(b"head")?;
    let maxp = *source_tables.get(b"maxp")?;
    let loca = *source_tables.get(b"loca")?;
    let glyf = *source_tables.get(b"glyf")?;

    if head.len() < 54 || maxp.len() < 6 {
        return None;
    }

    let num_glyphs = usize::from(read_u16_be(maxp, 4)?);
    if num_glyphs == 0 {
        return None;
    }
    let index_to_loc_format = read_i16_be(head, 50)?;
    let offsets = parse_loca(loca, num_glyphs, index_to_loc_format, glyf.len())?;

    // Compute transitive closure of composite glyphs starting from {.notdef} U used_gids.
    let mut retained: BTreeSet<u16> = BTreeSet::new();
    let mut queue: VecDeque<u16> = VecDeque::new();
    retained.insert(0);
    queue.push_back(0);
    for &gid in used_gids {
        if usize::from(gid) < num_glyphs && retained.insert(gid) {
            queue.push_back(gid);
        }
    }

    let mut iterations = 0usize;
    let max_iterations = num_glyphs.saturating_mul(8).max(16);
    while let Some(gid) = queue.pop_front() {
        iterations += 1;
        if iterations > max_iterations {
            return None;
        }
        let idx = usize::from(gid);
        let start = offsets[idx];
        let end = offsets[idx + 1];
        if end <= start {
            continue;
        }
        let glyph = &glyf[start..end];
        if glyph.len() < 10 {
            continue;
        }
        let num_contours = read_i16_be(glyph, 0)?;
        if num_contours >= 0 {
            continue;
        }
        // Composite glyph: walk component records starting after the 10-byte header.
        let mut cursor = 10usize;
        loop {
            if cursor + 4 > glyph.len() {
                break;
            }
            let flags = read_u16_be(glyph, cursor)?;
            let comp_gid = read_u16_be(glyph, cursor + 2)?;
            if usize::from(comp_gid) < num_glyphs && retained.insert(comp_gid) {
                queue.push_back(comp_gid);
            }
            cursor += 4;
            cursor += if flags & ARG_1_AND_2_ARE_WORDS != 0 {
                4
            } else {
                2
            };
            if flags & WE_HAVE_A_SCALE != 0 {
                cursor += 2;
            } else if flags & WE_HAVE_AN_X_AND_Y_SCALE != 0 {
                cursor += 4;
            } else if flags & WE_HAVE_A_TWO_BY_TWO != 0 {
                cursor += 8;
            }
            if flags & MORE_COMPONENTS == 0 {
                break;
            }
        }
    }

    // Rebuild `glyf` and canonical 32-bit `loca` (indexToLocFormat = 1).
    let mut new_glyf = Vec::new();
    let mut new_loca = Vec::with_capacity((num_glyphs + 1) * 4);
    for gid in 0..num_glyphs {
        let cur = u32::try_from(new_glyf.len()).ok()?;
        new_loca.extend_from_slice(&cur.to_be_bytes());
        if retained.contains(&(gid as u16)) {
            let start = offsets[gid];
            let end = offsets[gid + 1];
            if end > start {
                new_glyf.extend_from_slice(&glyf[start..end]);
                while !new_glyf.len().is_multiple_of(4) {
                    new_glyf.push(0);
                }
            }
        }
    }
    let final_off = u32::try_from(new_glyf.len()).ok()?;
    new_loca.extend_from_slice(&final_off.to_be_bytes());

    // Normalize `head` table (clear volatile timestamps and checkSumAdjustment; set loca format 1).
    let mut new_head = head.to_vec();
    new_head[8..12].fill(0); // checkSumAdjustment
    new_head[20..28].fill(0); // created
    new_head[28..36].fill(0); // modified
    new_head[50..52].copy_from_slice(&1i16.to_be_bytes()); // indexToLocFormat = long (32-bit)

    // Collect canonical tables in strict ascending tag order via BTreeMap.
    let mut out_tables: BTreeMap<[u8; 4], Vec<u8>> = BTreeMap::new();
    for tag in CANONICAL_TABLES {
        match tag {
            b"head" => {
                out_tables.insert(*tag, new_head.clone());
            }
            b"loca" => {
                out_tables.insert(*tag, new_loca.clone());
            }
            b"glyf" => {
                out_tables.insert(*tag, new_glyf.clone());
            }
            other => {
                if let Some(&slice) = source_tables.get(other) {
                    out_tables.insert(*tag, slice.to_vec());
                }
            }
        }
    }

    let bytes = assemble_sfnt(&out_tables)?;
    let subset_tag = compute_subset_tag(data, &retained);
    Some(SubsetFont { bytes, subset_tag })
}

fn parse_loca(
    loca: &[u8],
    num_glyphs: usize,
    index_to_loc_format: i16,
    glyf_len: usize,
) -> Option<Vec<usize>> {
    let count = num_glyphs.checked_add(1)?;
    let mut offsets = Vec::with_capacity(count);
    match index_to_loc_format {
        0 => {
            if loca.len() < count.checked_mul(2)? {
                return None;
            }
            for i in 0..count {
                let val = (read_u16_be(loca, i * 2)? as usize) * 2;
                if val > glyf_len {
                    return None;
                }
                offsets.push(val);
            }
        }
        1 => {
            if loca.len() < count.checked_mul(4)? {
                return None;
            }
            for i in 0..count {
                let val = read_u32_be(loca, i * 4)? as usize;
                if val > glyf_len {
                    return None;
                }
                offsets.push(val);
            }
        }
        _ => return None,
    }
    // Verify non-decreasing offsets.
    for pair in offsets.windows(2) {
        if pair[1] < pair[0] {
            return None;
        }
    }
    Some(offsets)
}

fn assemble_sfnt(tables: &BTreeMap<[u8; 4], Vec<u8>>) -> Option<Vec<u8>> {
    let num_tables = tables.len();
    let num_tables_u16 = u16::try_from(num_tables).ok()?;
    let mut entry_selector = 0u16;
    let mut max_pow2 = 1u16;
    while max_pow2.saturating_mul(2) <= num_tables_u16 {
        max_pow2 *= 2;
        entry_selector += 1;
    }
    let search_range = max_pow2 * 16;
    let range_shift = num_tables_u16
        .saturating_mul(16)
        .saturating_sub(search_range);

    let dir_size = 12usize.checked_add(num_tables.checked_mul(16)?)?;
    let mut out = Vec::with_capacity(dir_size);
    out.extend_from_slice(&[0x00, 0x01, 0x00, 0x00]); // TrueType sfntVersion
    out.extend_from_slice(&num_tables_u16.to_be_bytes());
    out.extend_from_slice(&search_range.to_be_bytes());
    out.extend_from_slice(&entry_selector.to_be_bytes());
    out.extend_from_slice(&range_shift.to_be_bytes());

    // Reserve directory entries; fill offsets/checksums as tables are appended.
    let mut head_table_offset = None;
    let mut table_meta: Vec<([u8; 4], u32, u32, u32)> = Vec::with_capacity(num_tables);
    let mut body = Vec::new();
    for (&tag, content) in tables {
        let offset_usize = dir_size.checked_add(body.len())?;
        let offset = u32::try_from(offset_usize).ok()?;
        let length = u32::try_from(content.len()).ok()?;
        let checksum = table_checksum(content);
        if &tag == b"head" {
            head_table_offset = Some(offset_usize);
        }
        table_meta.push((tag, checksum, offset, length));
        body.extend_from_slice(content);
        while !body.len().is_multiple_of(4) {
            body.push(0);
        }
    }

    for (tag, checksum, offset, length) in table_meta {
        out.extend_from_slice(&tag);
        out.extend_from_slice(&checksum.to_be_bytes());
        out.extend_from_slice(&offset.to_be_bytes());
        out.extend_from_slice(&length.to_be_bytes());
    }
    out.extend_from_slice(&body);

    // Patch `head.checkSumAdjustment` = 0xB1B0AFBA - sum(entire font as u32 BE).
    if let Some(head_off) = head_table_offset
        && head_off + 12 <= out.len()
    {
        let total_sum = table_checksum(&out);
        let adjustment = 0xB1B0_AFBAu32.wrapping_sub(total_sum);
        out[head_off + 8..head_off + 12].copy_from_slice(&adjustment.to_be_bytes());
    }

    Some(out)
}

fn table_checksum(bytes: &[u8]) -> u32 {
    let mut sum = 0u32;
    let mut chunks = bytes.chunks_exact(4);
    for chunk in chunks.by_ref() {
        sum = sum.wrapping_add(u32::from_be_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]));
    }
    let rem = chunks.remainder();
    if !rem.is_empty() {
        let mut last = [0u8; 4];
        last[..rem.len()].copy_from_slice(rem);
        sum = sum.wrapping_add(u32::from_be_bytes(last));
    }
    sum
}

fn compute_subset_tag(font_bytes: &[u8], retained: &BTreeSet<u16>) -> String {
    let mut hasher = Sha256::new();
    hasher.update((font_bytes.len() as u64).to_be_bytes());
    hasher.update(font_bytes);
    for &gid in retained {
        hasher.update(gid.to_be_bytes());
    }
    let digest = hasher.finalize();
    let mut tag = String::with_capacity(6);
    for &b in &digest[..6] {
        tag.push((b'A' + (b % 26)) as char);
    }
    tag
}

fn read_u16_be(bytes: &[u8], offset: usize) -> Option<u16> {
    let slice = bytes.get(offset..offset + 2)?;
    Some(u16::from_be_bytes([slice[0], slice[1]]))
}

fn read_i16_be(bytes: &[u8], offset: usize) -> Option<i16> {
    let slice = bytes.get(offset..offset + 2)?;
    Some(i16::from_be_bytes([slice[0], slice[1]]))
}

fn read_u32_be(bytes: &[u8], offset: usize) -> Option<u32> {
    let slice = bytes.get(offset..offset + 4)?;
    Some(u32::from_be_bytes([slice[0], slice[1], slice[2], slice[3]]))
}
