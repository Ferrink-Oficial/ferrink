//! ISO 32000 structural validation for emitted PDF bytes (M7, first slice).
//!
//! This module parses PDF file structure — indirect objects, classic
//! cross-reference tables and streams, object streams, and incremental
//! `/Prev` chains — and reports structural findings with stable codes.
//! A passing report means no *error-severity* findings were detected by the
//! checks implemented here; it is not proof of full ISO 32000 conformance,
//! PDF/A or PDF/UA conformance, or correctness of content-stream operators
//! and layout semantics. Independent validators and readers remain required
//! (see `docs/en/iso32000-conformance.md`).

use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::Read;

use flate2::read::ZlibDecoder;
use serde::{Deserialize, Serialize};

const MAX_FINDINGS: usize = 1_000;
const MAX_OBJECTS: usize = 2_000_000;
const MAX_DECODED_STREAM_BYTES: usize = 128 * 1024 * 1024;
const MAX_PARSE_DEPTH: usize = 400;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum StructureSeverity {
    Error,
    Warning,
}

/// One structural finding. `code` is a stable machine-readable identifier;
/// `clause` names the ISO 32000 area the check belongs to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StructureFinding {
    pub severity: StructureSeverity,
    pub code: String,
    pub clause: String,
    pub object: Option<u32>,
    pub message: String,
}

/// Result of [`validate_pdf_iso32000`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Iso32000Report {
    /// True when no error-severity findings were produced.
    pub valid: bool,
    pub pdf_version: Option<String>,
    pub byte_len: usize,
    pub object_count: usize,
    pub stream_count: usize,
    pub page_count: Option<usize>,
    pub findings: Vec<StructureFinding>,
}

#[derive(Debug, Clone, PartialEq)]
enum PdfObject {
    Null,
    Bool(bool),
    Int(i64),
    Real(f64),
    Name(String),
    Str(Vec<u8>),
    Array(Vec<PdfObject>),
    Dict(Vec<(String, PdfObject)>),
    Ref(u32, u16),
}

#[derive(Debug, Clone)]
struct IndirectObject {
    id: u32,
    value: PdfObject,
    /// Byte range of the raw (still filtered) stream data, when present.
    stream_range: Option<(usize, usize)>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum XrefEntry {
    Normal { offset: usize, generation: u16 },
    Compressed { object_stream: u32, index: usize },
}

struct Document<'a> {
    bytes: &'a [u8],
    objects: BTreeMap<(u32, u16), IndirectObject>,
    trailers: Vec<PdfObject>,
    findings: Vec<StructureFinding>,
}

impl<'a> Document<'a> {
    fn error(&mut self, code: &str, clause: &str, object: Option<u32>, message: String) {
        self.push(StructureSeverity::Error, code, clause, object, message);
    }

    fn warning(&mut self, code: &str, clause: &str, object: Option<u32>, message: String) {
        self.push(StructureSeverity::Warning, code, clause, object, message);
    }

    fn push(
        &mut self,
        severity: StructureSeverity,
        code: &str,
        clause: &str,
        object: Option<u32>,
        message: String,
    ) {
        if self.findings.len() >= MAX_FINDINGS {
            return;
        }
        self.findings.push(StructureFinding {
            severity,
            code: code.to_string(),
            clause: clause.to_string(),
            object,
            message,
        });
    }

    fn resolve<'b>(&'b self, mut obj: &'b PdfObject) -> &'b PdfObject {
        let mut seen: HashSet<(u32, u16)> = HashSet::new();
        for _ in 0..16 {
            match obj {
                PdfObject::Ref(id, generation) => {
                    if !seen.insert((*id, *generation)) {
                        return obj;
                    }
                    match self.objects.get(&(*id, *generation)) {
                        Some(target) => obj = &target.value,
                        None => return obj,
                    }
                }
                _ => return obj,
            }
        }
        obj
    }

    fn dict_get<'b>(&'b self, obj: &'b PdfObject, key: &str) -> Option<&'b PdfObject> {
        match self.resolve(obj) {
            PdfObject::Dict(entries) => entries
                .iter()
                .find(|(name, _)| name == key)
                .map(|(_, value)| value),
            _ => None,
        }
    }

    fn get_int(&self, obj: &PdfObject, key: &str) -> Option<i64> {
        self.dict_get(obj, key).and_then(|v| match self.resolve(v) {
            PdfObject::Int(v) => Some(*v),
            _ => None,
        })
    }

    fn get_name(&self, obj: &PdfObject, key: &str) -> Option<String> {
        self.dict_get(obj, key).and_then(|v| match self.resolve(v) {
            PdfObject::Name(v) => Some(v.clone()),
            _ => None,
        })
    }

    fn stream_bytes(&self, object: &IndirectObject) -> Option<&'a [u8]> {
        let (start, end) = object.stream_range?;
        // /Length is authoritative: slice exactly that many bytes when it
        // resolves to an integer inside the raw range.
        if let Some(declared) = self.get_int(&object.value, "Length")
            && declared >= 0
            && let Ok(declared) = usize::try_from(declared)
            && start + declared <= end
        {
            return Some(&self.bytes[start..start + declared]);
        }
        Some(&self.bytes[start..end])
    }

    /// Decode a stream object's data through its `/Filter` chain.
    /// Returns `None` when the object has no stream data.
    fn decode_stream(&self, object: &IndirectObject) -> Option<Result<Vec<u8>, String>> {
        let raw = self.stream_bytes(object)?;
        let filters = filter_names(self, &object.value);
        let parms_list = decode_parms_list(self, &object.value);
        let mut data = raw.to_vec();
        for (idx, filter) in filters.iter().enumerate() {
            let parms = decode_parms(self, &parms_list.get(idx).cloned().unwrap_or(None));
            match apply_filter(&data, filter, parms) {
                Ok(decoded) => data = decoded,
                Err(err) => return Some(Err(err)),
            }
        }
        Some(Ok(data))
    }
}

fn filter_names(doc: &Document<'_>, dict_obj: &PdfObject) -> Vec<String> {
    match doc.dict_get(dict_obj, "Filter") {
        Some(value) => match doc.resolve(value) {
            PdfObject::Name(name) => vec![name.clone()],
            PdfObject::Array(items) => items
                .iter()
                .filter_map(|item| match doc.resolve(item) {
                    PdfObject::Name(name) => Some(name.clone()),
                    _ => None,
                })
                .collect(),
            _ => Vec::new(),
        },
        None => Vec::new(),
    }
}

fn decode_parms_list(doc: &Document<'_>, dict_obj: &PdfObject) -> Vec<Option<PdfObject>> {
    match doc
        .dict_get(dict_obj, "DecodeParms")
        .or_else(|| doc.dict_get(dict_obj, "DP"))
    {
        Some(value) => match doc.resolve(value) {
            PdfObject::Dict(_) => vec![Some(value.clone())],
            PdfObject::Array(items) => items.iter().map(|item| Some(item.clone())).collect(),
            PdfObject::Null => vec![None],
            _ => vec![None],
        },
        None => Vec::new(),
    }
}

#[derive(Clone, Copy, Default)]
struct DecodeParms {
    predictor: i64,
    colors: i64,
    bits_per_component: i64,
    columns: i64,
}

fn decode_parms(doc: &Document<'_>, parms: &Option<PdfObject>) -> DecodeParms {
    let mut out = DecodeParms {
        predictor: 1,
        colors: 1,
        bits_per_component: 8,
        columns: 1,
    };
    let Some(parms) = parms else { return out };
    if let Some(v) = doc.get_int(parms, "Predictor") {
        out.predictor = v;
    }
    if let Some(v) = doc.get_int(parms, "Colors") {
        out.colors = v;
    }
    if let Some(v) = doc.get_int(parms, "BitsPerComponent") {
        out.bits_per_component = v;
    }
    if let Some(v) = doc.get_int(parms, "Columns") {
        out.columns = v;
    }
    out
}

fn apply_filter(data: &[u8], filter: &str, parms: DecodeParms) -> Result<Vec<u8>, String> {
    let out = match filter {
        "FlateDecode" | "Fl" => {
            let inflated = inflate_limited(data)?;
            apply_predictor(&inflated, parms, None)
        }
        "ASCIIHexDecode" | "AHx" => ascii_hex_decode(data),
        "ASCII85Decode" | "A85" => ascii85_decode(data),
        "RunLengthDecode" | "RL" => run_length_decode(data),
        _ => Err(format!("unsupported filter {filter}")),
    }?;
    // The bound applies to the cumulative output of the whole filter
    // chain, not only to inflation: a later RunLength stage must not be
    // able to amplify a bounded inflated stream without limit.
    if out.len() > MAX_DECODED_STREAM_BYTES {
        return Err("decoded stream exceeds size limit".to_string());
    }
    Ok(out)
}

fn inflate_limited(data: &[u8]) -> Result<Vec<u8>, String> {
    let mut decoder = ZlibDecoder::new(data);
    let mut out = Vec::new();
    let mut buf = [0u8; 8192];
    loop {
        let read = decoder
            .read(&mut buf)
            .map_err(|e| format!("FlateDecode failed: {e}"))?;
        if read == 0 {
            break;
        }
        if out.len() + read > MAX_DECODED_STREAM_BYTES {
            return Err("decoded stream exceeds size limit".to_string());
        }
        out.extend_from_slice(&buf[..read]);
    }
    Ok(out)
}

