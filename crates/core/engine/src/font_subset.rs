//! Pure-Rust deterministic TrueType (`glyf`/`loca`) font subsetter.
//!
//! Compactly remaps retained glyph IDs (`.notdef` = 0, retained glyphs = `1..=N` in ascending
//! original GID order) so `loca`, `hmtx`, and `glyf` only cover used glyphs (and transitive
//! composite components). Replaces bloated `post` v2 glyph-name tables with format 3.0, trims
//! `name` to essential identification records, emits a minimal valid format 4 `cmap`, normalizes
//! `head` timestamps, and sorts SFNT tables canonically.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use sha2::{Digest, Sha256};

use crate::fonts::FontFaceData;

/// Deterministically subsetted TrueType font binary, its ISO 32000-1 §9.6.4 prefix tag,
/// and the dense `old_gid -> new_gid` mapping used to emit PDF `/W`, `/ToUnicode`, and text runs.
#[derive(Debug, Clone, Eq, PartialEq)]
pub struct SubsetFont {
    pub bytes: Vec<u8>,
    pub subset_tag: String,
    pub gid_map: BTreeMap<u16, u16>,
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

/// Produces a deterministic, compactly remapped TrueType subset containing `.notdef` (GID 0),
/// `used_gids`, and any transitively referenced composite component glyphs.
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
    let hhea = *source_tables.get(b"hhea")?;
    let hmtx = *source_tables.get(b"hmtx")?;
    let loca = *source_tables.get(b"loca")?;
    let glyf = *source_tables.get(b"glyf")?;

    if head.len() < 54 || maxp.len() < 6 || hhea.len() < 36 {
        return None;
    }

