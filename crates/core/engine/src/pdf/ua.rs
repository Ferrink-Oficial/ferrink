//! Restricted text tagging. Reject any ambiguous mapping to painted runs.
use super::{DisplayList, DrawOp, ErrorCode, PipelineStage, RenderError, format_pdf_text_string};
use crate::semantics::SemanticNode;
use skrifa::MetadataProvider;
use std::fmt::Write;

fn unsupported() -> RenderError {
    RenderError::new(
        ErrorCode::UnsupportedFeature,
        PipelineStage::Serialization,
        "PDF/UA-1 candidate requires a title, language and source-ordered plain headings and paragraphs",
        vec![],
    )
}

fn language(value: Option<&str>) -> Result<&str, RenderError> {
    value
        .filter(|s| {
            let mut parts = s.split('-');
            parts.next().is_some_and(|p| {
                (2..=3).contains(&p.len()) && p.bytes().all(|b| b.is_ascii_alphabetic())
            }) && parts
                .all(|p| (1..=8).contains(&p.len()) && p.bytes().all(|b| b.is_ascii_alphanumeric()))
        })
        .ok_or_else(unsupported)
}

pub(super) fn build(
    source: &SemanticNode,
    display: &DisplayList,
    fonts: &crate::fonts::FontCatalog,
    pages: &[usize],
    objects: &mut Vec<Vec<u8>>,
) -> Result<String, RenderError> {
    let title = display
        .title
        .as_deref()
        .filter(|t| !t.trim().is_empty() && !t.chars().any(char::is_control))
        .ok_or_else(unsupported)?;
    language(display.lang.as_deref())?;
    let body = source
        .children
        .iter()
        .find(|n| n.tag == "html")
        .and_then(|n| n.children.iter().find(|n| n.tag == "body"))
        .ok_or_else(unsupported)?;
    let root = objects.len() + 1;
    let document = root + 1;
    let parent = root + 2;
    objects.resize(root + 2, Vec::new());
    let mut blocks = Vec::new();
    let mut children = String::new();
    let mut level = 0;
    for node in &body.children {
        let role = node.role.ok_or_else(unsupported)?;
        if let Some(n) = role.strip_prefix('H').and_then(|n| n.parse::<usize>().ok()) {
            if n > level + 1 {
                return Err(unsupported());
            }
            level = n;
        } else if role != "P" {
            return Err(unsupported());
        }
        let lang = language(node.lang.as_deref())?;
        let mut text = String::new();
        for child in &node.children {
            text.extend(
                child
                    .text
                    .as_ref()
                    .ok_or_else(unsupported)?
                    .chars()
                    .filter(|c| !c.is_whitespace()),
            );
        }
        if text.is_empty() {
            return Err(unsupported());
        }
        let id = objects.len() + 1;
        objects.push(Vec::new());
        let _ = write!(children, "{id} 0 R ");
        blocks.push((id, role, lang, text, String::new()));
    }
    if blocks.is_empty() {
        return Err(unsupported());
    }
    let mut index = 0;
    let mut offset = 0;
    let mut has_ink = false;
    let mut nums = String::new();
    for (page_idx, page) in display.pages.iter().enumerate() {
        let _ = write!(nums, "{page_idx} [");
        let mut occupied: Vec<(f32, f32, f32, f32)> = Vec::new();
        let mut mcid = 0usize;
        for op in &page.ops {
            let DrawOp::TextRun {
                glyphs,
                font_id,
                color,
                x_pt,
                baseline_y_pt,
                font_size_pt,
                margin_artifact,
                ..
            } = op
            else {
                return Err(unsupported());
            };
            // This subset allows only black text on an unpainted white page.
            // Other paint and transparency are rejected by the DrawOp check above.
            if color.r != 0.0
                || color.g != 0.0
                || color.b != 0.0
                || !x_pt.is_finite()
                || !baseline_y_pt.is_finite()
                || !font_size_pt.is_finite()
                || *font_size_pt < 6.0
                || *x_pt < 0.0
                || *x_pt >= page.width_pt
                || *baseline_y_pt <= 0.0
                || *baseline_y_pt >= page.height_pt
            {
                return Err(unsupported());
            }
            if glyphs.is_empty() {
                return Err(unsupported());
            }
            // Bound the logical run and reject overlapping line bands. This does
            // not prove the glyph outlines are legible or entirely on the page.
            let mut cursor = *x_pt;
            let mut left = cursor;
            let mut right = cursor;
            let face = fonts.get(*font_id).ok_or_else(unsupported)?;
            let font = skrifa::FontRef::new(&face.bytes).map_err(|_| unsupported())?;
            let metrics = font.glyph_metrics(
                skrifa::instance::Size::unscaled(),
                skrifa::instance::LocationRef::default(),
            );
            for g in glyphs {
                if margin_artifact.is_none() && g.unicode.chars().any(|c| !c.is_whitespace() && !c.is_control()
                    && !matches!(c as u32, 0x00ad | 0x034f | 0x061c | 0x115f..=0x1160 | 0x17b4..=0x17b5 | 0x180b..=0x180f | 0x200b..=0x200f | 0x202a..=0x202e | 0x2060..=0x206f | 0x3164 | 0xfe00..=0xfe0f | 0xfeff | 0xffa0 | 0x1bca0..=0x1bca3 | 0x1d173..=0x1d17a | 0xe0000..=0xe0fff))
                    && let Some(b) = metrics.bounds(skrifa::GlyphId::from(g.glyph_id))
                    && b.x_max > b.x_min && b.y_max > b.y_min {
                    has_ink = true;
                }
                if !g.x_advance_pt.is_finite()
                    || !g.y_advance_pt.is_finite()
                    || !g.x_offset_pt.is_finite()
                    || !g.y_offset_pt.is_finite()
                    || g.y_advance_pt != 0.0
                    || g.y_offset_pt.abs() > *font_size_pt
                {
                    return Err(unsupported());
                }
                left = left.min(cursor + g.x_offset_pt);
                cursor += g.x_advance_pt;
                right = right.max(cursor + g.x_offset_pt);
            }
            let bottom = *baseline_y_pt - *font_size_pt * 0.3;
            let top = *baseline_y_pt + *font_size_pt;
            if left < 0.0
                || right > page.width_pt
                || bottom < 0.0
                || top > page.height_pt
                || occupied
                    .iter()
                    .any(|(l, b, r, t)| left < *r && right > *l && bottom < *t && top > *b)
            {
                return Err(unsupported());
            }
            occupied.push((left, bottom, right, top));
            if margin_artifact.is_some() {
                continue;
            }
            let (id, _, _, text, kids) = blocks.get_mut(index).ok_or_else(unsupported)?;
            for c in glyphs
                .iter()
                .flat_map(|g| g.unicode.chars())
                .filter(|c| !c.is_whitespace())
            {
                if !text[offset..].starts_with(c) {
                    return Err(unsupported());
                }
                offset += c.len_utf8();
            }
            let _ = write!(
                kids,
                "<< /Type /MCR /Pg {} 0 R /MCID {mcid} >> ",
                pages[page_idx]
            );
            let _ = write!(nums, "{id} 0 R ");
            mcid += 1;
            if offset == text.len() {
                if !has_ink {
                    return Err(unsupported());
                }
                has_ink = false;
                index += 1;
                offset = 0;
            }
        }
        nums.push_str("] ");
    }
    if index != blocks.len() {
        return Err(unsupported());
    }
    for (id, role, lang, _, kids) in blocks {
        objects[id - 1] = format!(
            "<< /Type /StructElem /S /{role} /P {document} 0 R /Lang {} /K [{kids}] >>",
            format_pdf_text_string(lang)
        )
        .into_bytes();
    }
    objects[root - 1] =
        format!("<< /Type /StructTreeRoot /K {document} 0 R /ParentTree {parent} 0 R >>")
            .into_bytes();
    objects[document - 1] =
        format!("<< /Type /StructElem /S /Document /P {root} 0 R /K [{children}] >>").into_bytes();
    objects[parent - 1] = format!("<< /Nums [{nums}] >>").into_bytes();
    let meta = objects.len() + 1;
    let title = title
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;");
    let xml = format!(
        r#"<x:xmpmeta xmlns:x="adobe:ns:meta/"><rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#"><rdf:Description rdf:about="" xmlns:pdfuaid="http://www.aiim.org/pdfua/ns/id/" xmlns:dc="http://purl.org/dc/elements/1.1/"><pdfuaid:part>1</pdfuaid:part><dc:title><rdf:Alt><rdf:li xml:lang="x-default">{title}</rdf:li></rdf:Alt></dc:title></rdf:Description></rdf:RDF></x:xmpmeta>"#
    );
    objects.push(
        format!(
            "<< /Type /Metadata /Subtype /XML /Length {} >>\nstream\n{xml}\nendstream",
            xml.len()
        )
        .into_bytes(),
    );
    Ok(format!(
        " /StructTreeRoot {root} 0 R /MarkInfo << /Marked true >> /ViewerPreferences << /DisplayDocTitle true >> /Metadata {meta} 0 R"
    ))
}