fn apply_predictor(
    data: &[u8],
    parms: DecodeParms,
    row_len_override: Option<usize>,
) -> Result<Vec<u8>, String> {
    if parms.predictor == 1 {
        return Ok(data.to_vec());
    }
    if data.is_empty() {
        return Ok(Vec::new());
    }
    let colors = usize::try_from(parms.colors.max(1)).unwrap_or(1);
    let bpc = usize::try_from(parms.bits_per_component.max(1)).unwrap_or(8);
    let columns = usize::try_from(parms.columns.max(1)).unwrap_or(1);
    // Hostile /DecodeParms values (e.g. Columns near i64::MAX) must not
    // overflow the row-size computation or trigger a huge allocation.
    let row_bits = colors
        .checked_mul(columns)
        .and_then(|v| v.checked_mul(bpc))
        .ok_or("predictor row size overflow")?;
    let bpp_bits = colors
        .checked_mul(bpc)
        .ok_or("predictor row size overflow")?;
    let row_bytes = row_len_override.unwrap_or_else(|| row_bits.div_ceil(8).max(1));
    let bpp = bpp_bits.div_ceil(8).max(1);
    if row_bytes == 0 || row_bytes > MAX_DECODED_STREAM_BYTES || row_bytes > data.len() {
        return Err("predictor row size exceeds decoded stream bound".to_string());
    }
    if parms.predictor == 2 {
        if bpc != 8 {
            return Err("TIFF predictor with BitsPerComponent != 8 is not supported".to_string());
        }
        let mut out = data.to_vec();
        for row in out.chunks_mut(row_bytes) {
            for i in bpp..row.len() {
                let left = row[i - bpp];
                row[i] = row[i].wrapping_add(left);
            }
        }
        return Ok(out);
    }
    if !(10..=15).contains(&parms.predictor) {
        return Err(format!("invalid predictor {}", parms.predictor));
    }
    let mut out = Vec::with_capacity(data.len());
    let mut prev_row = vec![0u8; row_bytes];
    let mut pos = 0usize;
    while pos < data.len() {
        let filter = data[pos];
        pos += 1;
        if pos + row_bytes > data.len() {
            return Err("truncated PNG predictor row".to_string());
        }
        let raw_row = &data[pos..pos + row_bytes];
        pos += row_bytes;
        let mut row = vec![0u8; row_bytes];
        for i in 0..row_bytes {
            let left = if i >= bpp { row[i - bpp] } else { 0 };
            let up = prev_row[i];
            let up_left = if i >= bpp { prev_row[i - bpp] } else { 0 };
            let value = match filter {
                0 => raw_row[i],
                1 => raw_row[i].wrapping_add(left),
                2 => raw_row[i].wrapping_add(up),
                3 => raw_row[i].wrapping_add(((left as u16 + up as u16) / 2) as u8),
                4 => raw_row[i].wrapping_add(paeth(left, up, up_left)),
                other => return Err(format!("invalid PNG row filter {other}")),
            };
            row[i] = value;
        }
        out.extend_from_slice(&row);
        prev_row = row;
    }
    Ok(out)
}

fn paeth(a: u8, b: u8, c: u8) -> u8 {
    let (a, b, c) = (i32::from(a), i32::from(b), i32::from(c));
    let p = a + b - c;
    let pa = (p - a).abs();
    let pb = (p - b).abs();
    let pc = (p - c).abs();
    if pa <= pb && pa <= pc {
        a as u8
    } else if pb <= pc {
        b as u8
    } else {
        c as u8
    }
}

fn ascii_hex_decode(data: &[u8]) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    let mut nibble: Option<u8> = None;
    for &byte in data {
        if byte == b'>' {
            break;
        }
        let Some(digit) = (byte as char).to_digit(16) else {
            continue;
        };
        match nibble {
            None => nibble = Some(digit as u8),
            Some(hi) => {
                out.push((hi << 4) | digit as u8);
                nibble = None;
            }
        }
    }
    if let Some(hi) = nibble {
        out.push(hi << 4);
    }
    Ok(out)
}

fn ascii85_decode(data: &[u8]) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    let mut group: Vec<u8> = Vec::new();
    let mut i = 0usize;
    // PDF data normally omits the Adobe <~ ~> wrappers, but tolerate them.
    if data.starts_with(b"<~") {
        i = 2;
    }
    while i < data.len() {
        let byte = data[i];
        i += 1;
        if byte == b'~' {
            break;
        }
        if byte.is_ascii_whitespace() {
            continue;
        }
        if byte == b'z' && group.is_empty() {
            out.extend_from_slice(&[0, 0, 0, 0]);
            continue;
        }
        if !(b'!'..=b'u').contains(&byte) {
            return Err("invalid ASCII85 digit".to_string());
        }
        group.push(byte);
        if group.len() == 5 {
            let mut value: u32 = 0;
            for &digit in &group {
                value = value
                    .checked_mul(85)
                    .and_then(|v| v.checked_add(u32::from(digit - b'!')))
                    .ok_or("ASCII85 overflow")?;
            }
            out.extend_from_slice(&value.to_be_bytes());
            group.clear();
        }
    }
    if !group.is_empty() {
        let count = group.len();
        while group.len() < 5 {
            group.push(b'u');
        }
        let mut value: u32 = 0;
        for &digit in &group {
            value = value
                .checked_mul(85)
                .and_then(|v| v.checked_add(u32::from(digit - b'!')))
                .ok_or("ASCII85 overflow")?;
        }
        out.extend_from_slice(&value.to_be_bytes()[..count - 1]);
    }
    Ok(out)
}

fn run_length_decode(data: &[u8]) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    let mut i = 0usize;
    while i < data.len() {
        let length = data[i];
        i += 1;
        if length == 128 {
            break;
        }
        if length < 128 {
            let count = usize::from(length) + 1;
            let end = (i + count).min(data.len());
            out.extend_from_slice(&data[i..end]);
            i = end;
        } else {
            let count = 257 - usize::from(length);
            if i < data.len() {
                let byte = data[i];
                i += 1;
                // Repetition is an amplification vector: enforce the same
                // decoded-size bound as inflation, during decoding.
                if out.len() + count > MAX_DECODED_STREAM_BYTES {
                    return Err("decoded stream exceeds size limit".to_string());
                }
                out.extend(std::iter::repeat_n(byte, count));
            }
        }
    }
    Ok(out)
}

// ---------------------------------------------------------------------------
// Tokenizer / object parser
// ---------------------------------------------------------------------------

fn is_delimiter(byte: u8) -> bool {
    matches!(
        byte,
        b'(' | b')' | b'<' | b'>' | b'[' | b']' | b'{' | b'}' | b'/' | b'%'
    )
}

fn is_whitespace(byte: u8) -> bool {
    matches!(byte, 0 | b'\t' | b'\n' | b'\x0C' | b'\r' | b' ')
}

struct Parser<'a> {
    bytes: &'a [u8],
    pos: usize,
    /// Furthest byte position (relative to `bytes`) already scanned while
    /// searching for `endstream` fallback boundaries. Materialisation in
    /// file-offset order shares this floor across objects so hostile files
    /// with many unterminated streams stay linear instead of quadratic.
    furthest_scanned: usize,
}

impl<'a> Parser<'a> {
    fn new(bytes: &'a [u8], pos: usize) -> Self {
        Self {
            bytes,
            pos,
            furthest_scanned: 0,
        }
    }

