//! Stage 2: Normalization, HTML element/attribute classification, external-resource
//! checks, and RTL/Bidi gate diagnostics.

use std::collections::BTreeMap;
use std::sync::Arc;

use crate::assets::{AssetCache, DecodedImage, decode_image, resolve_asset_uri};
use crate::diagnostics::{
    Diagnostic, DiagnosticKind, ErrorCode, PipelineStage, RenderError, SourceLocation,
};
use crate::options::{RenderLimits, ResourceError, ResourceResolver};
use crate::parse::{DomNode, DomNodeKind, ParsedDom};
use crate::svg::{SvgChild, SvgElement, SvgTree};

/// Inline CSS extracted from a `<style>` or `<link rel="stylesheet">` element.
#[derive(Debug, Clone, Eq, PartialEq)]
pub struct StyleSheetBlock {
    pub css: String,
    pub start_line: usize,
}

/// Normalized element node in Stage 2 IR.
#[derive(Debug, Clone, PartialEq)]
pub struct NormalizedElement {
    pub tag: String,
    pub id: Option<String>,
    pub classes: Vec<String>,
    pub inline_style: Option<String>,
    pub attrs: BTreeMap<String, String>,
    pub image: Option<Arc<DecodedImage>>,
    pub svg: Option<Arc<SvgTree>>,
    pub line: usize,
    pub children: Vec<NormalizedNode>,
}

/// Normalized DOM node.
#[derive(Debug, Clone, PartialEq)]
pub enum NormalizedNode {
    Element(NormalizedElement),
    Text(String),
    LineBreak,
}

/// Stage 2 intermediate representation snapshot.
#[derive(Debug, Clone, PartialEq)]
pub struct NormalizedDocument {
    pub title: Option<String>,
    pub author: Option<String>,
    pub subject: Option<String>,
    pub keywords: Vec<String>,
    pub lang: Option<String>,
    pub stylesheets: Vec<StyleSheetBlock>,
    pub body: Vec<NormalizedNode>,
    pub source_label: Option<String>,
    pub base_uri: Option<String>,
}

const SUPPORTED_HTML_TAGS: &[&str] = &[
    "html",
    "head",
    "meta",
    "title",
    "style",
    "link",
    "body",
    "p",
    "div",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "span",
    "strong",
    "b",
    "em",
    "i",
    "code",
    "pre",
    "br",
    "section",
    "article",
    "main",
    "header",
    "footer",
    "figure",
    "figcaption",
    "img",
    "svg",
    "ul",
    "ol",
    "li",
    "dl",
    "dt",
    "dd",
    "hr",
    "blockquote",
    "caption",
    "small",
    "sub",
    "sup",
    "u",
    "s",
    "del",
    "mark",
    "address",
    "aside",
    "nav",
    "a",
    "table",
    "colgroup",
    "col",
    "thead",
    "tbody",
    "tfoot",
    "tr",
    "th",
    "td",
];

const KNOWN_UNIMPLEMENTED_HTML_TAGS: &[&str] = &[
    "picture", "source", "script", "noscript", "iframe", "form", "input", "button", "select",
    "option", "textarea", "label", "canvas", "video", "audio", "object", "embed",
];

#[derive(Default)]
struct NormalizeState {
    total_css_bytes: usize,
    image_count: usize,
    total_decoded_image_bytes: usize,
}

/// Normalizes a [`ParsedDom`] into a [`NormalizedDocument`], enforcing CSS byte limits,
/// controlled resource resolution, image decoding, and HTML/Bidi diagnostics.
pub fn normalize_dom(
    parsed: &ParsedDom,
    limits: &RenderLimits,
    resolver: &dyn ResourceResolver,
    diagnostics: &mut Vec<Diagnostic>,
) -> Result<NormalizedDocument, RenderError> {
    let cache = AssetCache::default();
    normalize_dom_with_cache(parsed, limits, resolver, &cache, diagnostics)
}

