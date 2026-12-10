//! Stage 1: Encoding detection/validation, resource limits, and HTML parsing into `ParsedDom`.

use std::fs::File;
use std::io::Read;

use encoding_rs::WINDOWS_1252;
use html5ever::{parse_document, tendril::TendrilSink};
use markup5ever_rcdom::{Handle, NodeData, RcDom};

use crate::diagnostics::{ErrorCode, PipelineStage, RenderError, SourceLocation};
use crate::options::{InputEncoding, RenderInput, RenderLimits};

/// Decoded HTML attribute.
#[derive(Debug, Clone, Eq, PartialEq)]
pub struct RawAttribute {
    pub name: String,
    pub value: String,
}

/// Owned DOM node produced by Stage 1 (`Parsing`).
#[derive(Debug, Clone, Eq, PartialEq)]
pub enum DomNodeKind {
    Document,
    Doctype {
        name: String,
    },
    Element {
        tag: String,
        attrs: Vec<RawAttribute>,
    },
    Text(String),
    Comment,
}

/// Owned DOM node with deterministic source line hint.
#[derive(Debug, Clone, Eq, PartialEq)]
pub struct DomNode {
    pub kind: DomNodeKind,
    pub line: usize,
    pub children: Vec<DomNode>,
}

/// Stage 1 intermediate representation snapshot.
#[derive(Debug, Clone, Eq, PartialEq)]
pub struct ParsedDom {
    pub detected_encoding: InputEncoding,
    pub source_label: Option<String>,
    pub base_uri: Option<String>,
    pub node_count: usize,
    pub max_depth: usize,
    pub root: DomNode,
}

/// Decodes raw input bytes and parses them into a bounded [`ParsedDom`].
pub fn parse_input(input: &RenderInput, limits: &RenderLimits) -> Result<ParsedDom, RenderError> {
    let (bytes, explicit_encoding, source_label, base_uri) = match input {
        RenderInput::HtmlBytes {
            bytes,
            encoding,
            base_uri,
        } => {
            if bytes.len() > limits.max_input_bytes {
                return Err(RenderError::new(
                    ErrorCode::LimitExceeded,
                    PipelineStage::Input,
                    format!(
                        "input HTML ({} bytes) exceeds max_input_bytes ({})",
                        bytes.len(),
                        limits.max_input_bytes
                    ),
                    Vec::new(),
                ));
            }
            (bytes.clone(), *encoding, base_uri.clone(), base_uri.clone())
        }
        RenderInput::HtmlFile { path, encoding } => {
            let file = File::open(path).map_err(|e| {
                RenderError::new(
                    ErrorCode::IoError,
                    PipelineStage::Input,
                    format!("failed to open input file {}: {e}", path.display()),
                    Vec::new(),
                )
            })?;
            let mut buf = Vec::new();
            let limit = limits.max_input_bytes.saturating_add(1) as u64;
            file.take(limit).read_to_end(&mut buf).map_err(|e| {
                RenderError::new(
                    ErrorCode::IoError,
                    PipelineStage::Input,
                    format!("failed to read input file {}: {e}", path.display()),
                    Vec::new(),
                )
            })?;
            if buf.len() > limits.max_input_bytes {
                return Err(RenderError::new(
                    ErrorCode::LimitExceeded,
                    PipelineStage::Input,
                    format!(
                        "input file {} exceeds max_input_bytes ({})",
                        path.display(),
                        limits.max_input_bytes
                    ),
                    Vec::new(),
                ));
            }
            let label = path.display().to_string();
            (buf, *encoding, Some(label.clone()), Some(label))
        }
    };

    let (html, detected_encoding) =
        decode_html_bytes(&bytes, explicit_encoding.unwrap_or(InputEncoding::Auto))?;

    if html.contains('\0') {
        return Err(RenderError::new(
            ErrorCode::InvalidInput,
            PipelineStage::Input,
            "unsupported NUL character in HTML input",
            Vec::new(),
        ));
    }

    let rc_dom = parse_document(RcDom::default(), Default::default()).one(html.as_str());
    let mut node_count = 0usize;
    let mut max_depth = 0usize;
    let line_index = TagLineIndex::new(&html, source_label.clone());
    let mut next_tag_hint = 0usize;
    let root = convert_node(
        &rc_dom.document,
        0,
        limits,
        &mut node_count,
        &mut max_depth,
        &line_index,
        &mut next_tag_hint,
    )?;

    Ok(ParsedDom {
        detected_encoding,
        source_label,
        base_uri,
        node_count,
        max_depth,
        root,
    })
}

