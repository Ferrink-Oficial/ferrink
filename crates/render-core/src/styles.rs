//! Stage 3: Safe CSS parsing, standard-ignored vs. unimplemented diagnostics,
//! cascade specificity, inheritance, and computed styles.

use crate::diagnostics::{
    CompatibilityMode, Diagnostic, DiagnosticKind, ErrorCode, PipelineStage, RenderError,
    SourceLocation,
};
use crate::fonts::{FontStyle, FontWeight};
use crate::normalize::{NormalizedDocument, NormalizedElement, NormalizedNode};
use crate::options::{PageOptions, RenderLimits, ResourceError, ResourceResolver};

/// Computed text whitespace behavior.
#[derive(Debug, Clone, Copy, Default, Eq, PartialEq, Hash)]
pub enum WhiteSpace {
    #[default]
    Normal,
    Pre,
    PreWrap,
    NoWrap,
}

/// Computed horizontal text alignment.
#[derive(Debug, Clone, Copy, Default, Eq, PartialEq, Hash)]
pub enum TextAlign {
    #[default]
    Left,
    Center,
    Right,
}

/// Computed RGB color in `0.0..=1.0`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Color {
    pub r: f32,
    pub g: f32,
    pub b: f32,
}

impl Color {
    pub const BLACK: Self = Self {
        r: 0.0,
        g: 0.0,
        b: 0.0,
    };
}

/// Computed CSS line-height.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum LineHeight {
    Normal,
    Multiplier(f32),
    LengthPt(f32),
}

impl LineHeight {
    pub fn resolve_pt(self, font_size_pt: f32) -> f32 {
        match self {
            Self::Normal => (font_size_pt * 1.2).max(1.0),
            Self::Multiplier(m) => (font_size_pt * m).max(1.0),
            Self::LengthPt(pt) => pt.max(1.0),
        }
    }
}

/// Computed styles for a single element.
#[derive(Debug, Clone, PartialEq)]
pub struct ComputedStyle {
    pub font_family: Vec<String>,
    pub font_size_pt: f32,
    pub font_weight: FontWeight,
    pub font_style: FontStyle,
    pub line_height: LineHeight,
    pub white_space: WhiteSpace,
    pub text_align: TextAlign,
    pub color: Color,
    pub margin_top_pt: f32,
    pub margin_right_pt: f32,
    pub margin_bottom_pt: f32,
    pub margin_left_pt: f32,
    pub is_block: bool,
}

impl ComputedStyle {
    pub fn root_default(page: &PageOptions) -> Self {
        Self {
            font_family: page.default_font_family.clone(),
            font_size_pt: page.default_font_size_pt,
            font_weight: FontWeight::NORMAL,
            font_style: FontStyle::Normal,
            line_height: page
                .default_line_height
                .map(LineHeight::Multiplier)
                .unwrap_or(LineHeight::Normal),
            white_space: WhiteSpace::Normal,
            text_align: TextAlign::Left,
            color: Color::BLACK,
            margin_top_pt: 0.0,
            margin_right_pt: 0.0,
            margin_bottom_pt: 0.0,
            margin_left_pt: 0.0,
            is_block: true,
        }
    }

    fn inherit_from(parent: &Self, is_block: bool) -> Self {
        Self {
            font_family: parent.font_family.clone(),
            font_size_pt: parent.font_size_pt,
            font_weight: parent.font_weight,
            font_style: parent.font_style,
            line_height: parent.line_height,
            white_space: parent.white_space,
            text_align: parent.text_align,
            color: parent.color,
            margin_top_pt: 0.0,
            margin_right_pt: 0.0,
            margin_bottom_pt: 0.0,
            margin_left_pt: 0.0,
            is_block,
        }
    }
}

/// Styled DOM node in Stage 3 IR.
#[derive(Debug, Clone, PartialEq)]
pub enum StyledNode {
    Element {
        tag: String,
        style: ComputedStyle,
        children: Vec<StyledNode>,
    },
    Text(String),
    LineBreak,
}

/// Stage 3 intermediate representation snapshot.
#[derive(Debug, Clone, PartialEq)]
pub struct StyledDocument {
    pub title: Option<String>,
    pub lang: Option<String>,
    pub nodes: Vec<StyledNode>,
}