    fn skip_ws_and_comments(&mut self) {
        loop {
            while self.pos < self.bytes.len() && is_whitespace(self.bytes[self.pos]) {
                self.pos += 1;
            }
            if self.pos < self.bytes.len() && self.bytes[self.pos] == b'%' {
                while self.pos < self.bytes.len()
                    && self.bytes[self.pos] != b'\n'
                    && self.bytes[self.pos] != b'\r'
                {
                    self.pos += 1;
                }
            } else {
                break;
            }
        }
    }

    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.pos).copied()
    }

    fn starts_with(&self, needle: &[u8]) -> bool {
        self.bytes[self.pos..].starts_with(needle)
    }

    fn parse_value(&mut self, depth: usize) -> Result<PdfObject, String> {
        if depth > MAX_PARSE_DEPTH {
            return Err("object nesting exceeds parser depth limit".to_string());
        }
        self.skip_ws_and_comments();
        match self.peek() {
            None => Err("unexpected end of file".to_string()),
            Some(b'<') => {
                if self.bytes.get(self.pos + 1) == Some(&b'<') {
                    self.parse_dict(depth)
                } else {
                    self.parse_hex_string()
                }
            }
            Some(b'[') => self.parse_array(depth),
            Some(b'/') => Ok(PdfObject::Name(self.parse_name()?)),
            Some(b'(') => Ok(PdfObject::Str(self.parse_literal_string()?)),
            Some(_) => self.parse_atom(depth),
        }
    }

    fn parse_dict(&mut self, depth: usize) -> Result<PdfObject, String> {
        self.pos += 2;
        let mut entries = Vec::new();
        loop {
            self.skip_ws_and_comments();
            if self.starts_with(b">>") {
                self.pos += 2;
                return Ok(PdfObject::Dict(entries));
            }
            if self.peek() != Some(b'/') {
                return Err("dictionary key is not a name".to_string());
            }
            let key = self.parse_name()?;
            let value = self.parse_value(depth + 1)?;
            entries.push((key, value));
        }
    }

    fn parse_array(&mut self, depth: usize) -> Result<PdfObject, String> {
        self.pos += 1;
        let mut items = Vec::new();
        loop {
            self.skip_ws_and_comments();
            match self.peek() {
                None => return Err("unterminated array".to_string()),
                Some(b']') => {
                    self.pos += 1;
                    return Ok(PdfObject::Array(items));
                }
                _ => items.push(self.parse_value(depth + 1)?),
            }
        }
    }

    fn parse_name(&mut self) -> Result<String, String> {
        debug_assert_eq!(self.peek(), Some(b'/'));
        self.pos += 1;
        let mut out: Vec<u8> = Vec::new();
        while self.pos < self.bytes.len() {
            let byte = self.bytes[self.pos];
            if is_whitespace(byte) || is_delimiter(byte) {
                break;
            }
            if byte == b'#' && self.pos + 2 < self.bytes.len() {
                let hex = std::str::from_utf8(&self.bytes[self.pos + 1..self.pos + 3])
                    .map_err(|_| "invalid # escape in name".to_string())?;
                let value = u8::from_str_radix(hex, 16)
                    .map_err(|_| "invalid # escape in name".to_string())?;
                out.push(value);
                self.pos += 3;
            } else {
                out.push(byte);
                self.pos += 1;
            }
        }
        Ok(String::from_utf8_lossy(&out).into_owned())
    }

    fn parse_hex_string(&mut self) -> Result<PdfObject, String> {
        self.pos += 1; // '<'
        let mut out = Vec::new();
        let mut nibble: Option<u8> = None;
        loop {
            let Some(byte) = self.peek() else {
                return Err("unterminated hex string".to_string());
            };
            self.pos += 1;
            if byte == b'>' {
                break;
            }
            let Some(digit) = (byte as char).to_digit(16) else {
                continue;
            };
            match nibble {
                None => nibble = Some(digit as u8),
                Some(hi) => {
                    out.push((hi << 4) | digit as u8);
                    nibble = None;
                }
            }
        }
        if let Some(hi) = nibble {
            out.push(hi << 4);
        }
        Ok(PdfObject::Str(out))
    }

    fn parse_literal_string(&mut self) -> Result<Vec<u8>, String> {
        self.pos += 1; // '('
        let mut out = Vec::new();
        let mut depth = 1usize;
        while self.pos < self.bytes.len() {
            let byte = self.bytes[self.pos];
            self.pos += 1;
            match byte {
                b'(' => {
                    depth += 1;
                    out.push(byte);
                }
                b')' => {
                    depth -= 1;
                    if depth == 0 {
                        return Ok(out);
                    }
                    out.push(byte);
                }
                b'\\' => {
                    let Some(escaped) = self.peek() else {
                        return Err("unterminated literal string".to_string());
                    };
                    self.pos += 1;
                    match escaped {
                        b'n' => out.push(b'\n'),
                        b'r' => out.push(b'\r'),
                        b't' => out.push(b'\t'),
                        b'b' => out.push(8),
                        b'f' => out.push(12),
                        b'(' | b')' | b'\\' => out.push(escaped),
                        b'\r' => {
                            if self.peek() == Some(b'\n') {
                                self.pos += 1;
                            }
                        }
                        b'\n' => {}
                        b'0'..=b'7' => {
                            let mut value = u32::from(escaped - b'0');
                            for _ in 0..2 {
                                match self.peek() {
                                    Some(next @ b'0'..=b'7') => {
                                        value = value * 8 + u32::from(next - b'0');
                                        self.pos += 1;
                                    }
                                    _ => break,
                                }
                            }
                            out.push(value.min(255) as u8);
                        }
                        other => out.push(other),
                    }
                }
                _ => out.push(byte),
            }
        }
        Err("unterminated literal string".to_string())
    }

    fn read_token(&mut self) -> String {
        self.skip_ws_and_comments();
        let start = self.pos;
        while self.pos < self.bytes.len() {
            let byte = self.bytes[self.pos];
            if is_whitespace(byte) || is_delimiter(byte) {
                break;
            }
            self.pos += 1;
        }
        String::from_utf8_lossy(&self.bytes[start..self.pos]).into_owned()
    }

    fn parse_atom(&mut self, _depth: usize) -> Result<PdfObject, String> {
        let token = self.read_token();
        match token.as_str() {
            "true" => return Ok(PdfObject::Bool(true)),
            "false" => return Ok(PdfObject::Bool(false)),
            "null" => return Ok(PdfObject::Null),
            _ => {}
        }
        if let Ok(first) = token.parse::<i64>() {
            // Look ahead for "second R" to form an indirect reference.
            let save = self.pos;
            self.skip_ws_and_comments();
            let token2 = self.read_token();
            if let Ok(second) = token2.parse::<u16>() {
                let save2 = self.pos;
                self.skip_ws_and_comments();
                if self.peek() == Some(b'R')
                    && self
                        .bytes
                        .get(self.pos + 1)
                        .is_none_or(|next| is_whitespace(*next) || is_delimiter(*next))
                {
                    self.pos += 1;
                    if first >= 0 {
                        return Ok(PdfObject::Ref(first as u32, second));
                    }
                }
                self.pos = save2;
            }
            self.pos = save;
            return Ok(PdfObject::Int(first));
        }
        if let Ok(real) = token.parse::<f64>()
            && token.contains('.')
        {
            return Ok(PdfObject::Real(real));
        }
        Err(format!("unexpected token {token:?}"))
    }

    /// Parse an indirect object header `id generation obj` at the cursor.
    fn parse_indirect_header(&mut self) -> Result<(u32, u16), String> {
        self.skip_ws_and_comments();
        let id_token = self.read_token();
        let id: u32 = id_token
            .parse()
            .map_err(|_| format!("invalid object number {id_token:?}"))?;
        self.skip_ws_and_comments();
        let gen_token = self.read_token();
        let generation: u16 = gen_token
            .parse()
            .map_err(|_| format!("invalid generation number {gen_token:?}"))?;
        self.skip_ws_and_comments();
        if !self.starts_with(b"obj") {
            return Err("missing 'obj' keyword".to_string());
        }
        self.pos += 3;
        Ok((id, generation))
    }

    /// Parse an indirect object body plus optional stream, given its header.
    fn parse_indirect_body(&mut self, id: u32, _generation: u16) -> Result<IndirectObject, String> {
        let value = self.parse_value(0)?;
        self.skip_ws_and_comments();
        let mut stream_range = None;
        if self.starts_with(b"stream") && matches!(value, PdfObject::Dict(_)) {
            self.pos += b"stream".len();
            // The keyword is followed by CRLF or LF (a lone CR is tolerated).
            if self.starts_with(b"\r\n") {
                self.pos += 2;
            } else if matches!(self.peek(), Some(b'\n' | b'\r')) {
                self.pos += 1;
            }
            let data_start = self.pos;
            // /Length is authoritative for the data boundary: stream data
            // may itself contain the bytes "endstream" and may end with CR
            // or LF, so a blind search/trim around `endstream` mis-slices
            // conforming streams. Use a direct integer /Length when one is
            // present; fall back to searching for `endstream` only when
            // /Length is absent, indirect, or out of bounds (resolution of
            // indirect lengths happens later, once objects are materialised).
            let direct_len = dict_int(&value, "Length")
                .and_then(|declared| usize::try_from(declared).ok())
                .and_then(|len| data_start.checked_add(len))
                .filter(|data_end| *data_end <= self.bytes.len());
            if let Some(data_end) = direct_len {
                self.furthest_scanned = self.furthest_scanned.max(data_end);
                stream_range = Some((data_start, data_end));
                let mut after = data_end;
                if self.bytes[after..].starts_with(b"\r\n") {
                    after += 2;
                } else if matches!(self.bytes.get(after), Some(b'\n' | b'\r')) {
                    after += 1;
                }
                self.pos = if self.bytes[after..].starts_with(b"endstream") {
                    after + b"endstream".len()
                } else {
                    data_end
                };
            } else {
                // Fallback search honours the monotonic scan floor: bytes
                // already scanned past are never rescanned.
                let search_from = data_start.max(self.furthest_scanned);
                match find_subslice(&self.bytes[search_from..], b"endstream") {
                    Some(end_rel) => {
                        let endstream_start = search_from + end_rel;
                        self.furthest_scanned = endstream_start;
                        // Keep the fallback range up to `endstream`
                        // untrimmed; the check phase re-slices by the
                        // resolved /Length.
                        stream_range = Some((data_start, endstream_start));
                        self.pos = endstream_start + b"endstream".len();
                    }
                    None => {
                        self.furthest_scanned = self.bytes.len();
                        return Err("unterminated stream (missing endstream)".to_string());
                    }
                }
            }
        }
        Ok(IndirectObject {
            id,
            value,
            stream_range,
        })
    }
}

fn find_subslice(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() || needle.len() > haystack.len() {
        return None;
    }
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
}

fn find_last_subslice(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() || needle.len() > haystack.len() {
        return None;
    }
    haystack
        .windows(needle.len())
        .rposition(|window| window == needle)
}

// ---------------------------------------------------------------------------
// Cross-reference resolution
// ---------------------------------------------------------------------------

struct XrefTable {
    entries: BTreeMap<u32, XrefEntry>,
    /// Highest object number covered by any subsection/index, for /Size.
    covered_max: u32,
}

impl XrefTable {
    fn merge(&mut self, other: XrefTable, newer_wins: bool) {
        self.covered_max = self.covered_max.max(other.covered_max);
        for (id, entry) in other.entries {
            if newer_wins || !self.entries.contains_key(&id) {
                self.entries.insert(id, entry);
            }
        }
    }
}

struct XrefWalk<'a> {
    bytes: &'a [u8],
    findings: Vec<StructureFinding>,
}

impl<'a> XrefWalk<'a> {
    fn error(&mut self, code: &str, clause: &str, message: String) {
        if self.findings.len() < MAX_FINDINGS {
            self.findings.push(StructureFinding {
                severity: StructureSeverity::Error,
                code: code.to_string(),
                clause: clause.to_string(),
                object: None,
                message,
            });
        }
    }

    /// Resolve the xref chain starting at `offset`, newest first.
    fn resolve_chain(&mut self, offset: usize) -> (XrefTable, Vec<PdfObject>) {
        let mut table = XrefTable {
            entries: BTreeMap::new(),
            covered_max: 0,
        };
        let mut trailers = Vec::new();
        let mut visited: HashSet<usize> = HashSet::new();
        let mut current = Some(offset);
        let mut first = true;
        while let Some(off) = current {
            if !visited.insert(off) {
                self.error(
                    "xref-prev-cycle",
                    "cross-reference chain",
                    format!("cross-reference /Prev chain revisits offset {off}"),
                );
                break;
            }
            if off >= self.bytes.len() {
                self.error(
                    "invalid-startxref",
                    "cross-reference",
                    format!("cross-reference offset {off} is out of bounds"),
                );
                break;
            }
            let (section, trailer, prev) = if self.bytes[off..].starts_with(b"xref") {
                self.parse_classic(off)
            } else {
                match self.parse_xref_stream(off) {
                    Some(parsed) => parsed,
                    None => break,
                }
            };
            // A hybrid file may carry an additional xref stream.
            let xref_stm = dict_int(&trailer, "XRefStm");
            if first {
                table.merge(section, true);
            } else {
                table.merge(section, false);
            }
            first = false;
            if let Some(stm_offset) = xref_stm {
                let stm_off = usize::try_from(stm_offset).unwrap_or(usize::MAX);
                if stm_off < self.bytes.len()
                    && visited.insert(stm_off)
                    && let Some((stm_section, _, _)) = self.parse_xref_stream(stm_off)
                {
                    table.merge(stm_section, false);
                }
            }
            trailers.push(trailer.clone());
            current = prev.and_then(|v| usize::try_from(v).ok());
        }
        (table, trailers)
    }

