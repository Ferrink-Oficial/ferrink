//! Stage 2: Normalization, HTML element/attribute classification, external-resource
//! checks, and RTL/Bidi gate diagnostics.

use crate::diagnostics::{
    Diagnostic, DiagnosticKind, ErrorCode, PipelineStage, RenderError, SourceLocation,
};
use crate::options::{RenderLimits, ResourceError, ResourceResolver};
use crate::parse::{DomNode, DomNodeKind, ParsedDom};

/// Inline CSS extracted from a `<style>` element.
#[derive(Debug, Clone, Eq, PartialEq)]
pub struct StyleSheetBlock {
    pub css: String,
    pub start_line: usize,
}

/// Normalized element node in Stage 2 IR.
#[derive(Debug, Clone, Eq, PartialEq)]
pub struct NormalizedElement {
    pub tag: String,
    pub id: Option<String>,
    pub classes: Vec<String>,
    pub inline_style: Option<String>,
    pub line: usize,
    pub children: Vec<NormalizedNode>,
}

/// Normalized DOM node.
#[derive(Debug, Clone, Eq, PartialEq)]
pub enum NormalizedNode {
    Element(NormalizedElement),
    Text(String),
    LineBreak,
}

/// Stage 2 intermediate representation snapshot.
#[derive(Debug, Clone, Eq, PartialEq)]
pub struct NormalizedDocument {
    pub title: Option<String>,
    pub lang: Option<String>,
    pub stylesheets: Vec<StyleSheetBlock>,
    pub body: Vec<NormalizedNode>,
    pub source_label: Option<String>,
}

const SUPPORTED_HTML_TAGS: &[&str] = &[
    "html", "head", "meta", "title", "style", "body", "p", "div", "h1", "h2", "h3", "h4", "h5",
    "h6", "span", "strong", "b", "em", "i", "code", "pre", "br", "section", "article", "main",
    "header", "footer", "table", "colgroup", "col", "thead", "tbody", "tfoot", "tr", "th", "td",
];

const KNOWN_UNIMPLEMENTED_HTML_TAGS: &[&str] = &[
    "caption",
    "img",
    "picture",
    "source",
    "svg",
    "script",
    "noscript",
    "iframe",
    "link",
    "form",
    "input",
    "button",
    "select",
    "option",
    "textarea",
    "label",
    "ul",
    "ol",
    "li",
    "dl",
    "dt",
    "dd",
    "a",
    "canvas",
    "video",
    "audio",
    "object",
    "embed",
    "hr",
    "blockquote",
    "figure",
    "figcaption",
];

/// Normalizes a [`ParsedDom`] into a [`NormalizedDocument`], enforcing CSS byte limits,
/// controlled resource resolution, and HTML/Bidi diagnostics.
pub fn normalize_dom(
    parsed: &ParsedDom,
    limits: &RenderLimits,
    resolver: &dyn ResourceResolver,
    diagnostics: &mut Vec<Diagnostic>,
) -> Result<NormalizedDocument, RenderError> {
    let mut doc = NormalizedDocument {
        title: None,
        lang: None,
        stylesheets: Vec::new(),
        body: Vec::new(),
        source_label: parsed.source_label.clone(),
    };
    let mut total_css_bytes = 0usize;

    normalize_children(
        &parsed.root.children,
        false,
        limits,
        resolver,
        &mut total_css_bytes,
        &mut doc,
        &mut Vec::new(),
        diagnostics,
    )?;

    Ok(doc)
}