/// Known standard CSS properties not yet implemented in M1.
/// Any declaration using one of these (even on a non-matching selector) emits
/// `DiagnosticKind::Unsupported` instead of `IgnoredByStandard`.
const KNOWN_UNIMPLEMENTED_CSS_PROPERTIES: &[&str] = &[
    "display",
    "position",
    "top",
    "right",
    "bottom",
    "left",
    "float",
    "clear",
    "width",
    "min-width",
    "max-width",
    "height",
    "min-height",
    "max-height",
    "padding",
    "padding-top",
    "padding-right",
    "padding-bottom",
    "padding-left",
    "border",
    "border-top",
    "border-right",
    "border-bottom",
    "border-left",
    "border-width",
    "border-style",
    "border-color",
    "border-collapse",
    "border-spacing",
    "border-radius",
    "background",
    "background-color",
    "background-image",
    "background-position",
    "background-repeat",
    "background-size",
    "box-sizing",
    "box-shadow",
    "flex",
    "flex-direction",
    "flex-wrap",
    "justify-content",
    "align-items",
    "gap",
    "grid",
    "grid-template-columns",
    "grid-template-rows",
    "overflow",
    "overflow-x",
    "overflow-y",
    "z-index",
    "opacity",
    "transform",
    "visibility",
    "table-layout",
    "vertical-align",
    "text-decoration",
    "text-transform",
    "text-indent",
    "letter-spacing",
    "word-spacing",
    "word-break",
    "overflow-wrap",
    "hyphens",
    "list-style",
    "list-style-type",
    "break-before",
    "break-after",
    "break-inside",
    "page-break-before",
    "page-break-after",
    "page-break-inside",
    "orphans",
    "widows",
    "columns",
    "column-count",
    "column-gap",
    "content",
    "counter-reset",
    "counter-increment",
    "font",
    "font-variant",
];

#[derive(Debug, Clone)]
struct CssRule {
    selectors: Vec<SimpleSelector>,
    declarations: Vec<ParsedDeclaration>,
    order: usize,
}

#[derive(Debug, Clone, Eq, PartialEq)]
struct SimpleSelector {
    tag: Option<String>,
    id: Option<String>,
    classes: Vec<String>,
    universal: bool,
}

impl SimpleSelector {
    fn specificity(&self) -> (usize, usize, usize) {
        let a = usize::from(self.id.is_some());
        let b = self.classes.len();
        let c = usize::from(self.tag.is_some());
        (a, b, c)
    }

    fn matches(&self, elem: &NormalizedElement) -> bool {
        if let Some(tag) = &self.tag
            && elem.tag != *tag
        {
            return false;
        }
        if let Some(id) = &self.id
            && elem.id.as_deref() != Some(id.as_str())
        {
            return false;
        }
        for cls in &self.classes {
            if !elem.classes.iter().any(|c| c == cls) {
                return false;
            }
        }
        self.universal || self.tag.is_some() || self.id.is_some() || !self.classes.is_empty()
    }
}

#[derive(Debug, Clone)]
enum CssPropertyValue {
    FontFamily(Vec<String>),
    FontSize(FontSizeValue),
    FontWeight(FontWeight),
    FontStyle(FontStyle),
    LineHeight(LineHeight),
    WhiteSpace(WhiteSpace),
    TextAlign(TextAlign),
    Color(Color),
    MarginTop(f32),
    MarginRight(f32),
    MarginBottom(f32),
    MarginLeft(f32),
    MarginAll([f32; 4]),
    DirectionLtr,
}

#[derive(Debug, Clone, Copy)]
enum FontSizeValue {
    Pt(f32),
    Em(f32),
    Percent(f32),
}

#[derive(Debug, Clone)]
struct ParsedDeclaration {
    value: CssPropertyValue,
    important: bool,
}

/// Parses CSS stylesheets and inline styles, diagnoses every declaration, computes
/// inherited styles, and enforces `CompatibilityMode::Strict`.
pub fn resolve_styles(
    doc: &NormalizedDocument,
    page: &PageOptions,
    mode: CompatibilityMode,
    limits: &RenderLimits,
    resolver: &dyn ResourceResolver,
    diagnostics: &mut Vec<Diagnostic>,
) -> Result<StyledDocument, RenderError> {
    let mut rules = Vec::new();
    let mut order = 0usize;

    for sheet in &doc.stylesheets {
        parse_stylesheet(
            &sheet.css,
            sheet.start_line,
            doc.source_label.as_deref(),
            limits,
            resolver,
            &mut order,
            &mut rules,
            diagnostics,
        )?;
    }

    let root_style = ComputedStyle::root_default(page);
    let mut styled_nodes = Vec::with_capacity(doc.body.len());
    for node in &doc.body {
        styled_nodes.push(style_node(
            node,
            &root_style,
            &rules,
            doc.source_label.as_deref(),
            limits,
            resolver,
            diagnostics,
        )?);
    }

    if mode == CompatibilityMode::Strict
        && let Some(first_blocking) = diagnostics.iter().find(|d| {
            d.kind == DiagnosticKind::Error
                || (d.kind == DiagnosticKind::Unsupported && d.affects_layout)
        })
    {
        let code = if first_blocking.code == "resource-denied" {
            ErrorCode::ResourceDenied
        } else {
            ErrorCode::UnsupportedFeature
        };
        return Err(RenderError::new(
            code,
            first_blocking.stage,
            first_blocking.message.clone(),
            diagnostics.clone(),
        ));
    }

    Ok(StyledDocument {
        title: doc.title.clone(),
        lang: doc.lang.clone(),
        nodes: styled_nodes,
    })
}