fn decode_html_bytes(
    bytes: &[u8],
    encoding: InputEncoding,
) -> Result<(String, InputEncoding), RenderError> {
    let resolved = match encoding {
        InputEncoding::Auto => detect_encoding(bytes),
        other => other,
    };

    match resolved {
        InputEncoding::Utf8 | InputEncoding::Auto => {
            let trimmed = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes);
            let s = std::str::from_utf8(trimmed).map_err(|e| {
                RenderError::new(
                    ErrorCode::InvalidEncoding,
                    PipelineStage::Input,
                    format!("invalid UTF-8 input at byte {}: {e}", e.valid_up_to()),
                    Vec::new(),
                )
            })?;
            Ok((s.to_string(), InputEncoding::Utf8))
        }
        InputEncoding::Utf16Le => {
            let trimmed = bytes.strip_prefix(&[0xFF, 0xFE]).unwrap_or(bytes);
            decode_utf16(trimmed, true).map(|s| (s, InputEncoding::Utf16Le))
        }
        InputEncoding::Utf16Be => {
            let trimmed = bytes.strip_prefix(&[0xFE, 0xFF]).unwrap_or(bytes);
            decode_utf16(trimmed, false).map(|s| (s, InputEncoding::Utf16Be))
        }
        InputEncoding::Windows1252 => {
            let (cow, _) = WINDOWS_1252.decode_without_bom_handling(bytes);
            Ok((cow.into_owned(), InputEncoding::Windows1252))
        }
        InputEncoding::Iso88591 => {
            let s: String = bytes.iter().map(|&b| b as char).collect();
            Ok((s, InputEncoding::Iso88591))
        }
    }
}

fn decode_utf16(bytes: &[u8], little_endian: bool) -> Result<String, RenderError> {
    if !bytes.len().is_multiple_of(2) {
        return Err(RenderError::new(
            ErrorCode::InvalidEncoding,
            PipelineStage::Input,
            "UTF-16 input has an odd number of bytes",
            Vec::new(),
        ));
    }
    let units: Vec<u16> = bytes
        .chunks_exact(2)
        .map(|pair| {
            if little_endian {
                u16::from_le_bytes([pair[0], pair[1]])
            } else {
                u16::from_be_bytes([pair[0], pair[1]])
            }
        })
        .collect();
    String::from_utf16(&units).map_err(|e| {
        RenderError::new(
            ErrorCode::InvalidEncoding,
            PipelineStage::Input,
            format!("invalid UTF-16 sequence: {e}"),
            Vec::new(),
        )
    })
}

fn detect_encoding(bytes: &[u8]) -> InputEncoding {
    if bytes.starts_with(&[0xEF, 0xBB, 0xBF]) {
        return InputEncoding::Utf8;
    }
    if bytes.starts_with(&[0xFF, 0xFE]) {
        return InputEncoding::Utf16Le;
    }
    if bytes.starts_with(&[0xFE, 0xFF]) {
        return InputEncoding::Utf16Be;
    }
    let prefix_len = bytes.len().min(2048);
    let head = String::from_utf8_lossy(&bytes[..prefix_len]).to_ascii_lowercase();
    if let Some(charset) = extract_meta_charset(&head) {
        match charset.as_str() {
            "utf-8" | "utf8" => return InputEncoding::Utf8,
            "windows-1252" | "cp1252" => return InputEncoding::Windows1252,
            "iso-8859-1" | "latin1" | "latin-1" => return InputEncoding::Iso88591,
            "utf-16le" => return InputEncoding::Utf16Le,
            "utf-16be" => return InputEncoding::Utf16Be,
            _ => {}
        }
    }
    InputEncoding::Utf8
}

fn extract_meta_charset(head_lower: &str) -> Option<String> {
    let idx = head_lower.find("charset=")?;
    let rest = head_lower[idx + "charset=".len()..].trim_start();
    let unquoted = rest.trim_start_matches(['"', '\'']);
    let end = unquoted
        .find(['"', '\'', ';', '>', ' ', '\t', '\r', '\n'])
        .unwrap_or(unquoted.len());
    let value = unquoted[..end].trim();
    if value.is_empty() {
        None
    } else {
        Some(value.to_string())
    }
}

struct TagLineIndex {
    line_starts: Vec<usize>,
    html_lower: String,
    source_label: Option<String>,
}

