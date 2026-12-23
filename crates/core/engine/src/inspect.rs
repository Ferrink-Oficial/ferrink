//! Structured layout JSON sidecars, DisplayList SVG previews, and limited PDF screening.

use std::fmt::Write as _;

use base64::Engine as _;
use serde::{Deserialize, Serialize};

use crate::assets::ImagePixelData;
use crate::diagnostics::{Diagnostic, DiagnosticKind, PipelineStage};
use crate::draw::{DisplayList, DrawOp, PageDisplayList};
use crate::fonts::FontCatalog;
use crate::fragment::{LinkTarget, PaginatedDocument};
use crate::styles::{Color, TextAlign};
use crate::svg::{PathSegment, VectorPaint};

/// Machine-readable layout report for automated layout auditing and AI/RAG pipelines.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LayoutReport {
    pub page_count: usize,
    pub title: Option<String>,
    pub lang: Option<String>,
    pub destinations: Vec<LayoutDestination>,
    pub bookmarks: Vec<LayoutBookmark>,
    pub pages: Vec<LayoutPageReport>,
    pub diagnostics: Vec<Diagnostic>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LayoutDestination {
    pub id: String,
    pub page: usize,
    pub y_top_pt: f32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LayoutBookmark {
    pub level: u8,
    pub title: String,
    pub page: usize,
    pub y_top_pt: f32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LayoutPageReport {
    pub page: usize,
    pub width_pt: f32,
    pub height_pt: f32,
    pub elements: Vec<LayoutElementReport>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LayoutElementReport {
    pub kind: LayoutElementKind,
    /// Bounding box `[x_pt, y_top_pt, width_pt, height_pt]` in top-left page points.
    pub bbox_pt: [f32; 4],
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub font_family: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub font_size_pt: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub href: Option<String>,
}

#[derive(Debug, Clone, Copy, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LayoutElementKind {
    TextRun,
    Image,
    Svg,
    Link,
    BoxFill,
}

/// Builds a [`LayoutReport`] from a [`PaginatedDocument`] before dropping intermediate stages.
pub fn build_layout_report(
    paginated: &PaginatedDocument,
    fonts: &FontCatalog,
    diagnostics: &[Diagnostic],
) -> LayoutReport {
    let destinations = paginated
        .destinations
        .iter()
        .map(|d| LayoutDestination {
            id: d.id.clone(),
            page: d.page_index + 1,
            y_top_pt: round2(d.y_top_pt),
        })
        .collect();

    let bookmarks = paginated
        .bookmarks
        .iter()
        .map(|b| LayoutBookmark {
            level: b.level,
            title: b.title.clone(),
            page: b.page_index + 1,
            y_top_pt: round2(b.y_top_pt),
        })
        .collect();

    let mut pages = Vec::with_capacity(paginated.pages.len());
    for page in &paginated.pages {
        let mut elements = Vec::new();

        for fill in &page.fills {
            elements.push(LayoutElementReport {
                kind: LayoutElementKind::BoxFill,
                bbox_pt: [
                    round2(fill.x_pt),
                    round2(fill.y_top_pt),
                    round2(fill.width_pt),
                    round2(fill.height_pt),
                ],
                text: None,
                font_family: None,
                font_size_pt: None,
                href: None,
            });
        }

        for pline in &page.lines {
            let line = &pline.line;
            let align_dx = match line.text_align {
                TextAlign::Left | TextAlign::Justify | TextAlign::Start => 0.0,
                TextAlign::Center => ((pline.available_width_pt - line.width_pt) * 0.5).max(0.0),
                TextAlign::Right | TextAlign::End => {
                    (pline.available_width_pt - line.width_pt).max(0.0)
                }
            };
            for run in &line.runs {
                if run.text.is_empty() {
                    continue;
                }
                let font_family = fonts.get(run.font_id).map(|f| f.family.clone());
                elements.push(LayoutElementReport {
                    kind: LayoutElementKind::TextRun,
                    bbox_pt: [
                        round2(pline.x_pt + align_dx + run.x_offset_pt),
                        round2(pline.y_top_pt),
                        round2(run.width_pt),
                        round2(line.line_height_pt),
                    ],
                    text: Some(run.text.clone()),
                    font_family,
                    font_size_pt: Some(round2(run.font_size_pt)),
                    href: run.href.clone(),
                });
            }
        }

        for img in &page.images {
            elements.push(LayoutElementReport {
                kind: LayoutElementKind::Image,
                bbox_pt: [
                    round2(img.x_pt),
                    round2(img.y_top_pt),
                    round2(img.width_pt),
                    round2(img.height_pt),
                ],
                text: None,
                font_family: None,
                font_size_pt: None,
                href: None,
            });
        }

        for svg in &page.svgs {
            elements.push(LayoutElementReport {
                kind: LayoutElementKind::Svg,
                bbox_pt: [
                    round2(svg.x_pt),
                    round2(svg.y_top_pt),
                    round2(svg.width_pt),
                    round2(svg.height_pt),
                ],
                text: None,
                font_family: None,
                font_size_pt: None,
                href: None,
            });
        }

        for link in &page.links {
            let href = match &link.target {
                LinkTarget::Uri(uri) => uri.clone(),
                LinkTarget::Internal(id) => format!("#{id}"),
            };
            elements.push(LayoutElementReport {
                kind: LayoutElementKind::Link,
                bbox_pt: [
                    round2(link.x_pt),
                    round2(link.y_top_pt),
                    round2(link.width_pt),
                    round2(link.height_pt),
                ],
                text: None,
                font_family: None,
                font_size_pt: None,
                href: Some(href),
            });
        }

        pages.push(LayoutPageReport {
            page: page.page_index + 1,
            width_pt: round2(page.width_pt),
            height_pt: round2(page.height_pt),
            elements,
        });
    }

    LayoutReport {
        page_count: pages.len(),
        title: paginated.title.clone(),
        lang: paginated.lang.clone(),
        destinations,
        bookmarks,
        pages,
        diagnostics: diagnostics.to_vec(),
    }
}

/// Exports approximate SVG previews without reparsing PDF bytes.
///
/// Clipping, non-JPEG raster images and gradients are approximated or omitted; text depends on
/// viewer fonts. Use `Engine::render_with_inspection` to receive structured preview diagnostics.
pub fn export_display_list_svgs(display_list: &DisplayList, fonts: &FontCatalog) -> Vec<String> {
    display_list
        .pages
        .iter()
        .map(|page| render_page_svg(page, fonts))
        .collect()
}

/// Reports approximations made by the SVG preview exporter, independently of PDF output.
pub(crate) fn svg_preview_diagnostics(display_list: &DisplayList) -> Vec<Diagnostic> {
    let mut clip = false;
    let mut raster = false;
    let mut gradient = false;
    for op in display_list.pages.iter().flat_map(|page| &page.ops) {
        match op {
            DrawOp::ClipPath { .. } => clip = true,
            DrawOp::Image { image, .. }
                if !matches!(image.data, ImagePixelData::JpegPassthrough(_)) =>
            {
                raster = true
            }
            DrawOp::DrawPath {
                fill: Some(paint), ..
            } if !matches!(paint, VectorPaint::Solid(_)) => gradient = true,
            _ => {}
        }
    }
    [
        (
            clip,
            "svg-preview-clipping",
            "Clipping paths are omitted from SVG previews.",
        ),
        (
            raster,
            "svg-preview-raster",
            "Non-JPEG images are shown as placeholders in SVG previews.",
        ),
        (
            gradient,
            "svg-preview-gradient",
            "Gradient fills are approximated in SVG previews.",
        ),
    ]
    .into_iter()
    .filter(|(present, _, _)| *present)
    .map(|(_, feature, message)| {
        Diagnostic::new(
            DiagnosticKind::Unsupported,
            feature,
            PipelineStage::Drawing,
            feature,
            message,
        )
        .with_affects_layout(false)
    })
    .collect()
}

fn render_page_svg(page: &PageDisplayList, fonts: &FontCatalog) -> String {
    let w = round2(page.width_pt);
    let h = round2(page.height_pt);
    let mut svg = String::with_capacity(4096);
    let _ = writeln!(
        svg,
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{w}pt\" height=\"{h}pt\" viewBox=\"0 0 {w} {h}\">"
    );
    let _ = writeln!(
        svg,
        "  <rect width=\"100%\" height=\"100%\" fill=\"#ffffff\"/>"
    );
    // DisplayList uses bottom-left PDF coordinates; wrap in a page-level Y-flip group for paths/rects,
    // and unflip text/images locally so glyphs and bitmaps remain upright.
    let _ = writeln!(svg, "  <g transform=\"translate(0,{h}) scale(1,-1)\">");

    let mut open_groups = 0usize;
    let mut saved_group_depths = Vec::new();
    for op in &page.ops {
        match op {
            DrawOp::SaveState => {
                saved_group_depths.push(open_groups);
                let _ = writeln!(svg, "    <g>");
                open_groups += 1;
            }
            DrawOp::RestoreState => {
                if let Some(saved_depth) = saved_group_depths.pop() {
                    while open_groups > saved_depth {
                        let _ = writeln!(svg, "    </g>");
                        open_groups -= 1;
                    }
                }
            }
            DrawOp::ConcatMatrix([a, b, c, d, e, f]) => {
                let _ = writeln!(
                    svg,
                    "    <g transform=\"matrix({a:.4},{b:.4},{c:.4},{d:.4},{e:.4},{f:.4})\">"
                );
                open_groups += 1;
            }
            DrawOp::SetExtGState {
                fill_alpha,
                stroke_alpha,
            } => {
                let _ = writeln!(
                    svg,
                    "    <g fill-opacity=\"{fill_alpha:.3}\" stroke-opacity=\"{stroke_alpha:.3}\">"
                );
                open_groups += 1;
            }
            DrawOp::ClipPath { .. } => {}
            DrawOp::FillRect {
                x_pt,
                y_pt,
                width_pt,
                height_pt,
                color,
            } => {
                let fill = css_color(*color);
                let _ = writeln!(
                    svg,
                    "    <rect x=\"{x_pt:.2}\" y=\"{y_pt:.2}\" width=\"{width_pt:.2}\" height=\"{height_pt:.2}\" fill=\"{fill}\"/>"
                );
            }
            DrawOp::StrokeLine {
                x1_pt,
                y1_pt,
                x2_pt,
                y2_pt,
                width_pt,
                color,
            } => {
                let stroke = css_color(*color);
                let _ = writeln!(
                    svg,
                    "    <line x1=\"{x1_pt:.2}\" y1=\"{y1_pt:.2}\" x2=\"{x2_pt:.2}\" y2=\"{y2_pt:.2}\" stroke=\"{stroke}\" stroke-width=\"{width_pt:.2}\"/>"
                );
            }
            DrawOp::DrawPath {
                segments,
                fill,
                stroke,
                even_odd,
            } => {
                let d = format_svg_path(segments);
                let fill_attr = match fill {
                    Some(VectorPaint::Solid(c)) => css_color(*c),
                    Some(_) => "#666666".to_string(),
                    None => "none".to_string(),
                };
                let (stroke_attr, stroke_w) = match stroke {
                    Some(st) => (css_color(st.color), st.width_pt),
                    None => ("none".to_string(), 0.0),
                };
                let rule = if *even_odd { "evenodd" } else { "nonzero" };
                let _ = writeln!(
                    svg,
                    "    <path d=\"{d}\" fill=\"{fill_attr}\" fill-rule=\"{rule}\" stroke=\"{stroke_attr}\" stroke-width=\"{stroke_w:.2}\"/>"
                );
            }
            DrawOp::Image {
                x_pt,
                y_pt,
                width_pt,
                height_pt,
                image,
            } => {
                if let ImagePixelData::JpegPassthrough(raw_bytes) = &image.data {
                    let b64 =
                        base64::engine::general_purpose::STANDARD.encode(raw_bytes.as_slice());
                    let top_y = y_pt + height_pt;
                    let _ = writeln!(
                        svg,
                        "    <image x=\"{x_pt:.2}\" y=\"0\" width=\"{width_pt:.2}\" height=\"{height_pt:.2}\" transform=\"translate(0,{top_y:.2}) scale(1,-1)\" href=\"data:image/jpeg;base64,{b64}\"/>"
                    );
                } else {
                    let _ = writeln!(
                        svg,
                        "    <rect x=\"{x_pt:.2}\" y=\"{y_pt:.2}\" width=\"{width_pt:.2}\" height=\"{height_pt:.2}\" fill=\"#e5e7eb\"/>"
                    );
                }
            }
            DrawOp::TextRun {
                x_pt,
                baseline_y_pt,
                font_id,
                font_size_pt,
                color,
                glyphs,
                y_flip,
                synthetic_oblique,
                ..
            } => {
                let text: String = glyphs.iter().map(|g| g.unicode.as_str()).collect();
                if text.is_empty() {
                    continue;
                }
                let family = fonts
                    .get(*font_id)
                    .map(|f| f.family.as_str())
                    .unwrap_or("sans-serif");
                let fill = css_color(*color);
                let style_attr = if *synthetic_oblique {
                    " font-style=\"italic\""
                } else {
                    ""
                };
                let flip = if *y_flip {
                    "scale(1,1)".to_string()
                } else {
                    format!("translate({x_pt:.2},{baseline_y_pt:.2}) scale(1,-1)")
                };
                let tx = if *y_flip { *x_pt } else { 0.0 };
                let ty = if *y_flip { *baseline_y_pt } else { 0.0 };
                let _ = writeln!(
                    svg,
                    "    <text x=\"{tx:.2}\" y=\"{ty:.2}\" transform=\"{flip}\" font-family=\"{}\" font-size=\"{font_size_pt:.2}\"{style_attr} fill=\"{fill}\">{}</text>",
                    escape_xml(family),
                    escape_xml(&text)
                );
            }
        }
    }
    while open_groups > 0 {
        let _ = writeln!(svg, "    </g>");
        open_groups -= 1;
    }
    let _ = writeln!(svg, "  </g>");
    let _ = writeln!(svg, "</svg>");
    svg
}

/// Result of limited framing and classic cross-reference screening on a PDF byte buffer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PdfValidationReport {
    pub valid: bool,
    pub pdf_version: Option<String>,
    pub byte_len: usize,
    pub object_count: usize,
    pub page_count: Option<usize>,
    pub errors: Vec<String>,
}

/// Screens basic PDF framing and classic xref offsets. Passing this check does not establish
/// PDF structural validity or standards conformance; xref streams are not supported.
pub fn validate_pdf_structure(bytes: &[u8]) -> PdfValidationReport {
    let mut errors = Vec::new();
    let byte_len = bytes.len();

    let pdf_version = if bytes.starts_with(b"%PDF-") && bytes.len() >= 8 {
        let ver_end = bytes[5..]
            .iter()
            .position(|b| *b == b'\n' || *b == b'\r')
            .map(|p| 5 + p)
            .unwrap_or(8.min(bytes.len()));
        std::str::from_utf8(&bytes[5..ver_end])
            .ok()
            .map(|s| s.trim().to_string())
    } else {
        errors.push("missing %PDF- header".to_string());
        None
    };

    let trimmed_end = bytes.iter().rposition(|b| !b.is_ascii_whitespace());
    if !trimmed_end.is_some_and(|end| bytes[..=end].ends_with(b"%%EOF")) {
        errors.push("missing %%EOF trailer marker".to_string());
    }

    let mut object_count = 0usize;
    let mut page_count = None;

    if let Some(sx_pos) = find_last_subslice(bytes, b"startxref") {
        let after = &bytes[sx_pos + b"startxref".len()..];
        let offset_str = after
            .iter()
            .skip_while(|b| b.is_ascii_whitespace())
            .take_while(|b| b.is_ascii_digit())
            .copied()
            .collect::<Vec<u8>>();
        match std::str::from_utf8(&offset_str)
            .ok()
            .and_then(|s| s.parse::<usize>().ok())
        {
            Some(xref_offset) if xref_offset < bytes.len() => {
                if bytes[xref_offset..].starts_with(b"xref") {
                    validate_classic_xref(
                        &bytes[xref_offset..],
                        bytes,
                        &mut object_count,
                        &mut errors,
                    );
                } else {
                    errors.push(format!(
                        "startxref offset {xref_offset} does not point to a supported classic xref table"
                    ));
                }
            }
            _ => errors.push("invalid or out-of-bounds startxref offset".to_string()),
        }
    } else {
        errors.push("missing startxref keyword".to_string());
    }

    if !contains_subslice(bytes, b"/Root") {
        errors.push("missing /Root catalog reference".to_string());
    }

    if let Some(pages_pos) = find_last_subslice(bytes, b"/Type /Pages")
        .or_else(|| find_last_subslice(bytes, b"/Type/Pages"))
    {
        let window_end = (pages_pos + 256).min(bytes.len());
        let window = &bytes[pages_pos..window_end];
        if let Some(cnt_pos) = find_last_subslice(window, b"/Count") {
            let digits: Vec<u8> = window[cnt_pos + 6..]
                .iter()
                .skip_while(|b| b.is_ascii_whitespace())
                .take_while(|b| b.is_ascii_digit())
                .copied()
                .collect();
            page_count = std::str::from_utf8(&digits)
                .ok()
                .and_then(|s| s.parse::<usize>().ok());
        }
    }

    PdfValidationReport {
        valid: errors.is_empty(),
        pdf_version,
        byte_len,
        object_count,
        page_count,
        errors,
    }
}

fn validate_classic_xref(
    xref_slice: &[u8],
    full_pdf: &[u8],
    object_count: &mut usize,
    errors: &mut Vec<String>,
) {
    let trailer_rel = find_last_subslice(xref_slice, b"trailer").unwrap_or(xref_slice.len());
    let table_text = match std::str::from_utf8(&xref_slice[..trailer_rel]) {
        Ok(s) => s,
        Err(_) => {
            errors.push("xref table contains invalid ASCII/UTF-8 bytes".to_string());
            return;
        }
    };
    let mut lines = table_text.lines().map(str::trim).filter(|l| !l.is_empty());
    if lines.next() != Some("xref") {
        errors.push("malformed xref header line".to_string());
        return;
    }

    while let Some(header) = lines.next() {
        let mut parts = header.split_whitespace();
        let (Some(start_s), Some(count_s), None) = (parts.next(), parts.next(), parts.next())
        else {
            errors.push(format!("malformed xref subsection header: {header:?}"));
            return;
        };
        let (Ok(start_id), Ok(count)) = (start_s.parse::<usize>(), count_s.parse::<usize>()) else {
            errors.push(format!("invalid xref subsection numbers: {header:?}"));
            return;
        };

        for idx in 0..count {
            let Some(entry) = lines.next() else {
                errors.push("truncated xref subsection entries".to_string());
                return;
            };
            let mut eparts = entry.split_whitespace();
            let (Some(off_s), Some(gen_s), Some(flag)) =
                (eparts.next(), eparts.next(), eparts.next())
            else {
                errors.push(format!("malformed xref entry: {entry:?}"));
                return;
            };
            if flag == "n" {
                *object_count += 1;
                let Some(obj_id) = start_id.checked_add(idx) else {
                    errors.push("xref object number overflow".to_string());
                    return;
                };
                let (Ok(off), Ok(gen_num)) = (off_s.parse::<usize>(), gen_s.parse::<usize>())
                else {
                    errors.push(format!("invalid numeric xref entry for object {obj_id}"));
                    continue;
                };
                let expected_prefix = format!("{obj_id} {gen_num} obj");
                if off >= full_pdf.len() || !full_pdf[off..].starts_with(expected_prefix.as_bytes())
                {
                    errors.push(format!(
                        "xref offset {off} does not match '{expected_prefix}'"
                    ));
                }
            } else if flag != "f" {
                errors.push(format!("invalid xref entry flag: {flag:?}"));
            }
        }
    }
    if *object_count == 0 {
        errors.push("xref has no in-use objects".to_string());
    }
}

fn find_last_subslice(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() || needle.len() > haystack.len() {
        return None;
    }
    haystack
        .windows(needle.len())
        .rposition(|window| window == needle)
}

fn contains_subslice(haystack: &[u8], needle: &[u8]) -> bool {
    find_last_subslice(haystack, needle).is_some()
}

fn round2(v: f32) -> f32 {
    (v * 100.0).round() / 100.0
}

fn css_color(c: Color) -> String {
    let r = (c.r.clamp(0.0, 1.0) * 255.0).round() as u8;
    let g = (c.g.clamp(0.0, 1.0) * 255.0).round() as u8;
    let b = (c.b.clamp(0.0, 1.0) * 255.0).round() as u8;
    format!("#{r:02x}{g:02x}{b:02x}")
}

fn format_svg_path(segments: &[PathSegment]) -> String {
    let mut out = String::new();
    for seg in segments {
        match seg {
            PathSegment::MoveTo(x, y) => {
                let _ = write!(out, "M{x:.2} {y:.2} ");
            }
            PathSegment::LineTo(x, y) => {
                let _ = write!(out, "L{x:.2} {y:.2} ");
            }
            PathSegment::CurveTo(x1, y1, x2, y2, x, y) => {
                let _ = write!(out, "C{x1:.2} {y1:.2} {x2:.2} {y2:.2} {x:.2} {y:.2} ");
            }
            PathSegment::Close => {
                out.push_str("Z ");
            }
        }
    }
    out.trim_end().to_string()
}

fn escape_xml(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            other => out.push(other),
        }
    }
    out
}