fn style_node(
    node: &NormalizedNode,
    parent_style: &ComputedStyle,
    rules: &[CssRule],
    source_label: Option<&str>,
    limits: &RenderLimits,
    resolver: &dyn ResourceResolver,
    diagnostics: &mut Vec<Diagnostic>,
) -> Result<StyledNode, RenderError> {
    match node {
        NormalizedNode::Text(t) => Ok(StyledNode::Text(t.clone())),
        NormalizedNode::LineBreak => Ok(StyledNode::LineBreak),
        NormalizedNode::Element(elem) => {
            let is_block = is_block_tag(&elem.tag);
            let mut computed = ComputedStyle::inherit_from(parent_style, is_block);
            apply_ua_defaults(&elem.tag, parent_style.font_size_pt, &mut computed);

            type CascadeKey = (bool, (usize, usize, usize), usize);
            let mut matched: Vec<(CascadeKey, &ParsedDeclaration)> = Vec::new();
            for rule in rules {
                let best_spec = rule
                    .selectors
                    .iter()
                    .filter(|s| s.matches(elem))
                    .map(SimpleSelector::specificity)
                    .max();
                if let Some(spec) = best_spec {
                    for decl in &rule.declarations {
                        matched.push(((decl.important, spec, rule.order), decl));
                    }
                }
            }
            matched.sort_by_key(|(key, _)| *key);
            for (_, decl) in matched {
                apply_declaration(&decl.value, parent_style.font_size_pt, &mut computed);
            }

            if let Some(inline_css) = &elem.inline_style {
                let inline_decls = parse_declaration_block(
                    inline_css,
                    elem.line,
                    1,
                    source_label,
                    limits,
                    resolver,
                    diagnostics,
                )?;
                let mut normal = Vec::new();
                let mut important = Vec::new();
                for d in inline_decls {
                    if d.important {
                        important.push(d);
                    } else {
                        normal.push(d);
                    }
                }
                for d in normal.into_iter().chain(important) {
                    apply_declaration(&d.value, parent_style.font_size_pt, &mut computed);
                }
            }

            let mut children = Vec::with_capacity(elem.children.len());
            for child in &elem.children {
                children.push(style_node(
                    child,
                    &computed,
                    rules,
                    source_label,
                    limits,
                    resolver,
                    diagnostics,
                )?);
            }

            Ok(StyledNode::Element {
                tag: elem.tag.clone(),
                style: computed,
                children,
            })
        }
    }
}

fn is_block_tag(tag: &str) -> bool {
    matches!(
        tag,
        "body"
            | "p"
            | "div"
            | "h1"
            | "h2"
            | "h3"
            | "h4"
            | "h5"
            | "h6"
            | "pre"
            | "section"
            | "article"
            | "main"
            | "header"
            | "footer"
    )
}

fn apply_ua_defaults(tag: &str, parent_font_size: f32, style: &mut ComputedStyle) {
    match tag {
        "h1" => {
            style.font_size_pt = parent_font_size * 2.0;
            style.font_weight = FontWeight::BOLD;
            style.margin_top_pt = 12.0;
            style.margin_bottom_pt = 8.0;
        }
        "h2" => {
            style.font_size_pt = parent_font_size * 1.5;
            style.font_weight = FontWeight::BOLD;
            style.margin_top_pt = 10.0;
            style.margin_bottom_pt = 6.0;
        }
        "h3" => {
            style.font_size_pt = parent_font_size * 1.17;
            style.font_weight = FontWeight::BOLD;
            style.margin_top_pt = 8.0;
            style.margin_bottom_pt = 5.0;
        }
        "h4" => {
            style.font_weight = FontWeight::BOLD;
            style.margin_top_pt = 6.0;
            style.margin_bottom_pt = 4.0;
        }
        "h5" => {
            style.font_size_pt = parent_font_size * 0.83;
            style.font_weight = FontWeight::BOLD;
        }
        "h6" => {
            style.font_size_pt = parent_font_size * 0.67;
            style.font_weight = FontWeight::BOLD;
        }
        "p" => {
            style.margin_top_pt = 0.0;
            style.margin_bottom_pt = 8.0;
        }
        "strong" | "b" => {
            style.font_weight = FontWeight::BOLD;
        }
        "em" | "i" => {
            style.font_style = FontStyle::Italic;
        }
        "code" => {
            style.font_family = vec!["monospace".to_string()];
        }
        "pre" => {
            style.font_family = vec!["monospace".to_string()];
            style.white_space = WhiteSpace::Pre;
            style.margin_top_pt = 6.0;
            style.margin_bottom_pt = 6.0;
        }
        _ => {}
    }
}