    fn parse_classic(&mut self, offset: usize) -> (XrefTable, PdfObject, Option<i64>) {
        let mut table = XrefTable {
            entries: BTreeMap::new(),
            covered_max: 0,
        };
        let mut parser = Parser::new(self.bytes, offset);
        parser.pos += 4; // "xref"
        loop {
            parser.skip_ws_and_comments();
            if parser.starts_with(b"trailer") {
                parser.pos += b"trailer".len();
                break;
            }
            let start_token = parser.read_token();
            let count_token = parser.read_token();
            let (Ok(start), Ok(count)) = (start_token.parse::<u32>(), count_token.parse::<u32>())
            else {
                self.error(
                    "xref-table-invalid",
                    "cross-reference tables",
                    format!("malformed xref subsection header {start_token:?} {count_token:?}"),
                );
                return (table, PdfObject::Dict(Vec::new()), None);
            };
            // A hostile subsection header must not make the parser iterate
            // billions of times over a tiny file: cap the declared count
            // before looping, and stop at the first token-less iteration.
            if count > MAX_OBJECTS as u32 {
                self.error(
                    "too-many-objects",
                    "cross-reference tables",
                    format!("xref subsection starting at {start} declares {count} entries, exceeding the object limit"),
                );
                return (table, PdfObject::Dict(Vec::new()), None);
            }
            table.covered_max = table.covered_max.max(start.saturating_add(count));
            for idx in 0..count {
                let off_token = parser.read_token();
                if off_token.is_empty() {
                    self.error(
                        "xref-table-invalid",
                        "cross-reference tables",
                        "truncated xref subsection entries".to_string(),
                    );
                    return (table, PdfObject::Dict(Vec::new()), None);
                }
                let gen_token = parser.read_token();
                let flag_token = parser.read_token();
                let Some(id) = start.checked_add(idx) else {
                    self.error(
                        "xref-table-invalid",
                        "cross-reference tables",
                        format!("xref subsection object number overflow at {start} + {idx}"),
                    );
                    return (table, PdfObject::Dict(Vec::new()), None);
                };
                match (off_token.parse::<usize>(), gen_token.parse::<u16>()) {
                    (Ok(obj_offset), Ok(generation)) if flag_token == "n" => {
                        table.entries.insert(
                            id,
                            XrefEntry::Normal {
                                offset: obj_offset,
                                generation,
                            },
                        );
                    }
                    (Ok(_), Ok(_)) if flag_token == "f" => {}
                    _ => {
                        self.error(
                            "xref-table-invalid",
                            "cross-reference tables",
                            format!("malformed xref entry for object {id}"),
                        );
                    }
                }
                if table.entries.len() > MAX_OBJECTS {
                    self.error(
                        "too-many-objects",
                        "cross-reference tables",
                        "xref table exceeds object limit".to_string(),
                    );
                    return (table, PdfObject::Dict(Vec::new()), None);
                }
            }
        }
        let trailer = parser.parse_value(0).unwrap_or(PdfObject::Dict(Vec::new()));
        let prev = dict_int(&trailer, "Prev");
        (table, trailer, prev)
    }

    /// Parse an xref stream indirect object at `offset`.
    /// Returns (entries, trailer dictionary = stream dictionary, /Prev).
    fn parse_xref_stream(&mut self, offset: usize) -> Option<(XrefTable, PdfObject, Option<i64>)> {
        let mut parser = Parser::new(self.bytes, offset);
        let (id, generation) = match parser.parse_indirect_header() {
            Ok(parsed) => parsed,
            Err(err) => {
                self.error(
                    "xref-stream-invalid",
                    "cross-reference streams",
                    format!("cannot parse xref stream at {offset}: {err}"),
                );
                return None;
            }
        };
        let object = match parser.parse_indirect_body(id, generation) {
            Ok(object) => object,
            Err(err) => {
                self.error(
                    "xref-stream-invalid",
                    "cross-reference streams",
                    format!("cannot parse xref stream object {id}: {err}"),
                );
                return None;
            }
        };
        if dict_name(&object.value, "Type").as_deref() != Some("XRef") {
            self.error(
                "xref-stream-invalid",
                "cross-reference streams",
                format!("object at startxref offset {offset} is not an xref stream"),
            );
            return None;
        }
        let (Some(w), Some(size)) = (
            dict_int_array(&object.value, "W"),
            dict_int(&object.value, "Size"),
        ) else {
            self.error(
                "xref-stream-invalid",
                "cross-reference streams",
                "xref stream is missing /W or /Size".to_string(),
            );
            return None;
        };
        if w.len() != 3 || w.iter().any(|v| *v < 0 || *v > 8) {
            self.error(
                "xref-stream-invalid",
                "cross-reference streams",
                format!("xref stream /W must be three integers in 0..=8, got {w:?}"),
            );
            return None;
        }
        let widths: [usize; 3] = [
            usize::try_from(w[0]).unwrap_or(0),
            usize::try_from(w[1]).unwrap_or(0),
            usize::try_from(w[2]).unwrap_or(0),
        ];
        let entry_len: usize = widths.iter().sum();
        if entry_len == 0 {
            self.error(
                "xref-stream-invalid",
                "cross-reference streams",
                "xref stream entry width sum is zero".to_string(),
            );
            return None;
        }
        let size_u64 = u64::try_from(size).unwrap_or(0);
        let index_pairs: Vec<(u32, u32)> = match dict_int_array(&object.value, "Index") {
            Some(values) if values.len() % 2 == 0 && !values.is_empty() => {
                let mut pairs = Vec::new();
                for pair in values.chunks(2) {
                    let (Ok(start), Ok(count)) = (u32::try_from(pair[0]), u32::try_from(pair[1]))
                    else {
                        self.error(
                            "xref-stream-invalid",
                            "cross-reference streams",
                            format!(
                                "xref stream /Index pair [{}, {}] is negative or out of range",
                                pair[0], pair[1]
                            ),
                        );
                        return None;
                    };
                    if u64::from(start) + u64::from(count) > size_u64 {
                        self.error(
                            "xref-stream-invalid",
                            "cross-reference streams",
                            format!(
                                "xref stream /Index range {start}+{count} exceeds /Size {size}"
                            ),
                        );
                        return None;
                    }
                    pairs.push((start, count));
                }
                pairs
            }
            Some(_) => {
                self.error(
                    "xref-stream-invalid",
                    "cross-reference streams",
                    "xref stream /Index is not an even-length array".to_string(),
                );
                return None;
            }
            None => match u32::try_from(size) {
                Ok(size_u32) => vec![(0, size_u32)],
                Err(_) => {
                    self.error(
                        "xref-stream-invalid",
                        "cross-reference streams",
                        "xref stream /Size is negative".to_string(),
                    );
                    return None;
                }
            },
        };
        let total_entries: usize = index_pairs.iter().fold(0usize, |acc, (_, count)| {
            acc.saturating_add(*count as usize)
        });
        if total_entries > MAX_OBJECTS {
            self.error(
                "too-many-objects",
                "cross-reference streams",
                format!("xref stream declares {total_entries} entries, exceeding the object limit"),
            );
            return None;
        }
        let raw = match object.stream_range {
            Some(range) => stream_data_slice(
                self.bytes,
                range,
                dict_int(&object.value, "Length").and_then(|value| usize::try_from(value).ok()),
            ),
            None => {
                self.error(
                    "xref-stream-invalid",
                    "cross-reference streams",
                    "xref stream object has no stream data".to_string(),
                );
                return None;
            }
        };
        let decoded = match xref_filters(&object.value)
            .and_then(|filters| decode_xref_data(raw, &filters, entry_len))
        {
            Ok(decoded) => decoded,
            Err(err) => {
                self.error(
                    "xref-stream-invalid",
                    "cross-reference streams",
                    format!("cannot decode xref stream: {err}"),
                );
                return None;
            }
        };
        if decoded.len() != total_entries.saturating_mul(entry_len) {
            self.error(
                "xref-stream-invalid",
                "cross-reference streams",
                format!(
                    "xref stream decoded length {} does not match {} entries of width {entry_len}",
                    decoded.len(),
                    total_entries
                ),
            );
            return None;
        }
        let mut table = XrefTable {
            entries: BTreeMap::new(),
            covered_max: 0,
        };
        let mut pos = 0usize;
        for (start, count) in index_pairs {
            table.covered_max = table.covered_max.max(start.saturating_add(count));
            for idx in 0..count {
                let Some(id) = start.checked_add(idx) else {
                    self.error(
                        "xref-stream-invalid",
                        "cross-reference streams",
                        format!("xref stream object number overflow at {start} + {idx}"),
                    );
                    return None;
                };
                let field = |width_idx: usize, default: usize| -> usize {
                    let width = widths[width_idx];
                    if width == 0 {
                        return default;
                    }
                    let field_start = pos + widths[..width_idx].iter().sum::<usize>();
                    let mut value = 0usize;
                    for byte in &decoded[field_start..field_start + width] {
                        value = (value << 8) | usize::from(*byte);
                    }
                    value
                };
                let kind = if widths[0] == 0 { 1 } else { field(0, 1) };
                let second = field(1, 0);
                let third = field(2, 0);
                pos += entry_len;
                match kind {
                    1 => {
                        table.entries.insert(
                            id,
                            XrefEntry::Normal {
                                offset: second,
                                generation: u16::try_from(third).unwrap_or(u16::MAX),
                            },
                        );
                    }
                    2 => {
                        table.entries.insert(
                            id,
                            XrefEntry::Compressed {
                                object_stream: u32::try_from(second).unwrap_or(u32::MAX),
                                index: third,
                            },
                        );
                    }
                    _ => {}
                }
            }
        }
        let prev = dict_int(&object.value, "Prev");
        Some((table, object.value.clone(), prev))
    }
}