#[allow(clippy::too_many_arguments)]
fn normalize_children(
    nodes: &[DomNode],
    in_body: bool,
    limits: &RenderLimits,
    resolver: &dyn ResourceResolver,
    total_css_bytes: &mut usize,
    doc: &mut NormalizedDocument,
    out_nodes: &mut Vec<NormalizedNode>,
    diagnostics: &mut Vec<Diagnostic>,
) -> Result<(), RenderError> {
    for node in nodes {
        match &node.kind {
            DomNodeKind::Document | DomNodeKind::Doctype { .. } | DomNodeKind::Comment => {}
            DomNodeKind::Text(text) => {
                if let Some(ch) = text.chars().find(|&c| is_strong_rtl_or_bidi(c)) {
                    let loc = make_location(node.line, 1, doc.source_label.as_deref());
                    diagnostics.push(
                        Diagnostic::new(
                            DiagnosticKind::Unsupported,
                            "bidi-rtl-unsupported",
                            PipelineStage::Normalization,
                            "unicode-bidi",
                            format!(
                                "bidirectional/RTL script character U+{:04X} requires the M8 bidi pipeline",
                                ch as u32
                            ),
                        )
                        .with_location(Some(loc))
                        .with_affects_layout(true),
                    );
                }
                if in_body {
                    out_nodes.push(NormalizedNode::Text(text.clone()));
                }
            }
            DomNodeKind::Element { tag, attrs } => {
                let loc = make_location(node.line, 1, doc.source_label.as_deref());
                check_attributes(tag, attrs, &loc, resolver, limits, diagnostics)?;

                if tag == "html" {
                    for attr in attrs {
                        if attr.name == "lang" && !attr.value.trim().is_empty() {
                            doc.lang = Some(attr.value.trim().to_string());
                        }
                    }
                    normalize_children(
                        &node.children,
                        in_body,
                        limits,
                        resolver,
                        total_css_bytes,
                        doc,
                        out_nodes,
                        diagnostics,
                    )?;
                    continue;
                }
                if tag == "head" {
                    normalize_children(
                        &node.children,
                        false,
                        limits,
                        resolver,
                        total_css_bytes,
                        doc,
                        &mut Vec::new(),
                        diagnostics,
                    )?;
                    continue;
                }
                if tag == "meta" {
                    continue;
                }
                if tag == "title" {
                    let text = collect_text(&node.children);
                    if !text.trim().is_empty() && doc.title.is_none() {
                        doc.title = Some(text.trim().to_string());
                    }
                    continue;
                }
                if tag == "style" {
                    let css = collect_text(&node.children);
                    *total_css_bytes += css.len();
                    if *total_css_bytes > limits.max_css_bytes {
                        return Err(RenderError::new(
                            ErrorCode::LimitExceeded,
                            PipelineStage::Normalization,
                            format!(
                                "total CSS size ({total_css_bytes} bytes) exceeds max_css_bytes ({})",
                                limits.max_css_bytes
                            ),
                            diagnostics.clone(),
                        ));
                    }
                    doc.stylesheets.push(StyleSheetBlock {
                        css,
                        start_line: node.line,
                    });
                    continue;
                }
                if tag == "body" {
                    let mut body_children = Vec::new();
                    normalize_children(
                        &node.children,
                        true,
                        limits,
                        resolver,
                        total_css_bytes,
                        doc,
                        &mut body_children,
                        diagnostics,
                    )?;
                    let elem = build_element(tag, attrs, node.line, body_children);
                    doc.body.push(NormalizedNode::Element(elem));
                    continue;
                }

                if !SUPPORTED_HTML_TAGS.contains(&tag.as_str()) {
                    let (code, msg) = if KNOWN_UNIMPLEMENTED_HTML_TAGS.contains(&tag.as_str()) {
                        (
                            "unsupported-html-element",
                            format!("HTML element <{tag}> is outside M1 scope"),
                        )
                    } else {
                        (
                            "unknown-html-element",
                            format!("unknown HTML element <{tag}>"),
                        )
                    };
                    diagnostics.push(
                        Diagnostic::new(
                            DiagnosticKind::Unsupported,
                            code,
                            PipelineStage::Normalization,
                            format!("<{tag}>"),
                            msg,
                        )
                        .with_location(Some(loc))
                        .with_affects_layout(true),
                    );
                    continue;
                }

                if tag == "br" {
                    if in_body {
                        out_nodes.push(NormalizedNode::LineBreak);
                    }
                    continue;
                }

                if tag == "col" {
                    if in_body {
                        out_nodes.push(NormalizedNode::Element(build_element(
                            tag,
                            attrs,
                            node.line,
                            Vec::new(),
                        )));
                    }
                    continue;
                }

                let mut elem_children = Vec::new();
                normalize_children(
                    &node.children,
                    in_body,
                    limits,
                    resolver,
                    total_css_bytes,
                    doc,
                    &mut elem_children,
                    diagnostics,
                )?;
                if in_body {
                    out_nodes.push(NormalizedNode::Element(build_element(
                        tag,
                        attrs,
                        node.line,
                        elem_children,
                    )));
                }
            }
        }
    }
    Ok(())
}