    let num_glyphs = usize::from(read_u16_be(maxp, 4)?);
    if num_glyphs == 0 {
        return None;
    }
    let orig_num_hmetrics = usize::from(read_u16_be(hhea, 34)?);
    if orig_num_hmetrics == 0 || orig_num_hmetrics > num_glyphs {
        return None;
    }
    let min_hmtx_len = orig_num_hmetrics
        .checked_mul(4)?
        .checked_add((num_glyphs - orig_num_hmetrics).checked_mul(2)?)?;
    if hmtx.len() < min_hmtx_len {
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

    // Build deterministic dense GID remapping (0 stays 0, ascending original GID order).
    let mut gid_map: BTreeMap<u16, u16> = BTreeMap::new();
    let mut ordered_old_gids: Vec<u16> = Vec::with_capacity(retained.len());
    for (new_idx, &old_gid) in retained.iter().enumerate() {
        let new_gid = u16::try_from(new_idx).ok()?;
        gid_map.insert(old_gid, new_gid);
        ordered_old_gids.push(old_gid);
    }
    let new_num_glyphs = ordered_old_gids.len();
    let new_num_glyphs_u16 = u16::try_from(new_num_glyphs).ok()?;

    // Rebuild compact `glyf` (rewriting composite component GIDs) and collect byte offsets.
    let mut new_glyf = Vec::new();
    let mut new_offsets: Vec<usize> = Vec::with_capacity(new_num_glyphs + 1);
    for &old_gid in &ordered_old_gids {
        new_offsets.push(new_glyf.len());
        let idx = usize::from(old_gid);
        let start = offsets[idx];
        let end = offsets[idx + 1];
        if end > start {
            let mut glyph = glyf[start..end].to_vec();
            if glyph.len() >= 10 && read_i16_be(&glyph, 0)? < 0 {
                let mut cursor = 10usize;
                loop {
                    if cursor + 4 > glyph.len() {
                        break;
                    }
                    let flags = read_u16_be(&glyph, cursor)?;
                    let comp_gid = read_u16_be(&glyph, cursor + 2)?;
                    let mapped = gid_map.get(&comp_gid).copied().unwrap_or(0);
                    glyph[cursor + 2..cursor + 4].copy_from_slice(&mapped.to_be_bytes());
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
            new_glyf.extend_from_slice(&glyph);
            // 2-byte alignment satisfies short (16-bit) `loca` offsets and saves padding bytes.
            if !new_glyf.len().is_multiple_of(2) {
                new_glyf.push(0);
            }
        }
    }
    new_offsets.push(new_glyf.len());

    // Emit short 16-bit `loca` (indexToLocFormat = 0) when possible, otherwise 32-bit.
    let use_short_loca =
        new_glyf.len() <= 0x1FFFE && new_offsets.iter().all(|off| off.is_multiple_of(2));
    let new_loca_format: i16 = if use_short_loca { 0 } else { 1 };
    let new_loca = if use_short_loca {
        let mut buf = Vec::with_capacity(new_offsets.len() * 2);
        for off in &new_offsets {
            let half = u16::try_from(*off / 2).ok()?;
            buf.extend_from_slice(&half.to_be_bytes());
        }
        buf
    } else {
        let mut buf = Vec::with_capacity(new_offsets.len() * 4);
        for off in &new_offsets {
            let full = u32::try_from(*off).ok()?;
            buf.extend_from_slice(&full.to_be_bytes());
        }
        buf
    };

    // Rebuild compact `hmtx` with one full (advanceWidth, lsb) record per retained glyph.
    let last_advance = read_u16_be(hmtx, (orig_num_hmetrics - 1) * 4)?;
    let mut new_hmtx = Vec::with_capacity(new_num_glyphs * 4);
    for &old_gid in &ordered_old_gids {
        let idx = usize::from(old_gid);
        let (advance, lsb) = if idx < orig_num_hmetrics {
            let adv = read_u16_be(hmtx, idx * 4)?;
            let lsb = read_i16_be(hmtx, idx * 4 + 2)?;
            (adv, lsb)
        } else {
            let lsb_off = orig_num_hmetrics * 4 + (idx - orig_num_hmetrics) * 2;
            let lsb = read_i16_be(hmtx, lsb_off)?;
            (last_advance, lsb)
        };
        new_hmtx.extend_from_slice(&advance.to_be_bytes());
        new_hmtx.extend_from_slice(&lsb.to_be_bytes());
    }

    // Update `maxp.numGlyphs` and `hhea.numberOfHMetrics`.
    let mut new_maxp = maxp.to_vec();
    new_maxp[4..6].copy_from_slice(&new_num_glyphs_u16.to_be_bytes());

    let mut new_hhea = hhea.to_vec();
    new_hhea[34..36].copy_from_slice(&new_num_glyphs_u16.to_be_bytes());

    // Normalize `head` table (clear volatile timestamps and checkSumAdjustment; set loca format).
    let mut new_head = head.to_vec();
    new_head[8..12].fill(0); // checkSumAdjustment
    new_head[20..28].fill(0); // created
    new_head[28..36].fill(0); // modified
    new_head[50..52].copy_from_slice(&new_loca_format.to_be_bytes());

    // Emit format 3.0 `post` table (32 bytes, strips all glyph name strings).
    let new_post = build_post_v3(source_tables.get(b"post").copied());

    // Trim `name` table to essential font identification records (IDs 1, 2, 4, 6).
    let new_name = source_tables.get(b"name").and_then(|t| trim_name_table(t));

    // Emit minimal valid format 4 `cmap` stub (PDF Identity-H uses `/ToUnicode`).
    let new_cmap = build_minimal_cmap();

    // Collect canonical tables in strict ascending tag order via BTreeMap.
    let mut out_tables: BTreeMap<[u8; 4], Vec<u8>> = BTreeMap::new();
    for tag in CANONICAL_TABLES {
        match tag {
            b"head" => {
                out_tables.insert(*tag, new_head.clone());
            }
            b"hhea" => {
                out_tables.insert(*tag, new_hhea.clone());
            }
            b"hmtx" => {
                out_tables.insert(*tag, new_hmtx.clone());
            }
            b"maxp" => {
                out_tables.insert(*tag, new_maxp.clone());
            }
            b"loca" => {
                out_tables.insert(*tag, new_loca.clone());
            }
            b"glyf" => {
                out_tables.insert(*tag, new_glyf.clone());
            }
            b"post" => {
                out_tables.insert(*tag, new_post.clone());
            }
            b"cmap" => {
                out_tables.insert(*tag, new_cmap.clone());
            }
            b"name" => {
                if let Some(ref trimmed) = new_name {
                    out_tables.insert(*tag, trimmed.clone());
                }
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
    Some(SubsetFont {
        bytes,
        subset_tag,
        gid_map,
    })
}

fn build_post_v3(source_post: Option<&[u8]>) -> Vec<u8> {
    let mut out = vec![0u8; 32];
    out[0..4].copy_from_slice(&0x0003_0000u32.to_be_bytes()); // format 3.0
    if let Some(src) = source_post
        && src.len() >= 16
    {
        // Copy italicAngle (4..8), underlinePosition (8..10), underlineThickness (10..12),
        // and isFixedPitch (12..16).
        out[4..16].copy_from_slice(&src[4..16]);
    }
    out
}

fn trim_name_table(name: &[u8]) -> Option<Vec<u8>> {
    if name.len() < 6 {
        return None;
    }
    let count = usize::from(read_u16_be(name, 2)?);
    let string_offset = usize::from(read_u16_be(name, 4)?);
    let records_end = 6usize.checked_add(count.checked_mul(12)?)?;
    if records_end > name.len() || string_offset > name.len() {
        return None;
    }

    // Keep at most one record per essential nameID (1=family, 2=subfamily, 4=full, 6=PostScript),
    // preferring Windows Unicode BMP (platform 3, encoding 1, US English 0x0409).
    const ESSENTIAL_IDS: &[u16] = &[1, 2, 4, 6];
    let mut chosen: BTreeMap<u16, (u16, u16, u16, &[u8])> = BTreeMap::new();
    for i in 0..count {
        let base = 6 + i * 12;
        let platform_id = read_u16_be(name, base)?;
        let encoding_id = read_u16_be(name, base + 2)?;
        let language_id = read_u16_be(name, base + 4)?;
        let name_id = read_u16_be(name, base + 6)?;
        let length = usize::from(read_u16_be(name, base + 8)?);
        let offset = usize::from(read_u16_be(name, base + 10)?);
        if !ESSENTIAL_IDS.contains(&name_id) {
            continue;
        }
        let start = string_offset.checked_add(offset)?;
        let end = start.checked_add(length)?;
        if end > name.len() {
            continue;
        }
        let is_win_en = platform_id == 3 && encoding_id == 1 && language_id == 0x0409;
        let is_mac_en = platform_id == 1 && encoding_id == 0 && language_id == 0;
        if is_win_en {
            chosen.insert(
                name_id,
                (platform_id, encoding_id, language_id, &name[start..end]),
            );
        } else if is_mac_en && !chosen.contains_key(&name_id) {
            chosen.insert(
                name_id,
                (platform_id, encoding_id, language_id, &name[start..end]),
            );
        }
    }

    if chosen.is_empty() {
        return None;
    }

    let new_count = u16::try_from(chosen.len()).ok()?;
    let new_string_offset = 6 + chosen.len() * 12;
    let new_string_offset_u16 = u16::try_from(new_string_offset).ok()?;

    let mut header = Vec::with_capacity(new_string_offset);
    header.extend_from_slice(&0u16.to_be_bytes()); // format 0
    header.extend_from_slice(&new_count.to_be_bytes());
    header.extend_from_slice(&new_string_offset_u16.to_be_bytes());

    let mut strings = Vec::new();
    for (&name_id, &(platform_id, encoding_id, language_id, slice)) in &chosen {
        let len_u16 = u16::try_from(slice.len()).ok()?;
        let off_u16 = u16::try_from(strings.len()).ok()?;
        header.extend_from_slice(&platform_id.to_be_bytes());
        header.extend_from_slice(&encoding_id.to_be_bytes());
        header.extend_from_slice(&language_id.to_be_bytes());
        header.extend_from_slice(&name_id.to_be_bytes());
        header.extend_from_slice(&len_u16.to_be_bytes());
        header.extend_from_slice(&off_u16.to_be_bytes());
        strings.extend_from_slice(slice);
    }

    header.extend_from_slice(&strings);
    Some(header)
}

fn build_minimal_cmap() -> Vec<u8> {
    // cmap header (4 bytes) + 1 encoding record (8 bytes) + format 4 subtable (24 bytes) = 36 bytes.
    let mut out = Vec::with_capacity(36);
    // cmap header: version=0, numTables=1
    out.extend_from_slice(&0u16.to_be_bytes());
    out.extend_from_slice(&1u16.to_be_bytes());
    // EncodingRecord: platformID=3 (Windows), encodingID=1 (Unicode BMP), offset=12
    out.extend_from_slice(&3u16.to_be_bytes());
    out.extend_from_slice(&1u16.to_be_bytes());
    out.extend_from_slice(&12u32.to_be_bytes());
    // Format 4 subtable with 1 sentinel segment (0xFFFF..=0xFFFF -> gid 0)
    out.extend_from_slice(&4u16.to_be_bytes()); // format
    out.extend_from_slice(&24u16.to_be_bytes()); // length
    out.extend_from_slice(&0u16.to_be_bytes()); // language
    out.extend_from_slice(&2u16.to_be_bytes()); // segCountX2 = 1 * 2
    out.extend_from_slice(&2u16.to_be_bytes()); // searchRange = 2 * 2^floor(log2(1))
    out.extend_from_slice(&0u16.to_be_bytes()); // entrySelector = floor(log2(1))
    out.extend_from_slice(&0u16.to_be_bytes()); // rangeShift = segCountX2 - searchRange
    out.extend_from_slice(&0xFFFFu16.to_be_bytes()); // endCode[0]
    out.extend_from_slice(&0u16.to_be_bytes()); // reservedPad
    out.extend_from_slice(&0xFFFFu16.to_be_bytes()); // startCode[0]
    out.extend_from_slice(&1i16.to_be_bytes()); // idDelta[0] (0xFFFF + 1 = 0 mod 65536)
    out.extend_from_slice(&0u16.to_be_bytes()); // idRangeOffset[0]
    out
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