// Parser::parse_value already bounds nesting by MAX_PARSE_DEPTH.
fn is_direct_tree(value: &PdfObject) -> bool {
    match value {
        PdfObject::Ref(..) => false,
        PdfObject::Array(items) => items.iter().all(is_direct_tree),
        PdfObject::Dict(entries) => entries.iter().all(|(_, item)| is_direct_tree(item)),
        _ => true,
    }
}

// ISO 32000, 7.5.8.2 and approved correction #246. Decoding must
// not depend on objects whose offsets are in the stream being decoded.
fn xref_filters(dict: &PdfObject) -> Result<Vec<(&str, DecodeParms)>, String> {
    use PdfObject::*;
    let filter = dict_get_direct(dict, "Filter");
    let filters = match filter {
        None | Some(Null) => &[][..],
        Some(item @ Name(_)) => std::slice::from_ref(item),
        Some(Array(items)) if !items.is_empty() => items.as_slice(),
        _ => return Err("expected direct /Filter name or nonempty array".into()),
    };
    let params = match dict_get_direct(dict, "DecodeParms").or_else(|| dict_get_direct(dict, "DP"))
    {
        None | Some(Null) => None,
        Some(item @ Dict(_)) if matches!(filter, Some(Name(_))) => Some(std::slice::from_ref(item)),
        Some(Array(items)) if matches!(filter, Some(Array(_))) && items.len() == filters.len() => {
            Some(items.as_slice())
        }
        _ => return Err("expected direct /DecodeParms matching /Filter".into()),
    };
    filters
        .iter()
        .enumerate()
        .map(|(i, filter)| {
            let Name(name) = filter else {
                return Err("expected direct /Filter array element".into());
            };
            let param = params.map(|items| &items[i]);
            match param {
                None | Some(Null) => (),
                Some(value @ Dict(entries)) if is_direct_tree(value) => {
                    for (key, field) in entries {
                        if matches!(
                            key.as_str(),
                            "Predictor" | "Columns" | "Colors" | "BitsPerComponent"
                        ) && !matches!(field, Int(_))
                        {
                            return Err(format!("expected integer /DecodeParms /{key}"));
                        }
                    }
                }
                _ => return Err("expected direct /DecodeParms dictionary and values".into()),
            }
            Ok((name.as_str(), decode_parms_from_direct(param)))
        })
        .collect()
}

fn decode_xref_data(
    raw: &[u8],
    filters: &[(&str, DecodeParms)],
    entry_len: usize,
) -> Result<Vec<u8>, String> {
    let mut data = raw.to_vec();
    for &(filter, parms) in filters {
        data = match filter {
            "FlateDecode" | "Fl" => {
                let inflated = inflate_limited(&data)?;
                apply_predictor(&inflated, parms, Some(entry_len))?
            }
            "ASCIIHexDecode" | "AHx" => ascii_hex_decode(&data)?,
            "ASCII85Decode" | "A85" => ascii85_decode(&data)?,
            "RunLengthDecode" | "RL" => run_length_decode(&data)?,
            other => return Err(format!("unsupported xref stream filter {other}")),
        };
    }
    Ok(data)
}

fn decode_parms_from_direct(param: Option<&PdfObject>) -> DecodeParms {
    let mut out = DecodeParms {
        predictor: 1,
        colors: 1,
        bits_per_component: 8,
        columns: 1,
    };
    if let Some(parms) = param {
        if let Some(v) = dict_int(parms, "Predictor") {
            out.predictor = v;
        }
        if let Some(v) = dict_int(parms, "Colors") {
            out.colors = v;
        }
        if let Some(v) = dict_int(parms, "BitsPerComponent") {
            out.bits_per_component = v;
        }
        if let Some(v) = dict_int(parms, "Columns") {
            out.columns = v;
        }
    }
    out
}

/// Resolve a stream dictionary's /Length to a byte count, following an
/// indirect reference through the already-materialised objects when present.
fn resolve_length(
    objects: &BTreeMap<(u32, u16), IndirectObject>,
    dict_obj: &PdfObject,
) -> Option<usize> {
    match dict_get_direct(dict_obj, "Length") {
        Some(PdfObject::Int(value)) => usize::try_from(*value).ok(),
        Some(PdfObject::Ref(id, generation)) => match objects.get(&(*id, *generation)) {
            Some(target) => match &target.value {
                PdfObject::Int(value) => usize::try_from(*value).ok(),
                _ => None,
            },
            None => None,
        },
        _ => None,
    }
}

/// Slice stream data using the declared /Length when it fits the raw range.
fn stream_data_slice(bytes: &[u8], range: (usize, usize), declared_len: Option<usize>) -> &[u8] {
    let (start, end) = range;
    match declared_len {
        Some(len) if start + len <= end => &bytes[start..start + len],
        _ => &bytes[start..end],
    }
}

fn dict_get_direct<'b>(obj: &'b PdfObject, key: &str) -> Option<&'b PdfObject> {
    match obj {
        PdfObject::Dict(entries) => entries
            .iter()
            .find(|(name, _)| name == key)
            .map(|(_, value)| value),
        _ => None,
    }
}

fn dict_int(obj: &PdfObject, key: &str) -> Option<i64> {
    match dict_get_direct(obj, key) {
        Some(PdfObject::Int(value)) => Some(*value),
        _ => None,
    }
}

fn dict_int_array(obj: &PdfObject, key: &str) -> Option<Vec<i64>> {
    match dict_get_direct(obj, key) {
        Some(PdfObject::Array(items)) => items
            .iter()
            .map(|item| match item {
                PdfObject::Int(value) => Some(*value),
                _ => None,
            })
            .collect(),
        _ => None,
    }
}

fn dict_name(obj: &PdfObject, key: &str) -> Option<String> {
    match dict_get_direct(obj, key) {
        Some(PdfObject::Name(name)) => Some(name.clone()),
        _ => None,
    }
}

// ---------------------------------------------------------------------------
// Object materialisation
// ---------------------------------------------------------------------------

fn materialise_objects(
    bytes: &[u8],
    table: &XrefTable,
    findings: &mut Vec<StructureFinding>,
) -> BTreeMap<(u32, u16), IndirectObject> {
    let mut objects: BTreeMap<(u32, u16), IndirectObject> = BTreeMap::new();
    let mut compressed: Vec<(u32, XrefEntry)> = Vec::new();
    let mut push_error = |code: &str, clause: &str, object: Option<u32>, message: String| {
        if findings.len() < MAX_FINDINGS {
            findings.push(StructureFinding {
                severity: StructureSeverity::Error,
                code: code.to_string(),
                clause: clause.to_string(),
                object,
                message,
            });
        }
    };
    let mut normal_entries: Vec<(u32, usize, u16)> = Vec::new();
    for (id, entry) in &table.entries {
        match entry {
            XrefEntry::Normal { offset, generation } => {
                normal_entries.push((*id, *offset, *generation))
            }
            entry @ XrefEntry::Compressed { .. } => {
                compressed.push((*id, *entry));
            }
        }
    }
    normal_entries.sort_by_key(|(_, offset, _)| *offset);
    let mut scan_floor = 0usize;
    for (id, offset, generation) in normal_entries {
        let Some(slice) = bytes.get(offset..) else {
            push_error(
                "xref-offset",
                "cross-reference tables",
                Some(id),
                format!("xref offset {offset} for object {id} is out of bounds"),
            );
            continue;
        };
        let mut parser = Parser::new(slice, 0);
        parser.furthest_scanned = scan_floor.saturating_sub(offset);
        match parser.parse_indirect_header() {
            Ok((found_id, found_gen)) if found_id == id && found_gen == generation => {
                match parser.parse_indirect_body(found_id, found_gen) {
                    Ok(object) => {
                        // Rebase stream range onto absolute offsets.
                        let object = match object.stream_range {
                            Some((start, end)) => IndirectObject {
                                stream_range: Some((offset + start, offset + end)),
                                ..object
                            },
                            None => object,
                        };
                        objects.insert((found_id, found_gen), object);
                    }
                    Err(err) => push_error(
                        "object-parse-error",
                        "indirect objects",
                        Some(id),
                        format!("object {id} does not parse: {err}"),
                    ),
                }
            }
            Ok((found_id, found_gen)) => push_error(
                "xref-offset",
                "cross-reference tables",
                Some(id),
                format!(
                    "xref offset {offset} points to '{found_id} {found_gen} obj', expected '{id} {generation} obj'"
                ),
            ),
            Err(err) => push_error(
                "xref-offset",
                "cross-reference tables",
                Some(id),
                format!("xref offset {offset} for object {id}: {err}"),
            ),
        }
        scan_floor = scan_floor.max(offset + parser.furthest_scanned);
        if objects.len() + compressed.len() > MAX_OBJECTS {
            push_error(
                "too-many-objects",
                "cross-reference tables",
                None,
                "document exceeds object limit".to_string(),
            );
            break;
        }
    }

    // Object streams: decode each referenced stream once, then extract members.
    let mut objstm_cache: HashMap<u32, BTreeMap<u32, PdfObject>> = HashMap::new();
    for (id, entry) in compressed {
        let XrefEntry::Compressed {
            object_stream,
            index,
        } = entry
        else {
            continue;
        };
        objstm_cache.entry(object_stream).or_insert_with(|| {
            match decode_object_stream(bytes, &objects, object_stream) {
                Ok(members) => members,
                Err(message) => {
                    push_error(
                        "object-stream-invalid",
                        "object streams",
                        Some(object_stream),
                        message,
                    );
                    BTreeMap::new()
                }
            }
        });
        let members = &objstm_cache[&object_stream];
        let ids: Vec<u32> = members.keys().copied().collect();
        match ids.get(index) {
            Some(member_id) => {
                if *member_id != id {
                    // Members are keyed by object number; fall back to key lookup.
                    match members.get(&id) {
                        Some(value) => {
                            objects.insert(
                                (id, 0),
                                IndirectObject {
                                    id,
                                    value: value.clone(),
                                    stream_range: None,
                                },
                            );
                        }
                        None => push_error(
                            "object-stream-invalid",
                            "object streams",
                            Some(id),
                            format!(
                                "compressed object {id} index {index} in object stream {object_stream} points at object {member_id}"
                            ),
                        ),
                    }
                } else {
                    objects.insert(
                        (id, 0),
                        IndirectObject {
                            id,
                            value: members[&id].clone(),
                            stream_range: None,
                        },
                    );
                }
            }
            None => push_error(
                "object-stream-invalid",
                "object streams",
                Some(id),
                format!(
                    "compressed object {id} index {index} is outside object stream {object_stream}"
                ),
            ),
        }
    }
    objects
}