fn check_attributes(
    tag: &str,
    attrs: &[crate::parse::RawAttribute],
    loc: &SourceLocation,
    resolver: &dyn ResourceResolver,
    limits: &RenderLimits,
    diagnostics: &mut Vec<Diagnostic>,
) -> Result<(), RenderError> {
    for attr in attrs {
        match attr.name.as_str() {
            "id" | "class" | "style" | "lang" => {}
            "charset" if tag == "meta" => {}
            "http-equiv" | "content" | "name" if tag == "meta" => {}
            "colspan" | "rowspan" if matches!(tag, "th" | "td") => {
                if attr.value.trim() != "1" {
                    diagnostics.push(
                        Diagnostic::new(
                            DiagnosticKind::Unsupported,
                            "unsupported-table-span",
                            PipelineStage::Normalization,
                            format!("<{tag} {}>", attr.name),
                            format!(
                                "table attribute {}=\"{}\" requires M3/M4 table span support",
                                attr.name, attr.value
                            ),
                        )
                        .with_location(Some(loc.clone()))
                        .with_affects_layout(true),
                    );
                }
            }
            "dir" => {
                if !attr.value.trim().eq_ignore_ascii_case("ltr") {
                    diagnostics.push(
                        Diagnostic::new(
                            DiagnosticKind::Unsupported,
                            "bidi-dir-unsupported",
                            PipelineStage::Normalization,
                            "dir",
                            format!("HTML dir=\"{}\" requires the M8 bidi pipeline", attr.value),
                        )
                        .with_location(Some(loc.clone()))
                        .with_affects_layout(true),
                    );
                }
            }
            "src" | "href" => {
                let uri = attr.value.trim();
                match resolver.resolve(uri, limits.max_resource_bytes) {
                    Ok(_) => {
                        diagnostics.push(
                            Diagnostic::new(
                                DiagnosticKind::Unsupported,
                                "external-resource-tag-unsupported",
                                PipelineStage::Normalization,
                                format!("<{tag} {}>", attr.name),
                                format!(
                                    "external resource reference on <{tag}> is outside M1 scope"
                                ),
                            )
                            .with_location(Some(loc.clone()))
                            .with_affects_layout(true),
                        );
                    }
                    Err(ResourceError::Denied(msg)) => {
                        diagnostics.push(
                            Diagnostic::new(
                                DiagnosticKind::Error,
                                "resource-denied",
                                PipelineStage::Normalization,
                                format!("<{tag} {}>", attr.name),
                                msg,
                            )
                            .with_location(Some(loc.clone()))
                            .with_affects_layout(true),
                        );
                        return Err(RenderError::new(
                            ErrorCode::ResourceDenied,
                            PipelineStage::Normalization,
                            format!(
                                "external resource denied on <{tag} {}=\"{uri}\">",
                                attr.name
                            ),
                            diagnostics.clone(),
                        ));
                    }
                    Err(ResourceError::LimitExceeded(msg)) => {
                        return Err(RenderError::new(
                            ErrorCode::LimitExceeded,
                            PipelineStage::Normalization,
                            msg,
                            diagnostics.clone(),
                        ));
                    }
                    Err(err) => {
                        diagnostics.push(
                            Diagnostic::new(
                                DiagnosticKind::Unsupported,
                                "external-resource-error",
                                PipelineStage::Normalization,
                                format!("<{tag} {}>", attr.name),
                                err.to_string(),
                            )
                            .with_location(Some(loc.clone()))
                            .with_affects_layout(true),
                        );
                    }
                }
            }
            other => {
                diagnostics.push(
                    Diagnostic::new(
                        DiagnosticKind::Unsupported,
                        "unsupported-html-attribute",
                        PipelineStage::Normalization,
                        format!("<{tag} {other}>"),
                        format!("attribute {other} on <{tag}> is not supported in M1"),
                    )
                    .with_location(Some(loc.clone()))
                    .with_affects_layout(true),
                );
            }
        }
    }
    Ok(())
}

fn build_element(
    tag: &str,
    attrs: &[crate::parse::RawAttribute],
    line: usize,
    children: Vec<NormalizedNode>,
) -> NormalizedElement {
    let mut id = None;
    let mut classes = Vec::new();
    let mut inline_style = None;
    for attr in attrs {
        match attr.name.as_str() {
            "id" => {
                let v = attr.value.trim();
                if !v.is_empty() {
                    id = Some(v.to_string());
                }
            }
            "class" => {
                classes.extend(attr.value.split_whitespace().map(str::to_string));
            }
            "style" => {
                inline_style = Some(attr.value.clone());
            }
            _ => {}
        }
    }
    NormalizedElement {
        tag: tag.to_string(),
        id,
        classes,
        inline_style,
        line,
        children,
    }
}

fn collect_text(nodes: &[DomNode]) -> String {
    let mut out = String::new();
    for node in nodes {
        match &node.kind {
            DomNodeKind::Text(t) => out.push_str(t),
            DomNodeKind::Element { .. } => out.push_str(&collect_text(&node.children)),
            _ => {}
        }
    }
    out
}

fn make_location(line: usize, column: usize, source: Option<&str>) -> SourceLocation {
    let mut loc = SourceLocation::new(line, column);
    if let Some(src) = source {
        loc = loc.with_source(src);
    }
    loc
}

/// Detects RTL scripts and Unicode bidirectional control characters reserved for M8.
fn is_strong_rtl_or_bidi(ch: char) -> bool {
    matches!(
        ch as u32,
        0x0590..=0x05FF // Hebrew
            | 0x0600..=0x06FF // Arabic
            | 0x0700..=0x074F // Syriac
            | 0x0750..=0x077F // Arabic Supplement
            | 0x0780..=0x07BF // Thaana
            | 0x07C0..=0x07FF // NKo
            | 0x0800..=0x085F // Samaritan / Mandaic
            | 0x08A0..=0x08FF // Arabic Extended-A
            | 0x200F // Right-to-Left Mark
            | 0x202A..=0x202E // Bidi embedding/override
            | 0x2066..=0x2069 // Bidi isolates
            | 0xFB1D..=0xFDFF // Hebrew/Arabic Presentation Forms-A
            | 0xFE70..=0xFEFF // Arabic Presentation Forms-B (excluding BOM U+FEFF? U+FEFF is ZWNBSP, skip FEFF)
    ) && ch != '\u{FEFF}'
}