impl TagLineIndex {
    fn new(html: &str, source_label: Option<String>) -> Self {
        let mut line_starts = vec![0];
        for (idx, b) in html.bytes().enumerate() {
            if b == b'\n' {
                line_starts.push(idx + 1);
            }
        }
        Self {
            line_starts,
            html_lower: html.to_ascii_lowercase(),
            source_label,
        }
    }

    fn find_tag_line(&self, tag: &str, hint: &mut usize) -> usize {
        let needle = format!("<{tag}");
        if let Some(pos) = self.html_lower[*hint..].find(&needle) {
            let abs = *hint + pos;
            *hint = abs + needle.len();
            self.line_at(abs)
        } else {
            1
        }
    }

    fn line_at(&self, offset: usize) -> usize {
        match self.line_starts.binary_search(&offset) {
            Ok(idx) => idx + 1,
            Err(idx) => idx,
        }
    }

    #[allow(dead_code)]
    fn location(&self, offset: usize) -> SourceLocation {
        let line = self.line_at(offset);
        let start = self
            .line_starts
            .get(line.saturating_sub(1))
            .copied()
            .unwrap_or(0);
        let col = offset.saturating_sub(start) + 1;
        let mut loc = SourceLocation::new(line, col).with_offset(offset);
        if let Some(src) = &self.source_label {
            loc = loc.with_source(src.clone());
        }
        loc
    }
}

fn convert_node(
    handle: &Handle,
    depth: usize,
    limits: &RenderLimits,
    node_count: &mut usize,
    max_depth: &mut usize,
    line_index: &TagLineIndex,
    tag_hint: &mut usize,
) -> Result<DomNode, RenderError> {
    if depth > limits.max_dom_depth {
        return Err(RenderError::new(
            ErrorCode::LimitExceeded,
            PipelineStage::Parsing,
            format!(
                "DOM nesting depth ({depth}) exceeds max_dom_depth ({})",
                limits.max_dom_depth
            ),
            Vec::new(),
        ));
    }
    *node_count += 1;
    if *node_count > limits.max_dom_nodes {
        return Err(RenderError::new(
            ErrorCode::LimitExceeded,
            PipelineStage::Parsing,
            format!(
                "DOM node count ({}) exceeds max_dom_nodes ({})",
                *node_count, limits.max_dom_nodes
            ),
            Vec::new(),
        ));
    }
    *max_depth = (*max_depth).max(depth);

    let (kind, line) = match &handle.data {
        NodeData::Document => (DomNodeKind::Document, 1),
        NodeData::Doctype { name, .. } => (
            DomNodeKind::Doctype {
                name: name.to_string(),
            },
            1,
        ),
        NodeData::Comment { .. } => (DomNodeKind::Comment, 1),
        NodeData::Text { contents } => {
            let text = contents.borrow().to_string();
            if text
                .chars()
                .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t' | '\u{000c}'))
            {
                return Err(RenderError::new(
                    ErrorCode::InvalidInput,
                    PipelineStage::Parsing,
                    "unsupported control character in HTML text",
                    Vec::new(),
                ));
            }
            (DomNodeKind::Text(text), 1)
        }
        NodeData::Element { name, attrs, .. } => {
            let tag = AsRef::<str>::as_ref(&name.local).to_ascii_lowercase();
            let line = line_index.find_tag_line(&tag, tag_hint);
            let mut raw_attrs = Vec::new();
            for attr in attrs.borrow().iter() {
                let attr_name = AsRef::<str>::as_ref(&attr.name.local).to_ascii_lowercase();
                let attr_value = attr.value.to_string();
                if attr_value
                    .chars()
                    .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
                {
                    return Err(RenderError::new(
                        ErrorCode::InvalidInput,
                        PipelineStage::Parsing,
                        format!("unsupported control character in attribute {attr_name}"),
                        Vec::new(),
                    ));
                }
                raw_attrs.push(RawAttribute {
                    name: attr_name,
                    value: attr_value,
                });
            }
            (
                DomNodeKind::Element {
                    tag,
                    attrs: raw_attrs,
                },
                line,
            )
        }
        NodeData::ProcessingInstruction { .. } => {
            return Err(RenderError::new(
                ErrorCode::UnsupportedFeature,
                PipelineStage::Parsing,
                "processing instructions are not supported",
                Vec::new(),
            ));
        }
    };

    let mut children = Vec::new();
    for child in handle.children.borrow().iter() {
        children.push(convert_node(
            child,
            depth + 1,
            limits,
            node_count,
            max_depth,
            line_index,
            tag_hint,
        )?);
    }

    Ok(DomNode {
        kind,
        line,
        children,
    })
}