fn decode_object_stream(
    bytes: &[u8],
    objects: &BTreeMap<(u32, u16), IndirectObject>,
    object_stream_id: u32,
) -> Result<BTreeMap<u32, PdfObject>, String> {
    let Some(object) = objects
        .values()
        .find(|candidate| candidate.id == object_stream_id)
    else {
        return Err(format!(
            "object stream {object_stream_id} is not a materialised object"
        ));
    };
    let Some((start, end)) = object.stream_range else {
        return Err(format!(
            "object stream {object_stream_id} has no stream data"
        ));
    };
    let raw = stream_data_slice(bytes, (start, end), resolve_length(objects, &object.value));
    let filters: Vec<String> = match dict_get_direct(&object.value, "Filter") {
        Some(PdfObject::Name(name)) => vec![name.clone()],
        Some(PdfObject::Array(items)) => items
            .iter()
            .filter_map(|item| match item {
                PdfObject::Name(name) => Some(name.clone()),
                _ => None,
            })
            .collect(),
        _ => Vec::new(),
    };
    let mut data = raw.to_vec();
    for filter in &filters {
        data = match filter.as_str() {
            "FlateDecode" | "Fl" => inflate_limited(&data)?,
            "ASCIIHexDecode" | "AHx" => ascii_hex_decode(&data)?,
            "ASCII85Decode" | "A85" => ascii85_decode(&data)?,
            "RunLengthDecode" | "RL" => run_length_decode(&data)?,
            other => return Err(format!("unsupported object stream filter {other}")),
        };
    }
    let declared_n = dict_int(&object.value, "N");
    let Some(first) = dict_int(&object.value, "First") else {
        return Err(format!(
            "object stream {object_stream_id} is missing /First"
        ));
    };
    let first = usize::try_from(first)
        .map_err(|_| format!("object stream {object_stream_id} has a negative /First"))?;
    if first > data.len() {
        return Err(format!(
            "object stream {object_stream_id} /First ({first}) exceeds decoded length {}",
            data.len()
        ));
    }
    let header = String::from_utf8_lossy(&data[..first]).into_owned();
    let tokens: Vec<&str> = header.split_whitespace().collect();
    if !tokens.len().is_multiple_of(2) {
        return Err(format!(
            "object stream {object_stream_id} header has an odd token count"
        ));
    }
    let mut members: BTreeMap<u32, PdfObject> = BTreeMap::new();
    for pair in tokens.chunks(2) {
        let (Ok(member_id), Ok(member_offset)) = (pair[0].parse::<u32>(), pair[1].parse::<usize>())
        else {
            return Err(format!(
                "object stream {object_stream_id} header contains a non-numeric pair"
            ));
        };
        let Some(member_start) = first
            .checked_add(member_offset)
            .filter(|start| *start <= data.len())
        else {
            return Err(format!(
                "object stream {object_stream_id} member {member_id} offset {member_offset} is out of bounds"
            ));
        };
        let mut parser = Parser::new(&data, member_start);
        let value = parser
            .parse_value(0)
            .map_err(|err| format!("object {member_id} in object stream: {err}"))?;
        members.insert(member_id, value);
    }
    if let Some(declared_n) = declared_n
        && usize::try_from(declared_n).unwrap_or(usize::MAX) != members.len()
    {
        return Err(format!(
            "object stream {object_stream_id} declares /N {declared_n} but contains {} objects",
            members.len()
        ));
    }
    Ok(members)
}

// ---------------------------------------------------------------------------
// Semantic checks
// ---------------------------------------------------------------------------

const KNOWN_COLORSPACES: &[&str] = &[
    "CalGray",
    "CalRGB",
    "DeviceGray",
    "DeviceCMYK",
    "DeviceRGB",
    "ICCBased",
    "Indexed",
    "Lab",
    "Pattern",
    "Separation",
    "DeviceN",
];

const KNOWN_FONT_SUBTYPES: &[&str] = &[
    "Type1",
    "MMType1",
    "TrueType",
    "Type0",
    "Type3",
    "CIDFontType0",
    "CIDFontType2",
];

const KNOWN_FILTERS: &[&str] = &[
    "ASCII85Decode",
    "ASCIIHexDecode",
    "CCITTFaxDecode",
    "Crypt",
    "DCTDecode",
    "FlateDecode",
    "JBIG2Decode",
    "JPXDecode",
    "LZWDecode",
    "RunLengthDecode",
    "A85",
    "AHx",
    "CCF",
    "DCT",
    "Fl",
    "JBIG2",
    "LZW",
    "RL",
];

fn run_checks(doc: &mut Document<'_>, covered_max: u32) -> Option<usize> {
    // Trailer checks apply to the newest trailer only; historical trailers
    // in a /Prev chain legitimately describe earlier xref coverage.
    let mut root_ref: Option<(u32, u16)> = None;
    if let Some(trailer) = doc.trailers.first().cloned() {
        if doc.dict_get(&trailer, "Encrypt").is_some() {
            doc.error(
                "encrypted-unsupported",
                "encryption",
                None,
                "encrypted documents are not structurally validated".to_string(),
            );
        }
        match doc.dict_get(&trailer, "Root").cloned() {
            Some(PdfObject::Ref(id, generation)) => root_ref = Some((id, generation)),
            _ => doc.error(
                "root-missing",
                "trailer dictionary",
                None,
                "trailer /Root is missing or is not an indirect reference".to_string(),
            ),
        }
        match doc.get_int(&trailer, "Size") {
            Some(size) => {
                if size < 0 || size as u64 != u64::from(covered_max) {
                    doc.error(
                        "trailer-size-mismatch",
                        "trailer dictionary",
                        None,
                        format!(
                            "trailer /Size is {size} but xref coverage ends at object {}",
                            covered_max.saturating_sub(1)
                        ),
                    );
                }
            }
            None if doc.dict_get(&trailer, "Size").is_some() => doc.error(
                "trailer-size-invalid",
                "trailer dictionary",
                None,
                "trailer /Size does not resolve to an integer".to_string(),
            ),
            None => doc.error(
                "trailer-size-missing",
                "trailer dictionary",
                None,
                "trailer /Size is missing".to_string(),
            ),
        }
    }
    if let Some(root_key) = root_ref
        && let Some(root) = doc.objects.get(&root_key).cloned()
    {
        let root_id = root_key.0;
        match doc.resolve(&root.value).clone() {
            PdfObject::Dict(_) => {
                if let Some(kind) = doc.get_name(&root.value, "Type")
                    && kind != "Catalog"
                {
                    doc.error(
                        "root-not-catalog",
                        "document catalog",
                        Some(root_id),
                        format!("/Root resolves to /Type /{kind}, expected /Catalog"),
                    );
                }
            }
            _ => doc.error(
                "root-not-catalog",
                "document catalog",
                Some(root_id),
                "/Root does not resolve to a dictionary".to_string(),
            ),
        }
    }
    // A missing /Root target is reported once by the generic
    // dangling-reference walk over the trailer below.

    // Reference integrity + per-object stream invariants.
    let mut reported_refs: HashSet<(Option<u32>, u32, u16)> = HashSet::new();
    let object_keys: Vec<(u32, u16)> = doc.objects.keys().copied().collect();
    for key in &object_keys {
        let (owner_id, _) = *key;
        let object = doc.objects[key].clone();
        collect_reference_errors(doc, &object.value, Some(owner_id), 0, &mut reported_refs);
        if object.stream_range.is_some() {
            check_stream_object(doc, &object);
        }
        check_dict_semantics(doc, &object.value, Some(owner_id), 0);
    }
    for trailer in doc.trailers.clone() {
        collect_reference_errors(doc, &trailer, None, 0, &mut reported_refs);
    }

    // Page tree count.

    check_page_tree(doc, root_ref)
}

fn collect_reference_errors(
    doc: &mut Document<'_>,
    obj: &PdfObject,
    owner: Option<u32>,
    depth: usize,
    reported: &mut HashSet<(Option<u32>, u32, u16)>,
) {
    if depth > MAX_PARSE_DEPTH {
        return;
    }
    match obj {
        PdfObject::Ref(id, generation) => {
            if !doc.objects.contains_key(&(*id, *generation))
                && reported.insert((owner, *id, *generation))
            {
                // ISO 32000 treats a reference to an undefined object as
                // null, so a dangling reference inside an ordinary object
                // is a warning. Trailer references (/Root, /Info) are
                // structural requirements of the file itself and stay
                // errors.
                let message = format!("reference to missing object {id} {generation} R");
                if owner.is_none() {
                    doc.error("dangling-reference", "indirect references", owner, message);
                } else {
                    doc.warning("dangling-reference", "indirect references", owner, message);
                }
            }
        }
        PdfObject::Array(items) => {
            for item in items {
                collect_reference_errors(doc, item, owner, depth + 1, reported);
            }
        }
        PdfObject::Dict(entries) => {
            for (key, value) in entries {
                // /Prev and /XRefStm are byte offsets, not references; they
                // are integers, so no special handling is required here.
                let _ = key;
                collect_reference_errors(doc, value, owner, depth + 1, reported);
            }
        }
        _ => {}
    }
}