/// Normalizes a [`ParsedDom`] using a shared content-addressed [`AssetCache`].
pub fn normalize_dom_with_cache(
    parsed: &ParsedDom,
    limits: &RenderLimits,
    resolver: &dyn ResourceResolver,
    cache: &AssetCache,
    diagnostics: &mut Vec<Diagnostic>,
) -> Result<NormalizedDocument, RenderError> {
    let mut doc = NormalizedDocument {
        title: None,
        author: None,
        subject: None,
        keywords: Vec::new(),
        lang: None,
        stylesheets: Vec::new(),
        body: Vec::new(),
        source_label: parsed.source_label.clone(),
        base_uri: parsed.base_uri.clone(),
    };
    let mut state = NormalizeState::default();

    normalize_children(
        &parsed.root.children,
        false,
        limits,
        resolver,
        cache,
        &mut state,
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
    cache: &AssetCache,
    state: &mut NormalizeState,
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
                if tag == "svg" {
                    if in_body {
                        let svg_tree = SvgTree::from_dom_node(node, limits)?;
                        validate_svg_security(
                            &svg_tree.root,
                            doc.base_uri.as_deref(),
                            resolver,
                            limits,
                            &loc,
                            diagnostics,
                        )?;
                        out_nodes.push(NormalizedNode::Element(build_element(
                            tag,
                            attrs,
                            node.line,
                            None,
                            Some(Arc::new(svg_tree)),
                            Vec::new(),
                        )));
                    }
                    continue;
                }
                check_attributes(tag, attrs, &loc, diagnostics)?;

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
                        cache,
                        state,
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
                        cache,
                        state,
                        doc,
                        &mut Vec::new(),
                        diagnostics,
                    )?;
                    continue;
                }
                if tag == "meta" {
                    let meta_name =
                        attr_value(attrs, "name").map(|s| s.trim().to_ascii_lowercase());
                    let meta_content = attr_value(attrs, "content")
                        .map(str::trim)
                        .filter(|s| !s.is_empty());
                    if let (Some(name), Some(content)) = (meta_name.as_deref(), meta_content) {
                        match name {
                            "author" if doc.author.is_none() => {
                                doc.author = Some(content.to_string());
                            }
                            "subject" => {
                                doc.subject = Some(content.to_string());
                            }
                            "description" if doc.subject.is_none() => {
                                doc.subject = Some(content.to_string());
                            }
                            "keywords" if doc.keywords.is_empty() => {
                                doc.keywords = content
                                    .split(',')
                                    .map(|k| k.trim().to_string())
                                    .filter(|k| !k.is_empty())
                                    .collect();
                            }
                            _ => {}
                        }
                    }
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
                    state.total_css_bytes += css.len();
                    if state.total_css_bytes > limits.max_css_bytes {
                        return Err(RenderError::new(
                            ErrorCode::LimitExceeded,
                            PipelineStage::Normalization,
                            format!(
                                "total CSS size ({} bytes) exceeds max_css_bytes ({})",
                                state.total_css_bytes, limits.max_css_bytes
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
                if tag == "link" {
                    let href = attr_value(attrs, "href").map(str::trim);
                    let rel = attr_value(attrs, "rel").map(str::trim).unwrap_or("");
                    let is_stylesheet = rel
                        .split_ascii_whitespace()
                        .any(|tok| tok.eq_ignore_ascii_case("stylesheet"));
                    if let Some(href_val) = href
                        && !href_val.is_empty()
                    {
                        let resolved = resolve_asset_with_diagnostics(
                            tag,
                            "href",
                            href_val,
                            doc.base_uri.as_deref(),
                            resolver,
                            limits.max_css_bytes,
                            &loc,
                            diagnostics,
                        )?;
                        if let Some(asset) = resolved {
                            if is_stylesheet {
                                let css = String::from_utf8(asset.bytes).map_err(|_| {
                                    RenderError::new(
                                        ErrorCode::InvalidEncoding,
                                        PipelineStage::Normalization,
                                        format!("linked stylesheet {href_val} is not valid UTF-8"),
                                        diagnostics.clone(),
                                    )
                                })?;
                                state.total_css_bytes += css.len();
                                if state.total_css_bytes > limits.max_css_bytes {
                                    return Err(RenderError::new(
                                        ErrorCode::LimitExceeded,
                                        PipelineStage::Normalization,
                                        format!(
                                            "total CSS size ({} bytes) exceeds max_css_bytes ({})",
                                            state.total_css_bytes, limits.max_css_bytes
                                        ),
                                        diagnostics.clone(),
                                    ));
                                }
                                doc.stylesheets.push(StyleSheetBlock {
                                    css,
                                    start_line: node.line,
                                });
                            } else {
                                diagnostics.push(
                                    Diagnostic::new(
                                        DiagnosticKind::Unsupported,
                                        "unsupported-link-rel",
                                        PipelineStage::Normalization,
                                        "<link>",
                                        format!(
                                            "link rel=\"{rel}\" is outside supported stylesheet scope"
                                        ),
                                    )
                                    .with_location(Some(loc))
                                    .with_affects_layout(true),
                                );
                            }
                        }
                    }
                    continue;
                }
                if tag == "body" {
                    let mut body_children = Vec::new();
                    normalize_children(
                        &node.children,
                        true,
                        limits,
                        resolver,
                        cache,
                        state,
                        doc,
                        &mut body_children,
                        diagnostics,
                    )?;
                    let elem = build_element(tag, attrs, node.line, None, None, body_children);
                    doc.body.push(NormalizedNode::Element(elem));
                    continue;
                }

                if !SUPPORTED_HTML_TAGS.contains(&tag.as_str()) {
                    let (code, msg) = if KNOWN_UNIMPLEMENTED_HTML_TAGS.contains(&tag.as_str()) {
                        (
                            "unsupported-html-element",
                            format!("HTML element <{tag}> is outside supported scope"),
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
                            None,
                            None,
                            Vec::new(),
                        )));
                    }
                    continue;
                }

                if tag == "img" {
                    if in_body {
                        let (image, svg) = match resolve_img_element(
                            attrs,
                            doc.base_uri.as_deref(),
                            resolver,
                            cache,
                            limits,
                            state,
                            &loc,
                            diagnostics,
                        )? {
                            ImgResolved::None => (None, None),
                            ImgResolved::Raster(img) => (Some(img), None),
                            ImgResolved::Svg(svg_tree) => (None, Some(svg_tree)),
                        };
                        if let Some(svg_tree) = &svg {
                            validate_svg_security(
                                &svg_tree.root,
                                doc.base_uri.as_deref(),
                                resolver,
                                limits,
                                &loc,
                                diagnostics,
                            )?;
                        }
                        out_nodes.push(NormalizedNode::Element(build_element(
                            tag,
                            attrs,
                            node.line,
                            image,
                            svg,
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
                    cache,
                    state,
                    doc,
                    &mut elem_children,
                    diagnostics,
                )?;
                if in_body {
                    out_nodes.push(NormalizedNode::Element(build_element(
                        tag,
                        attrs,
                        node.line,
                        None,
                        None,
                        elem_children,
                    )));
                }
            }
        }
    }
    Ok(())
}

fn attr_value<'a>(attrs: &'a [crate::parse::RawAttribute], name: &str) -> Option<&'a str> {
    attrs
        .iter()
        .find(|a| a.name == name)
        .map(|a| a.value.as_str())
}

#[allow(clippy::too_many_arguments)]
fn resolve_asset_with_diagnostics(
    tag: &str,
    attr_name: &str,
    uri: &str,
    base_uri: Option<&str>,
    resolver: &dyn ResourceResolver,
    max_bytes: usize,
    loc: &SourceLocation,
    diagnostics: &mut Vec<Diagnostic>,
) -> Result<Option<crate::assets::ResolvedAsset>, RenderError> {
    match resolve_asset_uri(uri, base_uri, resolver, max_bytes) {
        Ok(asset) => Ok(Some(asset)),
        Err(ResourceError::Denied(msg)) => {
            diagnostics.push(
                Diagnostic::new(
                    DiagnosticKind::Error,
                    "resource-denied",
                    PipelineStage::Normalization,
                    format!("<{tag} {attr_name}>"),
                    msg,
                )
                .with_location(Some(loc.clone()))
                .with_affects_layout(true),
            );
            Err(RenderError::new(
                ErrorCode::ResourceDenied,
                PipelineStage::Normalization,
                format!("external resource denied on <{tag} {attr_name}=\"{uri}\">"),
                diagnostics.clone(),
            ))
        }
        Err(ResourceError::LimitExceeded(msg)) => Err(RenderError::new(
            ErrorCode::LimitExceeded,
            PipelineStage::Normalization,
            msg,
            diagnostics.clone(),
        )),
        Err(err) => {
            diagnostics.push(
                Diagnostic::new(
                    DiagnosticKind::Unsupported,
                    "external-resource-error",
                    PipelineStage::Normalization,
                    format!("<{tag} {attr_name}>"),
                    err.to_string(),
                )
                .with_location(Some(loc.clone()))
                .with_affects_layout(true),
            );
            Ok(None)
        }
    }
}

fn looks_like_svg(bytes: &[u8]) -> bool {
    let trimmed = std::str::from_utf8(bytes)
        .ok()
        .map(|s| s.trim_start_matches('\u{FEFF}').trim_start());
    let Some(s) = trimmed else {
        return false;
    };
    let lower = s[..s.len().min(512)].to_ascii_lowercase();
    lower.starts_with("<svg") || (lower.starts_with("<?xml") && lower.contains("<svg"))
}

fn validate_svg_security(
    elem: &SvgElement,
    base_uri: Option<&str>,
    resolver: &dyn ResourceResolver,
    limits: &RenderLimits,
    loc: &SourceLocation,
    diagnostics: &mut Vec<Diagnostic>,
) -> Result<(), RenderError> {
    if elem.tag == "script" {
        diagnostics.push(
            Diagnostic::new(
                DiagnosticKind::Unsupported,
                "unsupported-html-element",
                PipelineStage::Normalization,
                "<script>",
                "<script> inside <svg> is not supported",
            )
            .with_location(Some(loc.clone()))
            .with_affects_layout(true),
        );
    }
    for attr_name in ["href", "xlink:href", "src"] {
        if let Some(uri) = elem.attrs.get(attr_name).map(|s| s.trim())
            && !uri.is_empty()
            && !uri.starts_with('#')
        {
            let _ = resolve_asset_with_diagnostics(
                &elem.tag,
                attr_name,
                uri,
                base_uri,
                resolver,
                limits.max_resource_bytes,
                loc,
                diagnostics,
            )?;
        }
    }
    for child in &elem.children {
        if let SvgChild::Element(sub) = child {
            validate_svg_security(sub, base_uri, resolver, limits, loc, diagnostics)?;
        }
    }
    Ok(())
}

enum ImgResolved {
    None,
    Raster(Arc<DecodedImage>),
    Svg(Arc<SvgTree>),
}

#[allow(clippy::too_many_arguments)]
fn resolve_img_element(
    attrs: &[crate::parse::RawAttribute],
    base_uri: Option<&str>,
    resolver: &dyn ResourceResolver,
    cache: &AssetCache,
    limits: &RenderLimits,
    state: &mut NormalizeState,
    loc: &SourceLocation,
    diagnostics: &mut Vec<Diagnostic>,
) -> Result<ImgResolved, RenderError> {
    let Some(src) = attr_value(attrs, "src")
        .map(str::trim)
        .filter(|s| !s.is_empty())
    else {
        diagnostics.push(
            Diagnostic::new(
                DiagnosticKind::Unsupported,
                "missing-image-src",
                PipelineStage::Normalization,
                "<img>",
                "<img> element requires a non-empty src attribute",
            )
            .with_location(Some(loc.clone()))
            .with_affects_layout(true),
        );
        return Ok(ImgResolved::None);
    };

    state.image_count += 1;
    if state.image_count > limits.max_images {
        return Err(RenderError::new(
            ErrorCode::LimitExceeded,
            PipelineStage::Normalization,
            format!(
                "image count ({}) exceeds max_images ({})",
                state.image_count, limits.max_images
            ),
            diagnostics.clone(),
        ));
    }

    let Some(asset) = resolve_asset_with_diagnostics(
        "img",
        "src",
        src,
        base_uri,
        resolver,
        limits.max_resource_bytes,
        loc,
        diagnostics,
    )?
    else {
        return Ok(ImgResolved::None);
    };

    if asset.mime.as_deref() == Some("image/svg+xml") || looks_like_svg(&asset.bytes) {
        let svg_tree = SvgTree::from_xml_bytes(&asset.bytes, limits)?;
        validate_svg_security(&svg_tree.root, base_uri, resolver, limits, loc, diagnostics)?;
        return Ok(ImgResolved::Svg(Arc::new(svg_tree)));
    }

    if let Some(cached) = cache.get_image(asset.content_hash) {
        let pixels = (cached.width_px as usize).saturating_mul(cached.height_px as usize);
        if pixels > limits.max_image_pixels {
            return Err(RenderError::new(
                ErrorCode::LimitExceeded,
                PipelineStage::Normalization,
                format!(
                    "image pixel count ({pixels}) exceeds max_image_pixels ({})",
                    limits.max_image_pixels
                ),
                diagnostics.clone(),
            ));
        }
        let needed = cached.decoded_byte_size();
        if state.total_decoded_image_bytes.saturating_add(needed) > limits.max_decoded_image_bytes {
            return Err(RenderError::new(
                ErrorCode::LimitExceeded,
                PipelineStage::Normalization,
                format!(
                    "decoded image memory ({}) exceeds max_decoded_image_bytes ({})",
                    state.total_decoded_image_bytes.saturating_add(needed),
                    limits.max_decoded_image_bytes
                ),
                diagnostics.clone(),
            ));
        }
        state.total_decoded_image_bytes = state.total_decoded_image_bytes.saturating_add(needed);
        return Ok(ImgResolved::Raster(cached));
    }

    let decoded = Arc::new(decode_image(
        &asset.bytes,
        limits,
        &mut state.total_decoded_image_bytes,
    )?);
    cache.insert_image(decoded.clone());
    Ok(ImgResolved::Raster(decoded))
}

fn check_attributes(
    tag: &str,
    attrs: &[crate::parse::RawAttribute],
    loc: &SourceLocation,
    diagnostics: &mut Vec<Diagnostic>,
) -> Result<(), RenderError> {
    for attr in attrs {
        match attr.name.as_str() {
            "id" | "class" | "style" | "lang" => {}
            "charset" | "http-equiv" | "content" | "name" if tag == "meta" => {}
            "rel" | "href" | "type" if tag == "link" => {}
            "src" | "alt" | "width" | "height" if tag == "img" => {}
            "start" | "type" | "reversed" if tag == "ol" => {}
            "value" if tag == "li" => {}
            "href" if tag == "a" => {
                let trimmed = attr.value.trim();
                if !trimmed.is_empty() && !is_allowed_link_href(trimmed) {
                    diagnostics.push(
                        Diagnostic::new(
                            DiagnosticKind::Error,
                            "disallowed-link-scheme",
                            PipelineStage::Normalization,
                            "<a href>",
                            format!(
                                "disallowed link href scheme in \"{trimmed}\" (only #fragment, http:, https:, mailto: are permitted)"
                            ),
                        )
                        .with_location(Some(loc.clone()))
                        .with_affects_layout(true),
                    );
                }
            }
            "colspan" | "rowspan" if matches!(tag, "th" | "td") => {
                let parsed = attr.value.trim().parse::<usize>();
                if !matches!(parsed, Ok(n) if (1..=1000).contains(&n)) {
                    diagnostics.push(
                        Diagnostic::new(
                            DiagnosticKind::Unsupported,
                            "invalid-table-span",
                            PipelineStage::Normalization,
                            format!("<{tag} {}>", attr.name),
                            format!(
                                "invalid table attribute {}=\"{}\" (expected integer 1..=1000)",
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
            other => {
                diagnostics.push(
                    Diagnostic::new(
                        DiagnosticKind::Unsupported,
                        "unsupported-html-attribute",
                        PipelineStage::Normalization,
                        format!("<{tag} {other}>"),
                        format!("attribute {other} on <{tag}> is not supported"),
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
    image: Option<Arc<DecodedImage>>,
    svg: Option<Arc<SvgTree>>,
    children: Vec<NormalizedNode>,
) -> NormalizedElement {
    let mut id = None;
    let mut classes = Vec::new();
    let mut inline_style = None;
    let mut attr_map = BTreeMap::new();
    for attr in attrs {
        attr_map.insert(attr.name.clone(), attr.value.clone());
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
        attrs: attr_map,
        image,
        svg,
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

fn is_allowed_link_href(href: &str) -> bool {
    let trimmed = href.trim();
    if trimmed.is_empty() || trimmed.chars().any(char::is_control) {
        return false;
    }
    if let Some(frag) = trimmed.strip_prefix('#') {
        return !frag.is_empty();
    }
    let lower = trimmed.to_ascii_lowercase();
    lower.starts_with("https://") || lower.starts_with("http://") || lower.starts_with("mailto:")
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