fn apply_declaration(value: &CssPropertyValue, parent_font_size: f32, style: &mut ComputedStyle) {
    match value {
        CssPropertyValue::FontFamily(fams) => style.font_family = fams.clone(),
        CssPropertyValue::FontSize(fs) => {
            style.font_size_pt = match *fs {
                FontSizeValue::Pt(pt) => pt,
                FontSizeValue::Em(em) => (parent_font_size * em).max(1.0),
                FontSizeValue::Percent(pct) => (parent_font_size * pct / 100.0).max(1.0),
            };
        }
        CssPropertyValue::FontWeight(w) => style.font_weight = *w,
        CssPropertyValue::FontStyle(s) => style.font_style = *s,
        CssPropertyValue::LineHeight(lh) => style.line_height = *lh,
        CssPropertyValue::WhiteSpace(ws) => style.white_space = *ws,
        CssPropertyValue::TextAlign(ta) => style.text_align = *ta,
        CssPropertyValue::Color(c) => style.color = *c,
        CssPropertyValue::MarginTop(m) => style.margin_top_pt = *m,
        CssPropertyValue::MarginRight(m) => style.margin_right_pt = *m,
        CssPropertyValue::MarginBottom(m) => style.margin_bottom_pt = *m,
        CssPropertyValue::MarginLeft(m) => style.margin_left_pt = *m,
        CssPropertyValue::MarginAll([t, r, b, l]) => {
            style.margin_top_pt = *t;
            style.margin_right_pt = *r;
            style.margin_bottom_pt = *b;
            style.margin_left_pt = *l;
        }
        CssPropertyValue::DirectionLtr => {}
    }
}

#[allow(clippy::too_many_arguments)]
fn parse_stylesheet(
    css: &str,
    base_line: usize,
    source_label: Option<&str>,
    limits: &RenderLimits,
    resolver: &dyn ResourceResolver,
    order: &mut usize,
    out_rules: &mut Vec<CssRule>,
    diagnostics: &mut Vec<Diagnostic>,
) -> Result<(), RenderError> {
    let cleaned = strip_css_comments(css);
    let bytes = cleaned.as_bytes();
    let mut i = 0usize;
    let mut line = base_line;
    let mut col = 1usize;

    while i < bytes.len() {
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            advance_pos(bytes[i], &mut line, &mut col);
            i += 1;
        }
        if i >= bytes.len() {
            break;
        }

        if bytes[i] == b'@' {
            let at_line = line;
            let at_col = col;
            let start = i;
            let mut depth = 0usize;
            while i < bytes.len() {
                let b = bytes[i];
                advance_pos(b, &mut line, &mut col);
                i += 1;
                if b == b'{' {
                    depth += 1;
                } else if b == b'}' {
                    if depth <= 1 {
                        break;
                    }
                    depth -= 1;
                } else if b == b';' && depth == 0 {
                    break;
                }
            }
            let stmt = cleaned[start..i].trim();
            let loc = make_location(at_line, at_col, source_label);
            if stmt.to_ascii_lowercase().starts_with("@import")
                && let Some(uri) = extract_url_or_string(stmt)
                && let Err(ResourceError::Denied(msg)) =
                    resolver.resolve(&uri, limits.max_resource_bytes)
            {
                diagnostics.push(
                    Diagnostic::new(
                        DiagnosticKind::Error,
                        "resource-denied",
                        PipelineStage::Styles,
                        "@import",
                        msg,
                    )
                    .with_location(Some(loc))
                    .with_affects_layout(true),
                );
                return Err(RenderError::new(
                    ErrorCode::ResourceDenied,
                    PipelineStage::Styles,
                    format!("CSS @import denied: {uri}"),
                    diagnostics.clone(),
                ));
            }
            let at_name = stmt
                .split(|c: char| c.is_ascii_whitespace() || c == '{' || c == ';')
                .next()
                .unwrap_or("@rule");
            diagnostics.push(
                Diagnostic::new(
                    DiagnosticKind::Unsupported,
                    "unsupported-css-at-rule",
                    PipelineStage::Styles,
                    at_name,
                    format!("CSS at-rule {at_name} is not supported in M1"),
                )
                .with_location(Some(loc))
                .with_affects_layout(true),
            );
            continue;
        }

        let sel_start = i;
        let sel_line = line;
        let sel_col = col;
        while i < bytes.len() && bytes[i] != b'{' {
            advance_pos(bytes[i], &mut line, &mut col);
            i += 1;
        }
        if i >= bytes.len() {
            let loc = make_location(sel_line, sel_col, source_label);
            diagnostics.push(
                Diagnostic::new(
                    DiagnosticKind::IgnoredByStandard,
                    "css-syntax-ignored",
                    PipelineStage::Styles,
                    "stylesheet",
                    "trailing CSS selector without declaration block ignored per CSS syntax",
                )
                .with_location(Some(loc))
                .with_affects_layout(false),
            );
            break;
        }
        let selector_text = cleaned[sel_start..i].trim();
        advance_pos(bytes[i], &mut line, &mut col); // '{'
        i += 1;

        let body_start = i;
        let body_line = line;
        let body_col = col;
        let mut brace_depth = 1usize;
        while i < bytes.len() && brace_depth > 0 {
            if bytes[i] == b'{' {
                brace_depth += 1;
            } else if bytes[i] == b'}' {
                brace_depth -= 1;
                if brace_depth == 0 {
                    break;
                }
            }
            advance_pos(bytes[i], &mut line, &mut col);
            i += 1;
        }
        let body_end = i;
        if i < bytes.len() && bytes[i] == b'}' {
            advance_pos(bytes[i], &mut line, &mut col);
            i += 1;
        }

        let block_text = &cleaned[body_start..body_end];
        // Always diagnose declarations inside the block even if the selector does not match.
        let declarations = parse_declaration_block(
            block_text,
            body_line,
            body_col,
            source_label,
            limits,
            resolver,
            diagnostics,
        )?;

        let selectors = parse_selector_list(
            selector_text,
            make_location(sel_line, sel_col, source_label),
            diagnostics,
        );
        if !selectors.is_empty() && !declarations.is_empty() {
            *order += 1;
            out_rules.push(CssRule {
                selectors,
                declarations,
                order: *order,
            });
        }
    }
    Ok(())
}