fn check_stream_object(doc: &mut Document<'_>, object: &IndirectObject) {
    let Some((start, _range_end)) = object.stream_range else {
        return;
    };
    match doc.dict_get(&object.value, "Length") {
        Some(length_obj) => match doc.resolve(length_obj).clone() {
            PdfObject::Int(declared) => {
                // /Length is authoritative: the data ends exactly that many
                // bytes after the stream start, even when the data contains
                // "endstream" bytes or ends with CR/LF. After the declared
                // data there must come an optional single EOL separator
                // followed by `endstream`; anything else means the declared
                // length does not describe the bytes present.
                let data_end = usize::try_from(declared)
                    .ok()
                    .and_then(|len| start.checked_add(len));
                match data_end {
                    Some(data_end) if data_end <= doc.bytes.len() => {
                        let suffix = &doc.bytes[data_end..];
                        let after_eol = if suffix.starts_with(b"\r\n") {
                            &suffix[2..]
                        } else if suffix.starts_with(b"\n") || suffix.starts_with(b"\r") {
                            &suffix[1..]
                        } else {
                            suffix
                        };
                        if after_eol.starts_with(b"endstream") {
                            if after_eol.len() == suffix.len() {
                                doc.warning(
                                    "stream-eol-missing",
                                    "streams",
                                    Some(object.id),
                                    "stream data is not followed by an EOL before endstream"
                                        .to_string(),
                                );
                            }
                        } else {
                            doc.error(
                                "stream-length-mismatch",
                                "streams",
                                Some(object.id),
                                format!(
                                    "stream /Length is {declared} but the bytes after the declared data do not end with endstream"
                                ),
                            );
                        }
                    }
                    _ => doc.error(
                        "stream-length-mismatch",
                        "streams",
                        Some(object.id),
                        format!(
                            "stream /Length is {declared} but only {} bytes remain in the file",
                            doc.bytes.len() - start
                        ),
                    ),
                }
            }
            _ => doc.error(
                "stream-length-invalid",
                "streams",
                Some(object.id),
                "stream /Length does not resolve to an integer".to_string(),
            ),
        },
        None => doc.error(
            "stream-length-invalid",
            "streams",
            Some(object.id),
            "stream dictionary is missing /Length".to_string(),
        ),
    }
    let filters = filter_names(doc, &object.value);
    for filter in &filters {
        if !KNOWN_FILTERS.contains(&filter.as_str()) {
            doc.warning(
                "unknown-filter",
                "streams",
                Some(object.id),
                format!("stream uses unrecognised filter /{filter}; data was not decoded"),
            );
        }
    }
    if filters
        .iter()
        .any(|filter| filter == "FlateDecode" || filter == "Fl")
        && let Some(result) = doc.decode_stream(object)
        && let Err(err) = result
    {
        // Unsupported-filter errors are already reported as warnings above
        // for unknown names; Flate failures are genuine defects.
        let is_unsupported = err.starts_with("unsupported filter");
        if !is_unsupported {
            doc.error("stream-decode-failed", "streams", Some(object.id), err);
        }
    }
}

fn check_dict_semantics(doc: &mut Document<'_>, obj: &PdfObject, owner: Option<u32>, depth: usize) {
    if depth > MAX_PARSE_DEPTH {
        return;
    }
    match obj {
        PdfObject::Dict(entries) => {
            if entries.iter().any(|(name, _)| name == "ColorSpace") {
                check_colorspace_value(doc, entries, owner);
            }
            if doc.get_name(obj, "Type").as_deref() == Some("Font") {
                check_font(doc, obj, owner);
            }
            for (_, value) in entries {
                check_dict_semantics(doc, value, owner, depth + 1);
            }
        }
        PdfObject::Array(items) => {
            for item in items {
                check_dict_semantics(doc, item, owner, depth + 1);
            }
        }
        _ => {}
    }
}

fn check_colorspace_value(
    doc: &mut Document<'_>,
    entries: &[(String, PdfObject)],
    owner: Option<u32>,
) {
    let Some((_, value)) = entries.iter().find(|(name, _)| name == "ColorSpace") else {
        return;
    };
    let resolved = doc.resolve(value).clone();
    match &resolved {
        PdfObject::Dict(inner) => {
            // A resource dictionary mapping names to color space specs.
            for (name, spec) in inner {
                if !is_valid_colorspace_spec(doc, spec, 0) {
                    doc.error(
                        "colorspace-invalid",
                        "color spaces",
                        owner,
                        format!("color space entry /{name} is not a valid color space"),
                    );
                }
            }
        }
        spec => {
            if !is_valid_colorspace_spec(doc, spec, 0) {
                doc.error(
                    "colorspace-invalid",
                    "color spaces",
                    owner,
                    "value of /ColorSpace is not a valid color space".to_string(),
                );
            }
        }
    }
}

fn is_valid_colorspace_spec(doc: &Document<'_>, spec: &PdfObject, depth: usize) -> bool {
    if depth > 8 {
        return false;
    }
    match doc.resolve(spec) {
        PdfObject::Name(name) => KNOWN_COLORSPACES.contains(&name.as_str()),
        PdfObject::Array(items) => match items.first() {
            Some(first) => match doc.resolve(first) {
                PdfObject::Name(name) => KNOWN_COLORSPACES.contains(&name.as_str()),
                _ => false,
            },
            None => false,
        },
        PdfObject::Dict(_) => true,
        _ => false,
    }
}

fn check_font(doc: &mut Document<'_>, font_obj: &PdfObject, owner: Option<u32>) {
    let subtype = doc.get_name(font_obj, "Subtype");
    let Some(subtype) = subtype else {
        doc.error(
            "font-subtype-invalid",
            "fonts",
            owner,
            "font dictionary is missing /Subtype".to_string(),
        );
        return;
    };
    if !KNOWN_FONT_SUBTYPES.contains(&subtype.as_str()) {
        doc.error(
            "font-subtype-invalid",
            "fonts",
            owner,
            format!("font dictionary has unknown /Subtype /{subtype}"),
        );
        return;
    }
    match subtype.as_str() {
        "Type0" => {
            let descendants_ok = match doc
                .dict_get(font_obj, "DescendantFonts")
                .map(|value| doc.resolve(value).clone())
            {
                Some(PdfObject::Array(items)) if !items.is_empty() => items.iter().all(|item| {
                    matches!(
                        doc.get_name(item, "Subtype").as_deref(),
                        Some("CIDFontType0" | "CIDFontType2")
                    )
                }),
                _ => false,
            };
            if !descendants_ok {
                doc.error(
                    "descendant-font-missing",
                    "fonts",
                    owner,
                    "Type0 font /DescendantFonts is missing, empty, or not CIDFont dictionaries"
                        .to_string(),
                );
            }
            if doc.dict_get(font_obj, "ToUnicode").is_none() {
                doc.warning(
                    "tounicode-missing",
                    "fonts",
                    owner,
                    "Type0 font has no /ToUnicode CMap; text extraction may be lossy".to_string(),
                );
            }
        }
        "Type3" => {
            for required in ["CharProcs", "Encoding", "FontMatrix", "FontBBox"] {
                if doc.dict_get(font_obj, required).is_none() {
                    doc.error(
                        "font-field-missing",
                        "fonts",
                        owner,
                        format!("Type3 font is missing required /{required}"),
                    );
                }
            }
        }
        "CIDFontType0" | "CIDFontType2" | "TrueType" | "Type1" | "MMType1" => {
            check_font_descriptor(doc, font_obj, owner, &subtype);
        }
        _ => {}
    }
}

fn check_font_descriptor(
    doc: &mut Document<'_>,
    font_obj: &PdfObject,
    owner: Option<u32>,
    subtype: &str,
) {
    let Some(descriptor) = doc.dict_get(font_obj, "FontDescriptor").cloned() else {
        // Simple fonts may omit the descriptor entirely, but a CIDFont
        // without one cannot describe its embedded program.
        if subtype.starts_with("CIDFont") {
            doc.error(
                "font-descriptor-missing",
                "fonts",
                owner,
                format!("{subtype} font has no /FontDescriptor"),
            );
        }
        return;
    };
    for (required, severity) in [
        ("FontName", StructureSeverity::Error),
        ("Flags", StructureSeverity::Error),
        ("FontBBox", StructureSeverity::Error),
        ("ItalicAngle", StructureSeverity::Warning),
        ("Ascent", StructureSeverity::Warning),
        ("Descent", StructureSeverity::Warning),
        ("CapHeight", StructureSeverity::Warning),
        ("StemV", StructureSeverity::Warning),
    ] {
        if doc.dict_get(&descriptor, required).is_none() {
            let message = format!("font descriptor is missing /{required}");
            match severity {
                StructureSeverity::Error => {
                    doc.error("font-descriptor-missing-field", "fonts", owner, message)
                }
                StructureSeverity::Warning => {
                    doc.warning("font-descriptor-missing-field", "fonts", owner, message)
                }
            }
        }
    }
    if let Some(bbox) = doc.dict_get(&descriptor, "FontBBox") {
        let valid = match doc.resolve(bbox) {
            PdfObject::Array(items) => {
                items.len() == 4
                    && items.iter().all(|item| {
                        matches!(doc.resolve(item), PdfObject::Int(_) | PdfObject::Real(_))
                    })
            }
            _ => false,
        };
        if !valid {
            doc.error(
                "font-descriptor-missing-field",
                "fonts",
                owner,
                "font descriptor /FontBBox is not an array of four numbers".to_string(),
            );
        }
    }
    let has_font_file = ["FontFile", "FontFile2", "FontFile3"]
        .iter()
        .any(|key| doc.dict_get(&descriptor, key).is_some());
    if !has_font_file {
        // Non-embedded fonts are legal ISO 32000; embedded programs are a
        // project expectation for interchange, so this is a warning for
        // every subtype rather than an error.
        doc.warning(
            "font-file-missing",
            "fonts",
            owner,
            format!("{subtype} font descriptor references no embedded font program"),
        );
    }
}

