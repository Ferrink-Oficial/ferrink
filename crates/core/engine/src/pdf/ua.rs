//! Restricted text tagging. Reject any ambiguous mapping to painted runs.
use super::{DisplayList, DrawOp, ErrorCode, PipelineStage, RenderError, format_pdf_text_string};
use crate::fragment::LinkTarget;
use crate::semantics::SemanticNode;
use skrifa::MetadataProvider;
use std::fmt::Write;

pub(super) struct AnnotationBinding {
    pub parent_key: usize,
    pub label: String,
}
pub(super) struct TagInfo {
    pub catalog: String,
    pub annotations: Vec<Vec<AnnotationBinding>>,
}

fn target(href: &str) -> Result<LinkTarget, RenderError> {
    let href = href.trim();
    if href.is_empty()
        || href
            .chars()
            .any(|c| c.is_control() || c.is_whitespace() || c == '\\')
    {
        return Err(unsupported());
    }
    if let Some(fragment) = href.strip_prefix('#') {
        return if fragment.is_empty() {
            Err(unsupported())
        } else {
            Ok(LinkTarget::Internal(fragment.to_string()))
        };
    }
    let Some(rest) = href.strip_prefix("https://") else {
        return Err(unsupported());
    };
    let bytes = href.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if b == b'%' {
            if i + 2 >= bytes.len()
                || !bytes[i + 1].is_ascii_hexdigit()
                || !bytes[i + 2].is_ascii_hexdigit()
            {
                return Err(unsupported());
            }
            i += 3;
            continue;
        }
        if !b.is_ascii_alphanumeric() && !b"-._~:/?#[]@!$&'()*+,;=".contains(&b) {
            return Err(unsupported());
        }
        i += 1;
    }
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    let (host, port) = authority
        .split_once(':')
        .map_or((authority, None), |(h, p)| (h, Some(p)));
    if host.is_empty()
        || host.split('.').any(|label| {
            label.is_empty()
                || !label
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-')
                || label.starts_with('-')
                || label.ends_with('-')
        })
        || port.is_some_and(|p| {
            p.is_empty() || !p.bytes().all(|b| b.is_ascii_digit()) || p.parse::<u16>().is_err()
        })
    {
        return Err(unsupported());
    }
    Ok(LinkTarget::Uri(href.to_string()))
}

struct LinkBlock {
    id: usize,
    target: LinkTarget,
    label: String,
    lang: String,
}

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

fn count_ids(node: &SemanticNode, target: &str) -> usize {
    usize::from(node.id.as_deref() == Some(target))
        + node
            .children
            .iter()
            .map(|child| count_ids(child, target))
            .sum::<usize>()
}