fn parse_selector_list(
    text: &str,
    loc: SourceLocation,
    diagnostics: &mut Vec<Diagnostic>,
) -> Vec<SimpleSelector> {
    let mut result = Vec::new();
    for raw in text.split(',') {
        let part = raw.trim();
        if part.is_empty() {
            continue;
        }
        if let Some(sel) = parse_simple_selector(part) {
            result.push(sel);
        } else {
            diagnostics.push(
                Diagnostic::new(
                    DiagnosticKind::Unsupported,
                    "unsupported-css-selector",
                    PipelineStage::Styles,
                    part,
                    format!("CSS selector '{part}' is not supported in M1"),
                )
                .with_location(Some(loc.clone()))
                .with_affects_layout(true),
            );
        }
    }
    result
}

fn parse_simple_selector(part: &str) -> Option<SimpleSelector> {
    if part == "*" {
        return Some(SimpleSelector {
            tag: None,
            id: None,
            classes: Vec::new(),
            universal: true,
        });
    }
    if part.contains(char::is_whitespace)
        || part.contains('>')
        || part.contains('+')
        || part.contains('~')
        || part.contains('[')
        || part.contains(':')
    {
        return None;
    }

    let mut tag = None;
    let mut id = None;
    let mut classes = Vec::new();
    let mut rest = part;

    let first_sep = rest.find(['.', '#']);
    let head = match first_sep {
        Some(idx) => {
            let h = &rest[..idx];
            rest = &rest[idx..];
            h
        }
        None => {
            rest = "";
            part
        }
    };

    if !head.is_empty() {
        if head == "*" {
            // universal prefix
        } else if is_css_ident(head) {
            tag = Some(head.to_ascii_lowercase());
        } else {
            return None;
        }
    }

    while !rest.is_empty() {
        let sigil = rest.as_bytes()[0];
        let tail = &rest[1..];
        let next = tail.find(['.', '#']).unwrap_or(tail.len());
        let ident = &tail[..next];
        if !is_css_ident(ident) {
            return None;
        }
        if sigil == b'.' {
            classes.push(ident.to_string());
        } else if sigil == b'#' {
            if id.is_some() {
                return None;
            }
            id = Some(ident.to_string());
        }
        rest = &tail[next..];
    }

    Some(SimpleSelector {
        tag,
        id,
        classes,
        universal: head == "*",
    })
}