fn check_page_tree(doc: &mut Document<'_>, root_ref: Option<(u32, u16)>) -> Option<usize> {
    let root_key = root_ref?;
    let root_obj = doc.objects.get(&root_key)?.clone();
    if doc.dict_get(&root_obj.value, "Pages").is_none() {
        doc.error(
            "pages-missing",
            "page tree",
            Some(root_key.0),
            "document catalog has no /Pages".to_string(),
        );
        return None;
    }
    let pages_ref = doc.dict_get(&root_obj.value, "Pages")?.clone();
    let mut visited: HashSet<(u32, u16)> = HashSet::new();
    let leaves = count_page_leaves(doc, &pages_ref, &mut visited, 0);
    Some(leaves)
}

/// Count page leaves under `node`, verifying every /Pages node's /Count
/// against its subtree leaf total.
fn count_page_leaves(
    doc: &mut Document<'_>,
    node: &PdfObject,
    visited: &mut HashSet<(u32, u16)>,
    depth: usize,
) -> usize {
    let key = match node {
        PdfObject::Ref(id, generation) => Some((*id, *generation)),
        _ => None,
    };
    if depth > 200 {
        doc.error(
            "page-tree-invalid",
            "page tree",
            key.map(|k| k.0),
            "page tree exceeds the maximum checked depth".to_string(),
        );
        return 0;
    }
    if let Some(key) = key
        && !visited.insert(key)
    {
        doc.error(
            "page-tree-cycle",
            "page tree",
            Some(key.0),
            "page tree revisits a node".to_string(),
        );
        return 0;
    }
    let kind = doc.get_name(node, "Type").unwrap_or_default();
    if kind == "Page" {
        return 1;
    }
    let is_pages = kind == "Pages" || (kind.is_empty() && doc.dict_get(node, "Kids").is_some());
    if !is_pages {
        if kind.is_empty() {
            doc.error(
                "page-tree-invalid",
                "page tree",
                key.map(|k| k.0),
                "page tree node has neither /Type /Page nor /Kids".to_string(),
            );
        } else {
            doc.error(
                "page-tree-invalid",
                "page tree",
                key.map(|k| k.0),
                format!("page tree node has unexpected /Type /{kind}"),
            );
        }
        return 0;
    }
    let kids: Vec<PdfObject> = match doc
        .dict_get(node, "Kids")
        .map(|value| doc.resolve(value).clone())
    {
        Some(PdfObject::Array(items)) => items,
        _ => {
            doc.error(
                "pages-missing",
                "page tree",
                key.map(|k| k.0),
                "/Pages node has no /Kids array".to_string(),
            );
            return 0;
        }
    };
    let mut total = 0usize;
    for kid in &kids {
        total += count_page_leaves(doc, kid, visited, depth + 1);
    }
    match doc.get_int(node, "Count") {
        Some(declared) if declared >= 0 && declared as usize == total => {}
        Some(declared) => doc.error(
            "pages-count-mismatch",
            "page tree",
            key.map(|k| k.0),
            format!("/Pages /Count is {declared} but its subtree has {total} page leaves"),
        ),
        None => doc.error(
            "pages-count-mismatch",
            "page tree",
            key.map(|k| k.0),
            "/Pages node is missing /Count".to_string(),
        ),
    }
    total
}

/// Validate PDF file-structure invariants (ISO 32000) for `bytes`.
///
/// Supports classic cross-reference tables, cross-reference streams,
/// object streams, and incremental `/Prev` chains. Encrypted documents
/// are reported, not decrypted. Passing this validator does not by itself
/// establish standards conformance; see the module documentation.
pub fn validate_pdf_iso32000(bytes: &[u8]) -> Iso32000Report {
    let mut findings: Vec<StructureFinding> = Vec::new();
    let mut push = |severity: StructureSeverity, code: &str, clause: &str, message: String| {
        if findings.len() < MAX_FINDINGS {
            findings.push(StructureFinding {
                severity,
                code: code.to_string(),
                clause: clause.to_string(),
                object: None,
                message,
            });
        }
    };

    // File header (ISO 32000-2, 7.5.2).
    let pdf_version = if bytes.starts_with(b"%PDF-") && bytes.len() >= 8 {
        let version = String::from_utf8_lossy(&bytes[5..8]).into_owned();
        let well_formed = version.chars().enumerate().all(|(idx, ch)| {
            if idx == 1 {
                ch == '.'
            } else {
                ch.is_ascii_digit()
            }
        });
        let supported = version == "2.0"
            || (version.starts_with("1.") && version[2..].chars().all(|ch| ch.is_ascii_digit()));
        if !well_formed || !supported {
            push(
                StructureSeverity::Error,
                "invalid-version",
                "file header",
                format!("unsupported PDF version {version:?}"),
            );
        }
        Some(version)
    } else {
        push(
            StructureSeverity::Error,
            "missing-header",
            "file header",
            "missing %PDF- header".to_string(),
        );
        None
    };
    // Recommended binary comment on the second line.
    let second_line = bytes
        .iter()
        .position(|b| *b == b'\n')
        .and_then(|idx| bytes.get(idx + 1..))
        .map(|rest| {
            let end = rest
                .iter()
                .position(|b| *b == b'\n' || *b == b'\r')
                .unwrap_or(rest.len());
            &rest[..end.min(rest.len())]
        });
    let has_binary_comment =
        second_line.is_some_and(|line| line.starts_with(b"%") && line.iter().any(|b| *b > 127));
    if pdf_version.is_some() && !has_binary_comment {
        push(
            StructureSeverity::Warning,
            "missing-binary-comment",
            "file header",
            "second line is not a binary comment marker".to_string(),
        );
    }

    let trimmed_end = bytes.iter().rposition(|b| !b.is_ascii_whitespace());
    if !trimmed_end.is_some_and(|end| bytes[..=end].ends_with(b"%%EOF")) {
        push(
            StructureSeverity::Error,
            "missing-eof",
            "file structure",
            "missing %%EOF marker at end of file".to_string(),
        );
    }

    let mut page_count: Option<usize> = None;
    let mut object_count = 0usize;
    let mut stream_count = 0usize;

    let startxref = find_last_subslice(bytes, b"startxref").and_then(|pos| {
        let after = &bytes[pos + b"startxref".len()..];
        let digits: Vec<u8> = after
            .iter()
            .skip_while(|b| b.is_ascii_whitespace())
            .take_while(|b| b.is_ascii_digit())
            .copied()
            .collect();
        std::str::from_utf8(&digits)
            .ok()
            .and_then(|s| s.parse::<usize>().ok())
    });
    match startxref {
        None => push(
            StructureSeverity::Error,
            "missing-startxref",
            "cross-reference",
            "missing or invalid startxref offset".to_string(),
        ),
        Some(offset) => {
            let mut walk = XrefWalk {
                bytes,
                findings: Vec::new(),
            };
            let (table, trailers) = walk.resolve_chain(offset);
            findings.extend(walk.findings);
            let covered_max = table.covered_max;
            let mut materialise_findings: Vec<StructureFinding> = Vec::new();
            let objects = materialise_objects(bytes, &table, &mut materialise_findings);
            findings.extend(materialise_findings);
            object_count = objects.len();
            stream_count = objects
                .values()
                .filter(|object| object.stream_range.is_some())
                .count();
            let mut doc = Document {
                bytes,
                objects,
                trailers,
                findings: Vec::new(),
            };
            page_count = run_checks(&mut doc, covered_max);
            findings.extend(doc.findings);
        }
    }

    Iso32000Report {
        valid: findings
            .iter()
            .all(|finding| finding.severity != StructureSeverity::Error),
        pdf_version,
        byte_len: bytes.len(),
        object_count,
        stream_count,
        page_count,
        findings,
    }
}

#[cfg(test)]
mod xref_filter_tests {
    use super::*;

    fn parse(data: &[u8]) -> Result<Vec<i64>, String> {
        let dict = Parser::new(data, 0).parse_value(0).unwrap();
        Ok(xref_filters(&dict)?
            .iter()
            .map(|(_, p)| p.predictor)
            .collect())
    }

    #[test]
    fn direct_parameters_follow_filter_positions() {
        assert_eq!(parse(b"<< /Filter /Fl /DecodeParms << /Extra [<< /A 1 >>] /Predictor 12 /Colors 1 /BitsPerComponent 8 /Columns 1 >> >>").unwrap(), [12]);
        assert_eq!(parse(b"<<>>").unwrap(), Vec::<i64>::new());
        assert_eq!(parse(b"<< /Filter /FlateDecode >>").unwrap(), [1]);
        assert_eq!(
            parse(b"<< /Filter /FlateDecode /DecodeParms << /Predictor 2 >> >>").unwrap(),
            [2]
        );
        assert_eq!(
            parse(b"<< /Filter [/AHx /Fl] /DecodeParms [null << /Predictor 12 >>] >>").unwrap(),
            [1, 12]
        );
    }

    #[test]
    fn invalid_parameters_do_not_silently_use_defaults() {
        for dict in [
            "<< /Filter /Fl /DecodeParms << /Extra [<< /Item 1 0 R >>] >> >>",
            "<< /Filter [/Fl] /DecodeParms [<< /Extra << /Items [2 0 R] >> >>] >>",
            "<< /Filter /Fl /DecodeParms << /Predictor 2.5 >> >>",
            "<< /Filter /Fl /DecodeParms << /Columns (7) >> >>",
            "<< /Filter /Fl /DecodeParms << /Colors true >> >>",
            "<< /Filter /Fl /DecodeParms << /BitsPerComponent /Eight >> >>",
            "<< /Filter 1 0 R >>",
            "<< /Filter [1 0 R] >>",
            "<< /Filter [] >>",
            "<< /Filter /Fl /DecodeParms 2 0 R >>",
            "<< /Filter /Fl /DecodeParms << /Columns 3 0 R >> >>",
            "<< /Filter [/Fl] /DecodeParms [2 0 R] >>",
            "<< /Filter [/Fl] /DecodeParms [] >>",
            "<< /Filter [/Fl] /DecodeParms [null null] >>",
            "<< /Filter /Fl /DecodeParms [null] >>",
            "<< /Filter [/Fl] /DecodeParms <<>> >>",
        ] {
            assert!(parse(dict.as_bytes()).is_err(), "{dict}");
        }
    }
}