pub(super) fn build(
    source: &SemanticNode,
    display: &DisplayList,
    fonts: &crate::fonts::FontCatalog,
    pages: &[usize],
    annotation_ids: &[Vec<usize>],
    objects: &mut Vec<Vec<u8>>,
) -> Result<TagInfo, RenderError> {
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
        let id = objects.len() + 1;
        objects.push(Vec::new());
        let _ = write!(children, "{id} 0 R ");
        let mut text = String::new();
        let mut link = None;
        let content = if node.children.len() == 1 && node.children[0].tag == "a" {
            let anchor = &node.children[0];
            let link_lang = language(anchor.lang.as_deref())?.to_string();
            let href = target(anchor.href.as_deref().ok_or_else(unsupported)?)?;
            if let LinkTarget::Internal(id) = &href
                && (count_ids(source, id) != 1
                    || display
                        .destinations
                        .iter()
                        .filter(|dest| &dest.id == id)
                        .count()
                        != 1)
            {
                return Err(unsupported());
            }
            let mut label = String::new();
            for child in &anchor.children {
                label.push_str(child.text.as_deref().ok_or_else(unsupported)?);
            }
            if label.trim().is_empty() || label.chars().any(char::is_control) {
                return Err(unsupported());
            }
            let link_id = objects.len() + 1;
            objects.push(Vec::new());
            link = Some(LinkBlock {
                id: link_id,
                target: href,
                label,
                lang: link_lang,
            });
            &anchor.children
        } else {
            &node.children
        };
        for child in content {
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
        blocks.push((id, role, lang, text, String::new(), link));
    }
    if blocks.is_empty() {
        return Err(unsupported());
    }
    let mut index = 0;
    let mut offset = 0;
    let mut has_ink = false;
    let mut nums = String::new();
    let mut annotation_bindings: Vec<Vec<Option<AnnotationBinding>>> = display
        .pages
        .iter()
        .map(|page| (0..page.links.len()).map(|_| None).collect())
        .collect();
    let mut annotation_parents = String::new();
    let mut next_parent = display.pages.len();
    for (page_idx, page) in display.pages.iter().enumerate() {
        let _ = write!(nums, "{page_idx} [");
        let mut occupied: Vec<(f32, f32, f32, f32)> = Vec::new();
        let mut mcid = 0usize;
        let mut underline: Option<(f32, f32, f32, f32)> = None;
        for op in &page.ops {
            if let DrawOp::StrokeLine {
                x1_pt,
                y1_pt,
                x2_pt,
                y2_pt,
                width_pt,
                color,
            } = op
            {
                let (x, end, y, thickness) = underline.take().ok_or_else(unsupported)?;
                if color.r != 0.0
                    || color.g != 0.0
                    || color.b != 0.0
                    || (x1_pt - x).abs() > 0.01
                    || (x2_pt - end).abs() > 0.1
                    || (y1_pt - y).abs() > 0.01
                    || (y2_pt - y).abs() > 0.01
                    || (width_pt - thickness).abs() > 0.01
                {
                    return Err(unsupported());
                }
                continue;
            }
            underline = None;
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
            let (id, _, _, text, kids, link_block) =
                blocks.get_mut(index).ok_or_else(unsupported)?;
            if link_block.is_some() && offset != 0 {
                return Err(unsupported());
            }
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
            if let Some(link) = link_block {
                // Only one complete line/run can be bound to an annotation.
                if offset != text.len() {
                    return Err(unsupported());
                }
                let candidates: Vec<_> = page
                    .links
                    .iter()
                    .enumerate()
                    .filter(|(_, annotation)| {
                        annotation.target == link.target
                            && annotation.x1_pt.is_finite()
                            && annotation.x2_pt.is_finite()
                            && annotation.y1_pt.is_finite()
                            && annotation.y2_pt.is_finite()
                            && (annotation.x1_pt - *x_pt).abs() < 0.1
                            && (annotation.x2_pt - cursor).abs() < 0.1
                            && annotation.y1_pt <= *baseline_y_pt
                            && annotation.y2_pt >= *baseline_y_pt
                            && annotation.x1_pt >= 0.0
                            && annotation.x2_pt <= page.width_pt
                            && annotation.y1_pt >= 0.0
                            && annotation.y2_pt <= page.height_pt
                            && annotation.x2_pt > annotation.x1_pt
                            && annotation.y2_pt > annotation.y1_pt
                    })
                    .map(|(i, _)| i)
                    .collect();
                if candidates.len() != 1 {
                    return Err(unsupported());
                }
                let annotation_index = candidates[0];
                if annotation_bindings[page_idx][annotation_index].is_some() {
                    return Err(unsupported());
                }
                underline = Some((
                    *x_pt,
                    cursor,
                    *baseline_y_pt - *font_size_pt * 0.12,
                    (*font_size_pt * 0.07).max(0.5),
                ));
                let annotation_id = annotation_ids[page_idx][annotation_index];
                let key = next_parent;
                next_parent += 1;
                annotation_bindings[page_idx][annotation_index] = Some(AnnotationBinding {
                    parent_key: key,
                    label: link.label.clone(),
                });
                let _ = write!(annotation_parents, "{key} {} 0 R ", link.id);
                let _ = write!(kids, "{} 0 R ", link.id);
                objects[link.id - 1] = format!("<< /Type /StructElem /S /Link /P {id} 0 R /Pg {} 0 R /Lang {} /K [<< /Type /MCR /Pg {} 0 R /MCID {mcid} >> << /Type /OBJR /Pg {} 0 R /Obj {annotation_id} 0 R >>] >>", pages[page_idx], format_pdf_text_string(&link.lang), pages[page_idx], pages[page_idx]).into_bytes();
                let _ = write!(nums, "{} 0 R ", link.id);
            } else {
                let _ = write!(
                    kids,
                    "<< /Type /MCR /Pg {} 0 R /MCID {mcid} >> ",
                    pages[page_idx]
                );
                let _ = write!(nums, "{id} 0 R ");
            }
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
    for (id, role, lang, _, kids, _) in blocks {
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
    objects[parent - 1] = format!("<< /Nums [{nums}{annotation_parents}] >>").into_bytes();
    let annotations = annotation_bindings
        .into_iter()
        .map(|page| {
            page.into_iter()
                .collect::<Option<Vec<_>>>()
                .ok_or_else(unsupported)
        })
        .collect::<Result<Vec<_>, _>>()?;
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
    Ok(TagInfo {
        catalog: format!(
            " /StructTreeRoot {root} 0 R /MarkInfo << /Marked true >> /ViewerPreferences << /DisplayDocTitle true >> /Metadata {meta} 0 R"
        ),
        annotations,
    })
}