fn is_css_ident(s: &str) -> bool {
    !s.is_empty()
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

fn parse_declaration_block(
    block: &str,
    base_line: usize,
    base_col: usize,
    source_label: Option<&str>,
    limits: &RenderLimits,
    resolver: &dyn ResourceResolver,
    diagnostics: &mut Vec<Diagnostic>,
) -> Result<Vec<ParsedDeclaration>, RenderError> {
    let cleaned = strip_css_comments(block);
    let mut result = Vec::new();
    let mut cur_line = base_line;
    let mut cur_col = base_col;

    for raw_decl in cleaned.split(';') {
        let decl_line = cur_line;
        let decl_col = cur_col;
        for b in raw_decl.bytes() {
            advance_pos(b, &mut cur_line, &mut cur_col);
        }
        advance_pos(b';', &mut cur_line, &mut cur_col);

        let trimmed = raw_decl.trim();
        if trimmed.is_empty() {
            continue;
        }

        let lead_ws = raw_decl.len() - raw_decl.trim_start().len();
        let mut loc_line = decl_line;
        let mut loc_col = decl_col;
        for &b in &raw_decl.as_bytes()[..lead_ws] {
            advance_pos(b, &mut loc_line, &mut loc_col);
        }
        let loc = make_location(loc_line, loc_col, source_label);

        let Some((raw_prop, raw_val)) = trimmed.split_once(':') else {
            diagnostics.push(
                Diagnostic::new(
                    DiagnosticKind::IgnoredByStandard,
                    "css-syntax-ignored",
                    PipelineStage::Styles,
                    trimmed,
                    format!("malformed CSS declaration '{trimmed}' ignored by standard"),
                )
                .with_location(Some(loc))
                .with_affects_layout(false),
            );
            continue;
        };

        let prop = raw_prop.trim().to_ascii_lowercase();
        let val_trimmed = raw_val.trim();
        let (val_no_imp, important) = match val_trimmed.strip_suffix("!important") {
            Some(v) => (v.trim(), true),
            None => (val_trimmed, false),
        };

        if val_no_imp.to_ascii_lowercase().contains("url(")
            && let Some(uri) = extract_url_or_string(val_no_imp)
            && let Err(ResourceError::Denied(msg)) =
                resolver.resolve(&uri, limits.max_resource_bytes)
        {
            diagnostics.push(
                Diagnostic::new(
                    DiagnosticKind::Error,
                    "resource-denied",
                    PipelineStage::Styles,
                    &prop,
                    msg,
                )
                .with_location(Some(loc))
                .with_affects_layout(true),
            );
            return Err(RenderError::new(
                ErrorCode::ResourceDenied,
                PipelineStage::Styles,
                format!("CSS url() resource denied in {prop}: {uri}"),
                diagnostics.clone(),
            ));
        }

        match parse_supported_property(&prop, val_no_imp) {
            PropertyParse::Supported(value) => {
                result.push(ParsedDeclaration { value, important });
            }
            PropertyParse::UnsupportedFeature(msg) => {
                diagnostics.push(
                    Diagnostic::new(
                        DiagnosticKind::Unsupported,
                        "unsupported-css-value",
                        PipelineStage::Styles,
                        &prop,
                        msg,
                    )
                    .with_location(Some(loc))
                    .with_affects_layout(true),
                );
            }
            PropertyParse::InvalidValue => {
                diagnostics.push(
                    Diagnostic::new(
                        DiagnosticKind::IgnoredByStandard,
                        "css-invalid-value",
                        PipelineStage::Styles,
                        &prop,
                        format!(
                            "invalid CSS value '{val_no_imp}' for '{prop}' ignored per CSS specification"
                        ),
                    )
                    .with_location(Some(loc))
                    .with_affects_layout(false),
                );
            }
            PropertyParse::NotSupportedProp => {
                if KNOWN_UNIMPLEMENTED_CSS_PROPERTIES.contains(&prop.as_str()) {
                    diagnostics.push(
                        Diagnostic::new(
                            DiagnosticKind::Unsupported,
                            "unsupported-css-property",
                            PipelineStage::Styles,
                            &prop,
                            format!("CSS property '{prop}' is valid but not yet implemented in M1"),
                        )
                        .with_location(Some(loc))
                        .with_affects_layout(true),
                    );
                } else {
                    diagnostics.push(
                        Diagnostic::new(
                            DiagnosticKind::IgnoredByStandard,
                            "css-unknown-property",
                            PipelineStage::Styles,
                            &prop,
                            format!("unknown CSS property '{prop}' ignored per CSS specification"),
                        )
                        .with_location(Some(loc))
                        .with_affects_layout(false),
                    );
                }
            }
        }
    }

    Ok(result)
}

enum PropertyParse {
    Supported(CssPropertyValue),
    UnsupportedFeature(String),
    InvalidValue,
    NotSupportedProp,
}

fn parse_supported_property(prop: &str, val: &str) -> PropertyParse {
    if val.is_empty() {
        return PropertyParse::InvalidValue;
    }
    match prop {
        "font-family" => {
            let fams: Vec<String> = val
                .split(',')
                .map(|s| s.trim().trim_matches(|c| c == '\'' || c == '"').to_string())
                .filter(|s| !s.is_empty())
                .collect();
            if fams.is_empty() {
                PropertyParse::InvalidValue
            } else {
                PropertyParse::Supported(CssPropertyValue::FontFamily(fams))
            }
        }
        "font-size" => {
            let lower = val.to_ascii_lowercase();
            if let Some(pct) = lower
                .strip_suffix('%')
                .and_then(|n| n.trim().parse::<f32>().ok())
                && pct > 0.0
            {
                return PropertyParse::Supported(CssPropertyValue::FontSize(
                    FontSizeValue::Percent(pct),
                ));
            }
            if let Some(em) = lower
                .strip_suffix("em")
                .and_then(|n| n.trim().parse::<f32>().ok())
                && em > 0.0
            {
                return PropertyParse::Supported(CssPropertyValue::FontSize(FontSizeValue::Em(em)));
            }
            match parse_positive_length_pt(&lower) {
                Some(pt) if pt > 0.0 => {
                    PropertyParse::Supported(CssPropertyValue::FontSize(FontSizeValue::Pt(pt)))
                }
                _ => PropertyParse::InvalidValue,
            }
        }
        "font-weight" => match val.to_ascii_lowercase().as_str() {
            "normal" => PropertyParse::Supported(CssPropertyValue::FontWeight(FontWeight::NORMAL)),
            "bold" => PropertyParse::Supported(CssPropertyValue::FontWeight(FontWeight::BOLD)),
            other => match other.parse::<u16>() {
                Ok(n) if (1..=1000).contains(&n) => {
                    PropertyParse::Supported(CssPropertyValue::FontWeight(FontWeight(n)))
                }
                _ => PropertyParse::InvalidValue,
            },
        },
        "font-style" => match val.to_ascii_lowercase().as_str() {
            "normal" => PropertyParse::Supported(CssPropertyValue::FontStyle(FontStyle::Normal)),
            "italic" => PropertyParse::Supported(CssPropertyValue::FontStyle(FontStyle::Italic)),
            "oblique" => PropertyParse::Supported(CssPropertyValue::FontStyle(FontStyle::Oblique)),
            _ => PropertyParse::InvalidValue,
        },
        "line-height" => {
            let lower = val.to_ascii_lowercase();
            if lower == "normal" {
                return PropertyParse::Supported(CssPropertyValue::LineHeight(LineHeight::Normal));
            }
            if let Ok(num) = lower.parse::<f32>()
                && num > 0.0
            {
                return PropertyParse::Supported(CssPropertyValue::LineHeight(
                    LineHeight::Multiplier(num),
                ));
            }
            if let Some(pt) = parse_positive_length_pt(&lower)
                && pt > 0.0
            {
                return PropertyParse::Supported(CssPropertyValue::LineHeight(
                    LineHeight::LengthPt(pt),
                ));
            }
            PropertyParse::InvalidValue
        }
        "white-space" => match val.to_ascii_lowercase().as_str() {
            "normal" => PropertyParse::Supported(CssPropertyValue::WhiteSpace(WhiteSpace::Normal)),
            "pre" => PropertyParse::Supported(CssPropertyValue::WhiteSpace(WhiteSpace::Pre)),
            "pre-wrap" => {
                PropertyParse::Supported(CssPropertyValue::WhiteSpace(WhiteSpace::PreWrap))
            }
            "nowrap" => PropertyParse::Supported(CssPropertyValue::WhiteSpace(WhiteSpace::NoWrap)),
            _ => PropertyParse::InvalidValue,
        },
        "text-align" => match val.to_ascii_lowercase().as_str() {
            "left" | "start" => {
                PropertyParse::Supported(CssPropertyValue::TextAlign(TextAlign::Left))
            }
            "center" => PropertyParse::Supported(CssPropertyValue::TextAlign(TextAlign::Center)),
            "right" | "end" => {
                PropertyParse::Supported(CssPropertyValue::TextAlign(TextAlign::Right))
            }
            "justify" => PropertyParse::UnsupportedFeature(
                "text-align: justify is not supported in M1".to_string(),
            ),
            _ => PropertyParse::InvalidValue,
        },
        "color" => match parse_color(val) {
            Some(c) => PropertyParse::Supported(CssPropertyValue::Color(c)),
            None => PropertyParse::InvalidValue,
        },
        "margin-top" => match parse_nonneg_length_pt(&val.to_ascii_lowercase()) {
            Some(pt) => PropertyParse::Supported(CssPropertyValue::MarginTop(pt)),
            None => PropertyParse::InvalidValue,
        },
        "margin-right" => match parse_nonneg_length_pt(&val.to_ascii_lowercase()) {
            Some(pt) => PropertyParse::Supported(CssPropertyValue::MarginRight(pt)),
            None => PropertyParse::InvalidValue,
        },
        "margin-bottom" => match parse_nonneg_length_pt(&val.to_ascii_lowercase()) {
            Some(pt) => PropertyParse::Supported(CssPropertyValue::MarginBottom(pt)),
            None => PropertyParse::InvalidValue,
        },
        "margin-left" => match parse_nonneg_length_pt(&val.to_ascii_lowercase()) {
            Some(pt) => PropertyParse::Supported(CssPropertyValue::MarginLeft(pt)),
            None => PropertyParse::InvalidValue,
        },
        "margin" => {
            let parts: Option<Vec<f32>> = val
                .split_whitespace()
                .map(|p| parse_nonneg_length_pt(&p.to_ascii_lowercase()))
                .collect();
            match parts.as_deref() {
                Some([a]) => {
                    PropertyParse::Supported(CssPropertyValue::MarginAll([*a, *a, *a, *a]))
                }
                Some([v, h]) => {
                    PropertyParse::Supported(CssPropertyValue::MarginAll([*v, *h, *v, *h]))
                }
                Some([t, h, b]) => {
                    PropertyParse::Supported(CssPropertyValue::MarginAll([*t, *h, *b, *h]))
                }
                Some([t, r, b, l]) => {
                    PropertyParse::Supported(CssPropertyValue::MarginAll([*t, *r, *b, *l]))
                }
                _ => PropertyParse::InvalidValue,
            }
        }
        "direction" => match val.to_ascii_lowercase().as_str() {
            "ltr" => PropertyParse::Supported(CssPropertyValue::DirectionLtr),
            "rtl" => PropertyParse::UnsupportedFeature(
                "direction: rtl requires the M8 bidi pipeline".to_string(),
            ),
            _ => PropertyParse::InvalidValue,
        },
        _ => PropertyParse::NotSupportedProp,
    }
}

fn parse_positive_length_pt(s: &str) -> Option<f32> {
    parse_nonneg_length_pt(s).filter(|&v| v > 0.0)
}

fn parse_nonneg_length_pt(s: &str) -> Option<f32> {
    let val = if s == "0" {
        Some(0.0)
    } else if let Some(num) = s.strip_suffix("pt") {
        num.trim().parse::<f32>().ok()
    } else if let Some(num) = s.strip_suffix("px") {
        num.trim().parse::<f32>().ok().map(|px| px * 0.75)
    } else if let Some(num) = s.strip_suffix("mm") {
        num.trim().parse::<f32>().ok().map(|mm| mm * 72.0 / 25.4)
    } else {
        None
    };
    val.filter(|v| v.is_finite() && *v >= 0.0)
}

fn parse_color(raw: &str) -> Option<Color> {
    let lower = raw.trim().to_ascii_lowercase();
    if let Some(hex) = lower.strip_prefix('#') {
        if hex.len() == 3 {
            let r = u8::from_str_radix(&hex[0..1], 16).ok()? * 17;
            let g = u8::from_str_radix(&hex[1..2], 16).ok()? * 17;
            let b = u8::from_str_radix(&hex[2..3], 16).ok()? * 17;
            return Some(Color {
                r: f32::from(r) / 255.0,
                g: f32::from(g) / 255.0,
                b: f32::from(b) / 255.0,
            });
        }
        if hex.len() == 6 {
            let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
            let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
            let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
            return Some(Color {
                r: f32::from(r) / 255.0,
                g: f32::from(g) / 255.0,
                b: f32::from(b) / 255.0,
            });
        }
        return None;
    }
    match lower.as_str() {
        "black" => Some(Color::BLACK),
        "white" => Some(Color {
            r: 1.0,
            g: 1.0,
            b: 1.0,
        }),
        "red" => Some(Color {
            r: 1.0,
            g: 0.0,
            b: 0.0,
        }),
        "green" => Some(Color {
            r: 0.0,
            g: 0.5019608,
            b: 0.0,
        }),
        "blue" => Some(Color {
            r: 0.0,
            g: 0.0,
            b: 1.0,
        }),
        "gray" | "grey" => Some(Color {
            r: 0.5019608,
            g: 0.5019608,
            b: 0.5019608,
        }),
        "navy" => Some(Color {
            r: 0.0,
            g: 0.0,
            b: 0.5019608,
        }),
        _ => None,
    }
}

fn strip_css_comments(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let bytes = input.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if i + 1 < bytes.len() && bytes[i] == b'/' && bytes[i + 1] == b'*' {
            i += 2;
            while i + 1 < bytes.len() && !(bytes[i] == b'*' && bytes[i + 1] == b'/') {
                if bytes[i] == b'\n' {
                    out.push('\n');
                }
                i += 1;
            }
            if i + 1 < bytes.len() {
                i += 2;
            }
        } else {
            let ch = input[i..].chars().next().unwrap();
            out.push(ch);
            i += ch.len_utf8();
        }
    }
    out
}

fn extract_url_or_string(stmt: &str) -> Option<String> {
    if let Some(pos) = stmt.to_ascii_lowercase().find("url(") {
        let rest = &stmt[pos + 4..];
        let end = rest.find(')')?;
        return Some(rest[..end].trim().trim_matches(['\'', '"']).to_string());
    }
    let quote_pos = stmt.find(['\'', '"'])?;
    let quote = stmt.as_bytes()[quote_pos] as char;
    let rest = &stmt[quote_pos + 1..];
    let end = rest.find(quote)?;
    Some(rest[..end].trim().to_string())
}

fn advance_pos(b: u8, line: &mut usize, col: &mut usize) {
    if b == b'\n' {
        *line += 1;
        *col = 1;
    } else {
        *col += 1;
    }
}

fn make_location(line: usize, column: usize, source: Option<&str>) -> SourceLocation {
    let mut loc = SourceLocation::new(line, column);
    if let Some(src) = source {
        loc = loc.with_source(src);
    }
    loc
}
