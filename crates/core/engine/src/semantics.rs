//! Source-order semantic inventory for future tagged PDF work.
//!
//! This inventory describes the parsed HTML, not the rendered PDF. CSS,
//! pagination, generated content and accessibility-tree computation are not
//! represented. It must not be used as evidence of PDF/UA conformance.

use crate::parse::{DomNode, DomNodeKind, ParsedDom, RawAttribute};

/// A source node relevant to a future PDF structure tree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SemanticNode {
    /// HTML element name; `#text` denotes a text node.
    pub tag: String,
    /// Candidate PDF structure role, when known. This is not an emitted tag.
    pub role: Option<&'static str>,
    /// Inherited HTML language, if specified and nonempty.
    pub lang: Option<String>,
    /// Image alternative text. `None` differs from an explicit empty alt.
    pub alt: Option<String>,
    /// Source element identifier, used to reject ambiguous destinations.
    pub id: Option<String>,
    /// Anchor target, when present in the source.
    pub href: Option<String>,
    /// Text for text nodes, in parsed source order.
    pub text: Option<String>,
    pub children: Vec<SemanticNode>,
}

fn attr<'a>(attrs: &'a [RawAttribute], name: &str) -> Option<&'a str> {
    attrs
        .iter()
        .find(|a| a.name == name)
        .map(|a| a.value.as_str())
}

fn role(tag: &str) -> Option<&'static str> {
    match tag {
        "body" => Some("Document"),
        "section" | "article" | "main" => Some("Sect"),
        "h1" => Some("H1"),
        "h2" => Some("H2"),
        "h3" => Some("H3"),
        "h4" => Some("H4"),
        "h5" => Some("H5"),
        "h6" => Some("H6"),
        "p" => Some("P"),
        "ul" | "ol" => Some("L"),
        "li" => Some("LI"),
        "table" => Some("Table"),
        "tr" => Some("TR"),
        "th" => Some("TH"),
        "td" => Some("TD"),
        "img" | "svg" => Some("Figure"),
        "a" => Some("Link"),
        _ => None,
    }
}

fn visit(node: &DomNode, inherited: Option<&str>) -> Option<SemanticNode> {
    match &node.kind {
        DomNodeKind::Document => Some(SemanticNode {
            tag: "#document".into(),
            role: None,
            lang: None,
            alt: None,
            id: None,
            href: None,
            text: None,
            children: node
                .children
                .iter()
                .filter_map(|n| visit(n, inherited))
                .collect(),
        }),
        DomNodeKind::Element { tag, attrs } => {
            if matches!(tag.as_str(), "head" | "script" | "style" | "template") {
                return None;
            }
            // An explicit empty lang clears inherited language (HTML language inheritance).
            let lang = match attr(attrs, "lang") {
                Some(value) => (!value.trim().is_empty()).then(|| value.trim().to_owned()),
                None => inherited.map(str::to_owned),
            };
            Some(SemanticNode {
                tag: tag.clone(),
                role: role(tag),
                lang: lang.clone(),
                alt: if tag == "img" {
                    attr(attrs, "alt").map(str::to_owned)
                } else {
                    None
                },
                id: attr(attrs, "id").map(str::to_owned),
                href: if tag == "a" {
                    attr(attrs, "href").map(str::to_owned)
                } else {
                    None
                },
                text: None,
                children: node
                    .children
                    .iter()
                    .filter_map(|n| visit(n, lang.as_deref()))
                    .collect(),
            })
        }
        DomNodeKind::Text(text) if !text.trim().is_empty() => Some(SemanticNode {
            tag: "#text".into(),
            role: None,
            lang: inherited.map(str::to_owned),
            alt: None,
            id: None,
            href: None,
            text: Some(text.clone()),
            children: Vec::new(),
        }),
        _ => None,
    }
}

/// Preserve candidate semantics and language inheritance in parsed source order.
///
/// This is a preparation aid only: it does not inspect visibility, ARIA,
/// generated content, reading order after layout, or any emitted PDF objects.
pub fn source_semantics(dom: &ParsedDom) -> SemanticNode {
    visit(&dom.root, None).expect("a parsed document has a document root")
}

/// Bound inherited language copies and reject semantics this subset cannot represent.
pub(crate) fn tagged_source(dom: &ParsedDom) -> Result<SemanticNode, crate::RenderError> {
    let mut pending = vec![&dom.root];
    let mut ids = std::collections::BTreeSet::new();
    while let Some(node) = pending.pop() {
        if let DomNodeKind::Element { attrs, .. } = &node.kind
            && let Some(id) = attr(attrs, "id")
            && !ids.insert(id)
        {
            return Err(crate::RenderError::new(
                crate::ErrorCode::UnsupportedFeature,
                crate::PipelineStage::Normalization,
                "Tagged text excludes duplicate source IDs",
                vec![],
            ));
        }
        if let DomNodeKind::Element { attrs, .. } = &node.kind
            && attrs.iter().any(|attr| {
                matches!(attr.name.as_str(), "role" | "hidden" | "inert")
                    || attr.name.starts_with("aria-")
                    || (attr.name == "lang" && attr.value.len() > 63)
            })
        {
            return Err(crate::RenderError::new(
                crate::ErrorCode::UnsupportedFeature,
                crate::PipelineStage::Normalization,
                "Tagged text excludes ARIA, role, hidden, inert and language tags over 63 bytes",
                vec![],
            ));
        }
        pending.extend(&node.children);
    }
    Ok(source_semantics(dom))
}
