//! Stage 3: Safe CSS parsing, standard-ignored vs. unimplemented diagnostics,
//! cascade specificity, inheritance, box model, tables, `@page`, and computed styles.

use std::collections::BTreeMap;
use std::sync::Arc;

use crate::assets::{AssetCache, DecodedImage, resolve_asset_uri};
use crate::diagnostics::{
    CompatibilityMode, Diagnostic, DiagnosticKind, ErrorCode, PipelineStage, RenderError,
    SourceLocation,
};
use crate::fonts::{FontCatalog, FontFaceData, FontStyle, FontWeight};
use crate::normalize::{NormalizedDocument, NormalizedElement, NormalizedNode};
use crate::options::{
    Margins, PageOptions, PageSize, RenderLimits, ResourceError, ResourceResolver,
};
use crate::svg::SvgTree;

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

/// Computed CSS `display` value.
#[derive(Debug, Clone, Copy, Default, Eq, PartialEq, Hash)]
pub enum Display {
    Block,
    #[default]
    Inline,
    None,
    Table,
    TableHeaderGroup,
    TableRowGroup,
    TableFooterGroup,
    TableRow,
    TableCell,
    TableColumn,
    TableColumnGroup,
}

impl Display {
    pub fn is_block_like(self) -> bool {
        matches!(
            self,
            Self::Block
                | Self::Table
                | Self::TableHeaderGroup
                | Self::TableRowGroup
                | Self::TableFooterGroup
                | Self::TableRow
                | Self::TableCell
        )
    }
}

/// Computed CSS `box-sizing` value.
#[derive(Debug, Clone, Copy, Default, Eq, PartialEq, Hash)]
pub enum BoxSizing {
    #[default]
    ContentBox,
    BorderBox,
}

/// Computed CSS width/height dimension.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub enum Dimension {
    #[default]
    Auto,
    Pt(f32),
    Percent(f32),
}

impl Dimension {
    pub fn resolve(self, containing_pt: f32) -> Option<f32> {
        match self {
            Self::Auto => None,
            Self::Pt(pt) => Some(pt.max(0.0)),
            Self::Percent(pct) => Some((containing_pt * pct / 100.0).max(0.0)),
        }
    }
}

/// Computed CSS length or percentage (for padding/margin).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum LengthOrPercent {
    Pt(f32),
    Percent(f32),
}

impl Default for LengthOrPercent {
    fn default() -> Self {
        Self::Pt(0.0)
    }
}

impl LengthOrPercent {
    pub fn resolve(self, containing_width_pt: f32) -> f32 {
        match self {
            Self::Pt(pt) => pt.max(0.0),
            Self::Percent(pct) => (containing_width_pt * pct / 100.0).max(0.0),
        }
    }

    pub fn as_pt_or_zero(self) -> f32 {
        match self {
            Self::Pt(pt) => pt.max(0.0),
            Self::Percent(_) => 0.0,
        }
    }
}

/// Computed CSS `border-*-style` value.
#[derive(Debug, Clone, Copy, Default, Eq, PartialEq, Hash)]
pub enum BorderStyle {
    #[default]
    None,
    Hidden,
    Solid,
}

/// Computed CSS border for one box edge.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BorderSide {
    pub width_pt: f32,
    pub style: BorderStyle,
    /// `None` means `currentColor` (computed `color` of the element).
    pub color: Option<Color>,
}

impl Default for BorderSide {
    fn default() -> Self {
        Self {
            // CSS initial `border-width` is `medium` (3px = 2.25pt), unused while style is `none`.
            width_pt: 2.25,
            style: BorderStyle::None,
            color: None,
        }
    }
}

impl BorderSide {
    pub const NONE: Self = Self {
        width_pt: 2.25,
        style: BorderStyle::None,
        color: None,
    };

    pub fn effective_width_pt(self) -> f32 {
        match self.style {
            BorderStyle::None | BorderStyle::Hidden => 0.0,
            BorderStyle::Solid => self.width_pt.max(0.0),
        }
    }

    pub fn effective_color(self, fallback_color: Color) -> Color {
        self.color.unwrap_or(fallback_color)
    }
}

/// Computed CSS `border-collapse` value (inherited).
#[derive(Debug, Clone, Copy, Default, Eq, PartialEq, Hash)]
pub enum BorderCollapse {
    #[default]
    Separate,
    Collapse,
}

/// Computed CSS `table-layout` value.
#[derive(Debug, Clone, Copy, Default, Eq, PartialEq, Hash)]
pub enum TableLayout {
    #[default]
    Auto,
    Fixed,
}

/// Computed CSS `vertical-align` value.
#[derive(Debug, Clone, Copy, Default, Eq, PartialEq, Hash)]
pub enum VerticalAlign {
    #[default]
    Baseline,
    Top,
    Middle,
    Bottom,
}

/// Computed CSS page break value.
#[derive(Debug, Clone, Copy, Default, Eq, PartialEq, Hash)]
pub enum BreakValue {
    #[default]
    Auto,
    Avoid,
    Page,
}

/// Content item inside a `@page` margin box (`@bottom-center`, etc.).
#[derive(Debug, Clone, Eq, PartialEq)]
pub enum PageMarginContentPart {
    Text(String),
    CounterPage,
    CounterPages,
}

/// Computed style and content for one `@page` margin box.
#[derive(Debug, Clone, PartialEq)]
pub struct PageMarginBoxStyle {
    pub content: Vec<PageMarginContentPart>,
    pub style: ComputedStyle,
}

/// Resolved `@page` rule properties and margin boxes.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PageStyle {
    pub size: Option<PageSize>,
    pub margins: Option<Margins>,
    pub top_left: Option<PageMarginBoxStyle>,
    pub top_center: Option<PageMarginBoxStyle>,
    pub top_right: Option<PageMarginBoxStyle>,
    pub bottom_left: Option<PageMarginBoxStyle>,
    pub bottom_center: Option<PageMarginBoxStyle>,
    pub bottom_right: Option<PageMarginBoxStyle>,
}

/// Computed RGB color in `0.0..=1.0`.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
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
    pub const WHITE: Self = Self {
        r: 1.0,
        g: 1.0,
        b: 1.0,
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
    pub display: Display,
    pub box_sizing: BoxSizing,
    pub width: Dimension,
    pub height: Dimension,
    pub min_width: Dimension,
    pub max_width: Dimension,
    pub min_height: Dimension,
    pub max_height: Dimension,
    pub margin_top_pt: f32,
    pub margin_right_pt: f32,
    pub margin_bottom_pt: f32,
    pub margin_left_pt: f32,
    pub margin_top: LengthOrPercent,
    pub margin_right: LengthOrPercent,
    pub margin_bottom: LengthOrPercent,
    pub margin_left: LengthOrPercent,
    pub padding_top: LengthOrPercent,
    pub padding_right: LengthOrPercent,
    pub padding_bottom: LengthOrPercent,
    pub padding_left: LengthOrPercent,
    pub background_color: Option<Color>,
    pub border_top: BorderSide,
    pub border_right: BorderSide,
    pub border_bottom: BorderSide,
    pub border_left: BorderSide,
    pub border_collapse: BorderCollapse,
    pub table_layout: TableLayout,
    pub vertical_align: VerticalAlign,
    pub break_before: BreakValue,
    pub break_after: BreakValue,
    pub break_inside: BreakValue,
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
            display: Display::Block,
            box_sizing: BoxSizing::ContentBox,
            width: Dimension::Auto,
            height: Dimension::Auto,
            min_width: Dimension::Auto,
            max_width: Dimension::Auto,
            min_height: Dimension::Auto,
            max_height: Dimension::Auto,
            margin_top_pt: 0.0,
            margin_right_pt: 0.0,
            margin_bottom_pt: 0.0,
            margin_left_pt: 0.0,
            margin_top: LengthOrPercent::Pt(0.0),
            margin_right: LengthOrPercent::Pt(0.0),
            margin_bottom: LengthOrPercent::Pt(0.0),
            margin_left: LengthOrPercent::Pt(0.0),
            padding_top: LengthOrPercent::Pt(0.0),
            padding_right: LengthOrPercent::Pt(0.0),
            padding_bottom: LengthOrPercent::Pt(0.0),
            padding_left: LengthOrPercent::Pt(0.0),
            background_color: None,
            border_top: BorderSide::NONE,
            border_right: BorderSide::NONE,
            border_bottom: BorderSide::NONE,
            border_left: BorderSide::NONE,
            border_collapse: BorderCollapse::Separate,
            table_layout: TableLayout::Auto,
            vertical_align: VerticalAlign::Baseline,
            break_before: BreakValue::Auto,
            break_after: BreakValue::Auto,
            break_inside: BreakValue::Auto,
            is_block: true,
        }
    }

    fn inherit_from(parent: &Self, display: Display) -> Self {
        Self {
            font_family: parent.font_family.clone(),
            font_size_pt: parent.font_size_pt,
            font_weight: parent.font_weight,
            font_style: parent.font_style,
            line_height: parent.line_height,
            white_space: parent.white_space,
            text_align: parent.text_align,
            color: parent.color,
            display,
            box_sizing: BoxSizing::ContentBox,
            width: Dimension::Auto,
            height: Dimension::Auto,
            min_width: Dimension::Auto,
            max_width: Dimension::Auto,
            min_height: Dimension::Auto,
            max_height: Dimension::Auto,
            margin_top_pt: 0.0,
            margin_right_pt: 0.0,
            margin_bottom_pt: 0.0,
            margin_left_pt: 0.0,
            margin_top: LengthOrPercent::Pt(0.0),
            margin_right: LengthOrPercent::Pt(0.0),
            margin_bottom: LengthOrPercent::Pt(0.0),
            margin_left: LengthOrPercent::Pt(0.0),
            padding_top: LengthOrPercent::Pt(0.0),
            padding_right: LengthOrPercent::Pt(0.0),
            padding_bottom: LengthOrPercent::Pt(0.0),
            padding_left: LengthOrPercent::Pt(0.0),
            background_color: None,
            border_top: BorderSide::NONE,
            border_right: BorderSide::NONE,
            border_bottom: BorderSide::NONE,
            border_left: BorderSide::NONE,
            border_collapse: parent.border_collapse,
            table_layout: TableLayout::Auto,
            vertical_align: VerticalAlign::Baseline,
            break_before: BreakValue::Auto,
            break_after: BreakValue::Auto,
            break_inside: BreakValue::Auto,
            is_block: display.is_block_like(),
        }
    }
}

/// Styled DOM node in Stage 3 IR.
#[derive(Debug, Clone, PartialEq)]
#[allow(clippy::large_enum_variant)]
pub enum StyledNode {
    Element {
        tag: String,
        style: ComputedStyle,
        attrs: BTreeMap<String, String>,
        image: Option<Arc<DecodedImage>>,
        svg: Option<Arc<SvgTree>>,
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
    pub page_style: PageStyle,
    pub custom_fonts: Vec<FontFaceData>,
    pub nodes: Vec<StyledNode>,
}

/// Known standard CSS properties not yet implemented.
/// Any declaration using one of these (even on a non-matching selector) emits
/// `DiagnosticKind::Unsupported` instead of `IgnoredByStandard`.
const KNOWN_UNIMPLEMENTED_CSS_PROPERTIES: &[&str] = &[
    "position",
    "top",
    "right",
    "bottom",
    "left",
    "float",
    "clear",
    "border-spacing",
    "border-radius",
    "background-image",
    "background-position",
    "background-repeat",
    "background-size",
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
    "orphans",
    "widows",
    "columns",
    "column-count",
    "column-gap",
    "content",
    "counter-reset",
    "counter-increment",
    "font-variant",
];

#[derive(Debug, Clone)]
struct CssRule {
    selectors: Vec<Selector>,
    declarations: Vec<ParsedDeclaration>,
    order: usize,
}

#[derive(Debug, Clone)]
struct Selector {
    current: SimpleSelector,
    adjacent: Option<SimpleSelector>,
}

impl Selector {
    fn specificity(&self) -> (usize, usize, usize) {
        let (a, b, c) = self.current.specificity();
        let (x, y, z) = self
            .adjacent
            .as_ref()
            .map_or((0, 0, 0), SimpleSelector::specificity);
        (a + x, b + y, c + z)
    }

    fn matches(&self, element: &NormalizedElement, previous: Option<&NormalizedElement>) -> bool {
        self.current.matches(element)
            && self
                .adjacent
                .as_ref()
                .is_none_or(|selector| previous.is_some_and(|element| selector.matches(element)))
    }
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

#[derive(Debug, Clone, Copy)]
enum FontSizeValue {
    Pt(f32),
    Em(f32),
    Percent(f32),
}

#[derive(Debug, Clone, Copy)]
enum LengthSpec {
    Pt(f32),
    Em(f32),
    Percent(f32),
}

impl LengthSpec {
    fn resolve_margin(self, font_size_pt: f32) -> LengthOrPercent {
        match self {
            Self::Pt(pt) => LengthOrPercent::Pt(pt),
            Self::Em(em) => LengthOrPercent::Pt((em * font_size_pt).max(0.0)),
            Self::Percent(pct) => LengthOrPercent::Percent(pct),
        }
    }

    fn resolve_padding(self, font_size_pt: f32) -> LengthOrPercent {
        self.resolve_margin(font_size_pt)
    }

    fn resolve_dimension(self, font_size_pt: f32) -> Dimension {
        match self {
            Self::Pt(pt) => Dimension::Pt(pt),
            Self::Em(em) => Dimension::Pt((em * font_size_pt).max(0.0)),
            Self::Percent(pct) => Dimension::Percent(pct),
        }
    }
}

#[derive(Debug, Clone, Copy)]
enum DimensionSpec {
    Auto,
    Length(LengthSpec),
}

#[derive(Debug, Clone, Copy)]
struct BorderSpec {
    width_pt: Option<f32>,
    style: Option<BorderStyle>,
    /// `Some(None)` = `currentColor`; `Some(Some(c))` = explicit color; `None` = unspecified.
    color: Option<Option<Color>>,
}

#[derive(Debug, Clone)]
enum CssPropertyValue {
    FontFamily(Vec<String>),
    FontSize(FontSizeValue),
    FontWeight(FontWeight),
    FontStyle(FontStyle),
    LineHeight(LineHeight),
    FontShorthand {
        style: FontStyle,
        weight: FontWeight,
        size: FontSizeValue,
        line_height: LineHeight,
        family: Vec<String>,
    },
    WhiteSpace(WhiteSpace),
    TextAlign(TextAlign),
    Color(Color),
    Display(Display),
    BoxSizing(BoxSizing),
    Width(DimensionSpec),
    Height(DimensionSpec),
    MinWidth(DimensionSpec),
    MaxWidth(DimensionSpec),
    MinHeight(DimensionSpec),
    MaxHeight(DimensionSpec),
    MarginTop(LengthSpec),
    MarginRight(LengthSpec),
    MarginBottom(LengthSpec),
    MarginLeft(LengthSpec),
    MarginAll([LengthSpec; 4]),
    PaddingTop(LengthSpec),
    PaddingRight(LengthSpec),
    PaddingBottom(LengthSpec),
    PaddingLeft(LengthSpec),
    PaddingAll([LengthSpec; 4]),
    BackgroundColor(Option<Color>),
    BorderAll(BorderSpec),
    BorderTop(BorderSpec),
    BorderRight(BorderSpec),
    BorderBottom(BorderSpec),
    BorderLeft(BorderSpec),
    BorderWidth([f32; 4]),
    BorderStyleAll([BorderStyle; 4]),
    BorderColorAll([Option<Color>; 4]),
    BorderTopWidth(f32),
    BorderRightWidth(f32),
    BorderBottomWidth(f32),
    BorderLeftWidth(f32),
    BorderTopStyle(BorderStyle),
    BorderRightStyle(BorderStyle),
    BorderBottomStyle(BorderStyle),
    BorderLeftStyle(BorderStyle),
    BorderTopColor(Option<Color>),
    BorderRightColor(Option<Color>),
    BorderBottomColor(Option<Color>),
    BorderLeftColor(Option<Color>),
    BorderCollapse(BorderCollapse),
    TableLayout(TableLayout),
    VerticalAlign(VerticalAlign),
    BreakBefore(BreakValue),
    BreakAfter(BreakValue),
    BreakInside(BreakValue),
    DirectionLtr,
}

#[derive(Debug, Clone)]
struct ParsedDeclaration {
    value: CssPropertyValue,
    important: bool,
}

/// Parses CSS stylesheets and inline styles, diagnoses every declaration, computes
/// inherited styles, resolves `@page` and `@font-face`, and enforces `CompatibilityMode::Strict`.
pub fn resolve_styles(
    doc: &NormalizedDocument,
    page: &PageOptions,
    mode: CompatibilityMode,
    limits: &RenderLimits,
    resolver: &dyn ResourceResolver,
    diagnostics: &mut Vec<Diagnostic>,
) -> Result<StyledDocument, RenderError> {
    let cache = AssetCache::default();
    resolve_styles_with_cache(doc, page, mode, limits, resolver, &cache, diagnostics)
}

/// Parses CSS stylesheets and inline styles using a shared content-addressed [`AssetCache`].
pub fn resolve_styles_with_cache(
    doc: &NormalizedDocument,
    page: &PageOptions,
    mode: CompatibilityMode,
    limits: &RenderLimits,
    resolver: &dyn ResourceResolver,
    cache: &AssetCache,
    diagnostics: &mut Vec<Diagnostic>,
) -> Result<StyledDocument, RenderError> {
    let mut rules = Vec::new();
    let mut order = 0usize;
    let mut page_style = PageStyle::default();
    let mut custom_fonts = Vec::new();

    for sheet in &doc.stylesheets {
        parse_stylesheet(
            &sheet.css,
            sheet.start_line,
            doc.source_label.as_deref(),
            doc.base_uri.as_deref(),
            page,
            limits,
            resolver,
            cache,
            &mut order,
            &mut rules,
            &mut page_style,
            &mut custom_fonts,
            diagnostics,
        )?;
    }

    let root_style = ComputedStyle::root_default(page);
    let styled_nodes = style_siblings(
        &doc.body,
        &root_style,
        &rules,
        doc.source_label.as_deref(),
        limits,
        resolver,
        diagnostics,
    )?;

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
        page_style,
        custom_fonts,
        nodes: styled_nodes,
    })
}

fn style_siblings(
    nodes: &[NormalizedNode],
    parent_style: &ComputedStyle,
    rules: &[CssRule],
    source_label: Option<&str>,
    limits: &RenderLimits,
    resolver: &dyn ResourceResolver,
    diagnostics: &mut Vec<Diagnostic>,
) -> Result<Vec<StyledNode>, RenderError> {
    let mut previous = None;
    let mut styled = Vec::with_capacity(nodes.len());
    for node in nodes {
        styled.push(style_node(
            node,
            previous,
            parent_style,
            rules,
            source_label,
            limits,
            resolver,
            diagnostics,
        )?);
        match node {
            NormalizedNode::Element(element) => previous = Some(element),
            NormalizedNode::LineBreak => previous = None,
            NormalizedNode::Text(_) => {}
        }
    }
    Ok(styled)
}

#[allow(clippy::too_many_arguments)]
fn style_node(
    node: &NormalizedNode,
    previous: Option<&NormalizedElement>,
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
            let default_display = default_display_for_tag(&elem.tag);
            let mut computed = ComputedStyle::inherit_from(parent_style, default_display);
            apply_ua_defaults(&elem.tag, parent_style.font_size_pt, &mut computed);

            type CascadeKey = (bool, u8, (usize, usize, usize), usize);
            let mut cascade: Vec<(CascadeKey, ParsedDeclaration)> = Vec::new();
            for rule in rules {
                let best_spec = rule
                    .selectors
                    .iter()
                    .filter(|s| s.matches(elem, previous))
                    .map(Selector::specificity)
                    .max();
                if let Some(spec) = best_spec {
                    for decl in &rule.declarations {
                        // Normal author stylesheet (origin=0) < normal inline (origin=1)
                        // < !important stylesheet (important=true, origin=0)
                        // < !important inline (important=true, origin=1)
                        cascade.push(((decl.important, 0, spec, rule.order), decl.clone()));
                    }
                }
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
                for (idx, decl) in inline_decls.into_iter().enumerate() {
                    cascade.push(((decl.important, 1, (0, 0, 0), idx), decl));
                }
            }

            cascade.sort_by_key(|(key, _)| *key);

            // Resolve font-size first so `em` units on margins/padding/width/UA defaults
            // resolve against this element's computed font-size per CSS Values & Units.
            let mut font_size_override = false;
            for (_, decl) in &cascade {
                match &decl.value {
                    CssPropertyValue::FontSize(fs) => {
                        computed.font_size_pt = resolve_font_size(*fs, parent_style.font_size_pt);
                        font_size_override = true;
                    }
                    CssPropertyValue::FontShorthand { size, .. } => {
                        computed.font_size_pt = resolve_font_size(*size, parent_style.font_size_pt);
                        font_size_override = true;
                    }
                    _ => {}
                }
            }

            if font_size_override {
                apply_ua_font_dependent_margins(&elem.tag, &mut computed);
            }

            for (_, decl) in &cascade {
                apply_declaration(&decl.value, parent_style.font_size_pt, &mut computed);
            }
            computed.is_block = computed.display.is_block_like();

            let children = style_siblings(
                &elem.children,
                &computed,
                rules,
                source_label,
                limits,
                resolver,
                diagnostics,
            )?;

            Ok(StyledNode::Element {
                tag: elem.tag.clone(),
                style: computed,
                attrs: elem.attrs.clone(),
                image: elem.image.clone(),
                svg: elem.svg.clone(),
                children,
            })
        }
    }
}

fn default_display_for_tag(tag: &str) -> Display {
    match tag {
        "body" | "p" | "div" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "pre" | "section"
        | "article" | "main" | "header" | "footer" | "figure" | "figcaption" => Display::Block,
        "table" => Display::Table,
        "thead" => Display::TableHeaderGroup,
        "tbody" => Display::TableRowGroup,
        "tfoot" => Display::TableFooterGroup,
        "tr" => Display::TableRow,
        "th" | "td" => Display::TableCell,
        "colgroup" => Display::TableColumnGroup,
        "col" => Display::TableColumn,
        _ => Display::Inline,
    }
}

fn apply_ua_defaults(tag: &str, parent_font_size: f32, style: &mut ComputedStyle) {
    match tag {
        "h1" => {
            style.font_size_pt = parent_font_size * 2.0;
            style.font_weight = FontWeight::BOLD;
            apply_ua_font_dependent_margins(tag, style);
        }
        "h2" => {
            style.font_size_pt = parent_font_size * 1.5;
            style.font_weight = FontWeight::BOLD;
            apply_ua_font_dependent_margins(tag, style);
        }
        "h3" => {
            style.font_size_pt = parent_font_size * 1.17;
            style.font_weight = FontWeight::BOLD;
            apply_ua_font_dependent_margins(tag, style);
        }
        "h4" => {
            style.font_weight = FontWeight::BOLD;
            set_uniform_vertical_margin(style, 6.0, 4.0);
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
            apply_ua_font_dependent_margins(tag, style);
        }
        "figure" => {
            apply_ua_font_dependent_margins(tag, style);
            style.margin_left_pt = 30.0;
            style.margin_right_pt = 30.0;
            style.margin_left = LengthOrPercent::Pt(30.0);
            style.margin_right = LengthOrPercent::Pt(30.0);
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
            set_uniform_vertical_margin(style, 6.0, 6.0);
        }
        "th" => {
            style.font_weight = FontWeight::BOLD;
            style.text_align = TextAlign::Center;
            style.vertical_align = VerticalAlign::Middle;
        }
        "td" => {
            style.vertical_align = VerticalAlign::Middle;
        }
        _ => {}
    }
}

fn apply_ua_font_dependent_margins(tag: &str, style: &mut ComputedStyle) {
    match tag {
        "h1" => {
            let m = style.font_size_pt * 0.67;
            set_uniform_vertical_margin(style, m, m);
        }
        "h2" => {
            let m = style.font_size_pt * 0.83;
            set_uniform_vertical_margin(style, m, m);
        }
        "h3" => {
            let m = style.font_size_pt * 1.0;
            set_uniform_vertical_margin(style, m, m);
        }
        "p" | "figure" => {
            let m = style.font_size_pt * 1.0;
            set_uniform_vertical_margin(style, m, m);
        }
        _ => {}
    }
}

fn set_uniform_vertical_margin(style: &mut ComputedStyle, top: f32, bottom: f32) {
    style.margin_top_pt = top;
    style.margin_bottom_pt = bottom;
    style.margin_top = LengthOrPercent::Pt(top);
    style.margin_bottom = LengthOrPercent::Pt(bottom);
}

fn resolve_font_size(fs: FontSizeValue, parent_font_size: f32) -> f32 {
    match fs {
        FontSizeValue::Pt(pt) => pt,
        FontSizeValue::Em(em) => (parent_font_size * em).max(1.0),
        FontSizeValue::Percent(pct) => (parent_font_size * pct / 100.0).max(1.0),
    }
}

fn apply_declaration(value: &CssPropertyValue, parent_font_size: f32, style: &mut ComputedStyle) {
    let elem_font_size = style.font_size_pt;
    match value {
        CssPropertyValue::FontFamily(fams) => style.font_family = fams.clone(),
        CssPropertyValue::FontSize(fs) => {
            style.font_size_pt = resolve_font_size(*fs, parent_font_size);
        }
        CssPropertyValue::FontWeight(w) => style.font_weight = *w,
        CssPropertyValue::FontStyle(s) => style.font_style = *s,
        CssPropertyValue::LineHeight(lh) => style.line_height = *lh,
        CssPropertyValue::FontShorthand {
            style: fs,
            weight,
            size,
            line_height,
            family,
        } => {
            style.font_style = *fs;
            style.font_weight = *weight;
            style.font_size_pt = resolve_font_size(*size, parent_font_size);
            style.line_height = *line_height;
            style.font_family = family.clone();
        }
        CssPropertyValue::WhiteSpace(ws) => style.white_space = *ws,
        CssPropertyValue::TextAlign(ta) => style.text_align = *ta,
        CssPropertyValue::Color(c) => style.color = *c,
        CssPropertyValue::Display(d) => {
            style.display = *d;
            style.is_block = d.is_block_like();
        }
        CssPropertyValue::BoxSizing(bs) => style.box_sizing = *bs,
        CssPropertyValue::Width(dim) => {
            style.width = match *dim {
                DimensionSpec::Auto => Dimension::Auto,
                DimensionSpec::Length(ls) => ls.resolve_dimension(elem_font_size),
            };
        }
        CssPropertyValue::Height(dim) => {
            style.height = match *dim {
                DimensionSpec::Auto => Dimension::Auto,
                DimensionSpec::Length(ls) => ls.resolve_dimension(elem_font_size),
            };
        }
        CssPropertyValue::MinWidth(dim) => {
            style.min_width = match *dim {
                DimensionSpec::Auto => Dimension::Auto,
                DimensionSpec::Length(ls) => ls.resolve_dimension(elem_font_size),
            };
        }
        CssPropertyValue::MaxWidth(dim) => {
            style.max_width = match *dim {
                DimensionSpec::Auto => Dimension::Auto,
                DimensionSpec::Length(ls) => ls.resolve_dimension(elem_font_size),
            };
        }
        CssPropertyValue::MinHeight(dim) => {
            style.min_height = match *dim {
                DimensionSpec::Auto => Dimension::Auto,
                DimensionSpec::Length(ls) => ls.resolve_dimension(elem_font_size),
            };
        }
        CssPropertyValue::MaxHeight(dim) => {
            style.max_height = match *dim {
                DimensionSpec::Auto => Dimension::Auto,
                DimensionSpec::Length(ls) => ls.resolve_dimension(elem_font_size),
            };
        }
        CssPropertyValue::MarginTop(m) => {
            let resolved = m.resolve_margin(elem_font_size);
            style.margin_top = resolved;
            style.margin_top_pt = resolved.as_pt_or_zero();
        }
        CssPropertyValue::MarginRight(m) => {
            let resolved = m.resolve_margin(elem_font_size);
            style.margin_right = resolved;
            style.margin_right_pt = resolved.as_pt_or_zero();
        }
        CssPropertyValue::MarginBottom(m) => {
            let resolved = m.resolve_margin(elem_font_size);
            style.margin_bottom = resolved;
            style.margin_bottom_pt = resolved.as_pt_or_zero();
        }
        CssPropertyValue::MarginLeft(m) => {
            let resolved = m.resolve_margin(elem_font_size);
            style.margin_left = resolved;
            style.margin_left_pt = resolved.as_pt_or_zero();
        }
        CssPropertyValue::MarginAll([t, r, b, l]) => {
            let rt = t.resolve_margin(elem_font_size);
            let rr = r.resolve_margin(elem_font_size);
            let rb = b.resolve_margin(elem_font_size);
            let rl = l.resolve_margin(elem_font_size);
            style.margin_top = rt;
            style.margin_right = rr;
            style.margin_bottom = rb;
            style.margin_left = rl;
            style.margin_top_pt = rt.as_pt_or_zero();
            style.margin_right_pt = rr.as_pt_or_zero();
            style.margin_bottom_pt = rb.as_pt_or_zero();
            style.margin_left_pt = rl.as_pt_or_zero();
        }
        CssPropertyValue::PaddingTop(p) => style.padding_top = p.resolve_padding(elem_font_size),
        CssPropertyValue::PaddingRight(p) => {
            style.padding_right = p.resolve_padding(elem_font_size);
        }
        CssPropertyValue::PaddingBottom(p) => {
            style.padding_bottom = p.resolve_padding(elem_font_size);
        }
        CssPropertyValue::PaddingLeft(p) => style.padding_left = p.resolve_padding(elem_font_size),
        CssPropertyValue::PaddingAll([t, r, b, l]) => {
            style.padding_top = t.resolve_padding(elem_font_size);
            style.padding_right = r.resolve_padding(elem_font_size);
            style.padding_bottom = b.resolve_padding(elem_font_size);
            style.padding_left = l.resolve_padding(elem_font_size);
        }
        CssPropertyValue::BackgroundColor(bg) => style.background_color = *bg,
        CssPropertyValue::BorderAll(spec) => {
            apply_border_spec(&mut style.border_top, *spec);
            apply_border_spec(&mut style.border_right, *spec);
            apply_border_spec(&mut style.border_bottom, *spec);
            apply_border_spec(&mut style.border_left, *spec);
        }
        CssPropertyValue::BorderTop(spec) => apply_border_spec(&mut style.border_top, *spec),
        CssPropertyValue::BorderRight(spec) => apply_border_spec(&mut style.border_right, *spec),
        CssPropertyValue::BorderBottom(spec) => apply_border_spec(&mut style.border_bottom, *spec),
        CssPropertyValue::BorderLeft(spec) => apply_border_spec(&mut style.border_left, *spec),
        CssPropertyValue::BorderWidth([t, r, b, l]) => {
            style.border_top.width_pt = *t;
            style.border_right.width_pt = *r;
            style.border_bottom.width_pt = *b;
            style.border_left.width_pt = *l;
        }
        CssPropertyValue::BorderStyleAll([t, r, b, l]) => {
            style.border_top.style = *t;
            style.border_right.style = *r;
            style.border_bottom.style = *b;
            style.border_left.style = *l;
        }
        CssPropertyValue::BorderColorAll([t, r, b, l]) => {
            style.border_top.color = *t;
            style.border_right.color = *r;
            style.border_bottom.color = *b;
            style.border_left.color = *l;
        }
        CssPropertyValue::BorderTopWidth(w) => style.border_top.width_pt = *w,
        CssPropertyValue::BorderRightWidth(w) => style.border_right.width_pt = *w,
        CssPropertyValue::BorderBottomWidth(w) => style.border_bottom.width_pt = *w,
        CssPropertyValue::BorderLeftWidth(w) => style.border_left.width_pt = *w,
        CssPropertyValue::BorderTopStyle(s) => style.border_top.style = *s,
        CssPropertyValue::BorderRightStyle(s) => style.border_right.style = *s,
        CssPropertyValue::BorderBottomStyle(s) => style.border_bottom.style = *s,
        CssPropertyValue::BorderLeftStyle(s) => style.border_left.style = *s,
        CssPropertyValue::BorderTopColor(c) => style.border_top.color = *c,
        CssPropertyValue::BorderRightColor(c) => style.border_right.color = *c,
        CssPropertyValue::BorderBottomColor(c) => style.border_bottom.color = *c,
        CssPropertyValue::BorderLeftColor(c) => style.border_left.color = *c,
        CssPropertyValue::BorderCollapse(bc) => style.border_collapse = *bc,
        CssPropertyValue::TableLayout(tl) => style.table_layout = *tl,
        CssPropertyValue::VerticalAlign(va) => style.vertical_align = *va,
        CssPropertyValue::BreakBefore(b) => style.break_before = *b,
        CssPropertyValue::BreakAfter(b) => style.break_after = *b,
        CssPropertyValue::BreakInside(b) => style.break_inside = *b,
        CssPropertyValue::DirectionLtr => {}
    }
}

fn apply_border_spec(side: &mut BorderSide, spec: BorderSpec) {
    // Border shorthand resets omitted subproperties to their CSS initial values (`medium`, `none`, `currentColor`).
    side.width_pt = spec.width_pt.unwrap_or(2.25);
    side.style = spec.style.unwrap_or(BorderStyle::None);
    side.color = spec.color.unwrap_or(None);
}

#[allow(clippy::too_many_arguments)]
fn parse_stylesheet(
    css: &str,
    base_line: usize,
    source_label: Option<&str>,
    base_uri: Option<&str>,
    page_opts: &PageOptions,
    limits: &RenderLimits,
    resolver: &dyn ResourceResolver,
    cache: &AssetCache,
    order: &mut usize,
    out_rules: &mut Vec<CssRule>,
    page_style: &mut PageStyle,
    custom_fonts: &mut Vec<FontFaceData>,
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
            let lower_stmt = stmt.to_ascii_lowercase();
            if lower_stmt.starts_with("@import")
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
            if at_name.eq_ignore_ascii_case("@page") {
                parse_page_at_rule(
                    stmt,
                    at_line,
                    at_col,
                    source_label,
                    page_opts,
                    limits,
                    resolver,
                    page_style,
                    diagnostics,
                )?;
                continue;
            }
            if at_name.eq_ignore_ascii_case("@font-face") {
                parse_font_face_rule(
                    stmt,
                    at_line,
                    at_col,
                    source_label,
                    base_uri,
                    limits,
                    resolver,
                    cache,
                    custom_fonts,
                    diagnostics,
                )?;
                continue;
            }
            diagnostics.push(
                Diagnostic::new(
                    DiagnosticKind::Unsupported,
                    "unsupported-css-at-rule",
                    PipelineStage::Styles,
                    at_name,
                    format!("CSS at-rule {at_name} is not supported in M2"),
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

#[allow(clippy::too_many_arguments)]
fn parse_page_at_rule(
    stmt: &str,
    base_line: usize,
    base_col: usize,
    source_label: Option<&str>,
    page_opts: &PageOptions,
    limits: &RenderLimits,
    resolver: &dyn ResourceResolver,
    page_style: &mut PageStyle,
    diagnostics: &mut Vec<Diagnostic>,
) -> Result<(), RenderError> {
    let loc = make_location(base_line, base_col, source_label);
    let Some(open_brace) = stmt.find('{') else {
        diagnostics.push(
            Diagnostic::new(
                DiagnosticKind::IgnoredByStandard,
                "css-syntax-ignored",
                PipelineStage::Styles,
                "@page",
                "malformed @page rule without block ignored",
            )
            .with_location(Some(loc))
            .with_affects_layout(false),
        );
        return Ok(());
    };
    let prelude = stmt["@page".len()..open_brace].trim();
    if !prelude.is_empty() {
        diagnostics.push(
            Diagnostic::new(
                DiagnosticKind::Unsupported,
                "unsupported-css-page-selector",
                PipelineStage::Styles,
                "@page",
                format!("@page selector '{prelude}' is outside M2 scope"),
            )
            .with_location(Some(loc))
            .with_affects_layout(true),
        );
        return Ok(());
    }
    let body = stmt[open_brace + 1..]
        .strip_suffix('}')
        .unwrap_or(&stmt[open_brace + 1..]);

    let mut page_decls_text = String::new();
    let mut margin_boxes: Vec<(String, String, usize)> = Vec::new();
    let bytes = body.as_bytes();
    let mut i = 0usize;
    let mut cur_line = base_line;
    while i < bytes.len() {
        if bytes[i] == b'@' {
            let box_line = cur_line;
            let start = i;
            let mut depth = 0usize;
            while i < bytes.len() {
                if bytes[i] == b'\n' {
                    cur_line += 1;
                }
                let b = bytes[i];
                i += 1;
                if b == b'{' {
                    depth += 1;
                } else if b == b'}' && depth <= 1 {
                    break;
                } else if b == b'}' {
                    depth -= 1;
                }
            }
            let sub = body[start..i].trim();
            if let Some(sub_open) = sub.find('{') {
                let name = sub[..sub_open].trim().to_ascii_lowercase();
                let inner = sub[sub_open + 1..]
                    .strip_suffix('}')
                    .unwrap_or(&sub[sub_open + 1..]);
                margin_boxes.push((name, inner.to_string(), box_line));
            }
            continue;
        }
        let ch = body[i..].chars().next().unwrap();
        if ch == '\n' {
            cur_line += 1;
        }
        page_decls_text.push(ch);
        i += ch.len_utf8();
    }

    let mut page_box_style = ComputedStyle::root_default(page_opts);
    // @page default line-height matches normal CSS unless overridden
    for raw_decl in page_decls_text.split(';') {
        let trimmed = raw_decl.trim();
        if trimmed.is_empty() {
            continue;
        }
        let Some((raw_prop, raw_val)) = trimmed.split_once(':') else {
            diagnostics.push(
                Diagnostic::new(
                    DiagnosticKind::IgnoredByStandard,
                    "css-syntax-ignored",
                    PipelineStage::Styles,
                    trimmed,
                    format!("malformed @page declaration '{trimmed}' ignored by standard"),
                )
                .with_location(Some(make_location(base_line, base_col, source_label)))
                .with_affects_layout(false),
            );
            continue;
        };
        let prop = raw_prop.trim().to_ascii_lowercase();
        let val = raw_val
            .trim()
            .strip_suffix("!important")
            .map(str::trim)
            .unwrap_or(raw_val.trim());
        match prop.as_str() {
            "size" => match parse_page_size(val) {
                Some(sz) => page_style.size = Some(sz),
                None => diagnostics.push(
                    Diagnostic::new(
                        DiagnosticKind::IgnoredByStandard,
                        "css-invalid-value",
                        PipelineStage::Styles,
                        "size",
                        format!("invalid @page size '{val}' ignored"),
                    )
                    .with_location(Some(make_location(base_line, base_col, source_label)))
                    .with_affects_layout(false),
                ),
            },
            _ => {
                if val.to_ascii_lowercase().contains("url(")
                    && let Some(uri) = extract_url_or_string(val)
                    && let Err(ResourceError::Denied(msg)) =
                        resolver.resolve(&uri, limits.max_resource_bytes)
                {
                    return Err(RenderError::new(
                        ErrorCode::ResourceDenied,
                        PipelineStage::Styles,
                        msg,
                        diagnostics.clone(),
                    ));
                }
                match parse_supported_property(&prop, val) {
                    PropertyParse::Supported(decl_val) => {
                        apply_declaration(
                            &decl_val,
                            page_opts.default_font_size_pt,
                            &mut page_box_style,
                        );
                        if matches!(
                            prop.as_str(),
                            "margin"
                                | "margin-top"
                                | "margin-right"
                                | "margin-bottom"
                                | "margin-left"
                        ) {
                            page_style.margins = Some(Margins {
                                top: page_box_style.margin_top_pt,
                                right: page_box_style.margin_right_pt,
                                bottom: page_box_style.margin_bottom_pt,
                                left: page_box_style.margin_left_pt,
                            });
                        }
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
                            .with_location(Some(make_location(base_line, base_col, source_label)))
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
                                format!("invalid @page value '{val}' for '{prop}' ignored"),
                            )
                            .with_location(Some(make_location(base_line, base_col, source_label)))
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
                                    format!("CSS property '{prop}' is not implemented in @page"),
                                )
                                .with_location(Some(make_location(
                                    base_line,
                                    base_col,
                                    source_label,
                                )))
                                .with_affects_layout(true),
                            );
                        }
                    }
                }
            }
        }
    }

    for (box_name, box_body, box_line) in margin_boxes {
        let mut style = page_box_style.clone();
        style.text_align = match box_name.as_str() {
            "@top-left" | "@bottom-left" => TextAlign::Left,
            "@top-center" | "@bottom-center" => TextAlign::Center,
            "@top-right" | "@bottom-right" => TextAlign::Right,
            other => {
                diagnostics.push(
                    Diagnostic::new(
                        DiagnosticKind::Unsupported,
                        "unsupported-css-page-margin-box",
                        PipelineStage::Styles,
                        other,
                        format!("@page margin box {other} is outside M2 scope"),
                    )
                    .with_location(Some(make_location(box_line, 1, source_label)))
                    .with_affects_layout(true),
                );
                continue;
            }
        };
        let mut content = Vec::new();
        for raw_decl in box_body.split(';') {
            let trimmed = raw_decl.trim();
            if trimmed.is_empty() {
                continue;
            }
            let Some((raw_prop, raw_val)) = trimmed.split_once(':') else {
                continue;
            };
            let prop = raw_prop.trim().to_ascii_lowercase();
            let val = raw_val
                .trim()
                .strip_suffix("!important")
                .map(str::trim)
                .unwrap_or(raw_val.trim());
            if prop == "content" {
                match parse_margin_box_content(val) {
                    Ok(parts) => content = parts,
                    Err(msg) => diagnostics.push(
                        Diagnostic::new(
                            DiagnosticKind::Unsupported,
                            "unsupported-css-content",
                            PipelineStage::Styles,
                            "content",
                            msg,
                        )
                        .with_location(Some(make_location(box_line, 1, source_label)))
                        .with_affects_layout(true),
                    ),
                }
            } else {
                match parse_supported_property(&prop, val) {
                    PropertyParse::Supported(v) => {
                        apply_declaration(&v, page_box_style.font_size_pt, &mut style);
                    }
                    PropertyParse::UnsupportedFeature(msg) => diagnostics.push(
                        Diagnostic::new(
                            DiagnosticKind::Unsupported,
                            "unsupported-css-value",
                            PipelineStage::Styles,
                            &prop,
                            msg,
                        )
                        .with_location(Some(make_location(box_line, 1, source_label)))
                        .with_affects_layout(true),
                    ),
                    PropertyParse::InvalidValue => diagnostics.push(
                        Diagnostic::new(
                            DiagnosticKind::IgnoredByStandard,
                            "css-invalid-value",
                            PipelineStage::Styles,
                            &prop,
                            format!("invalid value '{val}' for '{prop}' in {box_name}"),
                        )
                        .with_location(Some(make_location(box_line, 1, source_label)))
                        .with_affects_layout(false),
                    ),
                    PropertyParse::NotSupportedProp => {
                        if KNOWN_UNIMPLEMENTED_CSS_PROPERTIES.contains(&prop.as_str()) {
                            diagnostics.push(
                                Diagnostic::new(
                                    DiagnosticKind::Unsupported,
                                    "unsupported-css-property",
                                    PipelineStage::Styles,
                                    &prop,
                                    format!(
                                        "CSS property '{prop}' is not implemented in {box_name}"
                                    ),
                                )
                                .with_location(Some(make_location(box_line, 1, source_label)))
                                .with_affects_layout(true),
                            );
                        }
                    }
                }
            }
        }
        let box_style = PageMarginBoxStyle { content, style };
        match box_name.as_str() {
            "@top-left" => page_style.top_left = Some(box_style),
            "@top-center" => page_style.top_center = Some(box_style),
            "@top-right" => page_style.top_right = Some(box_style),
            "@bottom-left" => page_style.bottom_left = Some(box_style),
            "@bottom-center" => page_style.bottom_center = Some(box_style),
            "@bottom-right" => page_style.bottom_right = Some(box_style),
            _ => {}
        }
    }

    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn parse_font_face_rule(
    stmt: &str,
    base_line: usize,
    base_col: usize,
    source_label: Option<&str>,
    base_uri: Option<&str>,
    limits: &RenderLimits,
    resolver: &dyn ResourceResolver,
    cache: &AssetCache,
    custom_fonts: &mut Vec<FontFaceData>,
    diagnostics: &mut Vec<Diagnostic>,
) -> Result<(), RenderError> {
    let loc = make_location(base_line, base_col, source_label);
    let Some(open_brace) = stmt.find('{') else {
        diagnostics.push(
            Diagnostic::new(
                DiagnosticKind::IgnoredByStandard,
                "css-syntax-ignored",
                PipelineStage::Styles,
                "@font-face",
                "malformed @font-face rule without block ignored",
            )
            .with_location(Some(loc))
            .with_affects_layout(false),
        );
        return Ok(());
    };
    let body = stmt[open_brace + 1..]
        .strip_suffix('}')
        .unwrap_or(&stmt[open_brace + 1..]);

    let mut family: Option<String> = None;
    let mut weight = FontWeight::NORMAL;
    let mut style = FontStyle::Normal;
    let mut src_urls: Vec<(String, Option<String>)> = Vec::new();

    for raw_decl in split_declarations_respecting_parens(body) {
        let trimmed = raw_decl.trim();
        if trimmed.is_empty() {
            continue;
        }
        let Some((raw_prop, raw_val)) = trimmed.split_once(':') else {
            continue;
        };
        let prop = raw_prop.trim().to_ascii_lowercase();
        let val = raw_val.trim();
        match prop.as_str() {
            "font-family" => {
                family = parse_font_family(val).and_then(|mut f| f.drain(..).next());
            }
            "font-weight" => match val.to_ascii_lowercase().as_str() {
                "normal" => weight = FontWeight::NORMAL,
                "bold" => weight = FontWeight::BOLD,
                other => {
                    if let Ok(w) = other.parse::<u16>()
                        && (1..=1000).contains(&w)
                    {
                        weight = FontWeight(w);
                    }
                }
            },
            "font-style" => match val.to_ascii_lowercase().as_str() {
                "normal" => style = FontStyle::Normal,
                "italic" => style = FontStyle::Italic,
                "oblique" => style = FontStyle::Oblique,
                _ => {}
            },
            "src" => {
                src_urls.extend(parse_font_face_src(val));
            }
            "font-display" | "unicode-range" => {}
            _ => {}
        }
    }

    let Some(family_name) = family.filter(|s| !s.is_empty()) else {
        diagnostics.push(
            Diagnostic::new(
                DiagnosticKind::IgnoredByStandard,
                "css-invalid-value",
                PipelineStage::Styles,
                "@font-face",
                "@font-face missing font-family descriptor",
            )
            .with_location(Some(loc))
            .with_affects_layout(false),
        );
        return Ok(());
    };

    if custom_fonts.len() >= limits.max_fonts {
        return Err(RenderError::new(
            ErrorCode::LimitExceeded,
            PipelineStage::Styles,
            format!(
                "custom @font-face count exceeds max_fonts ({})",
                limits.max_fonts
            ),
            diagnostics.clone(),
        ));
    }

    let mut loaded = false;
    let mut last_error: Option<String> = None;
    for (url, format_hint) in &src_urls {
        if let Some(fmt) = format_hint
            && !matches!(
                fmt.to_ascii_lowercase().as_str(),
                "truetype" | "opentype" | "ttf" | "otf"
            )
        {
            continue;
        }
        match resolve_asset_uri(url, base_uri, resolver, limits.max_resource_bytes) {
            Ok(asset) => {
                if let Some(cached) = cache.get_font(asset.content_hash) {
                    custom_fonts.push(cached.with_descriptor(family_name.clone(), weight, style));
                    loaded = true;
                    break;
                }
                match FontCatalog::parse_face_bytes(
                    asset.bytes,
                    family_name.clone(),
                    None,
                    weight,
                    style,
                    "custom-@font-face",
                ) {
                    Ok(face) => {
                        cache.insert_font(asset.content_hash, Arc::new(face.clone()));
                        custom_fonts.push(face);
                        loaded = true;
                        break;
                    }
                    Err(err) => {
                        last_error = Some(err);
                    }
                }
            }
            Err(ResourceError::Denied(msg)) => {
                diagnostics.push(
                    Diagnostic::new(
                        DiagnosticKind::Error,
                        "resource-denied",
                        PipelineStage::Styles,
                        "@font-face",
                        msg,
                    )
                    .with_location(Some(loc))
                    .with_affects_layout(true),
                );
                return Err(RenderError::new(
                    ErrorCode::ResourceDenied,
                    PipelineStage::Styles,
                    format!("@font-face src denied: {url}"),
                    diagnostics.clone(),
                ));
            }
            Err(ResourceError::LimitExceeded(msg)) => {
                return Err(RenderError::new(
                    ErrorCode::LimitExceeded,
                    PipelineStage::Styles,
                    msg,
                    diagnostics.clone(),
                ));
            }
            Err(err) => {
                last_error = Some(err.to_string());
            }
        }
    }

    if !loaded {
        let detail = last_error.unwrap_or_else(|| "no usable TrueType/OpenType source".to_string());
        diagnostics.push(
            Diagnostic::new(
                DiagnosticKind::Unsupported,
                "font-face-load-failed",
                PipelineStage::Styles,
                "@font-face",
                format!("failed to load @font-face '{family_name}': {detail}"),
            )
            .with_location(Some(loc))
            .with_affects_layout(true),
        );
    }

    Ok(())
}

fn split_declarations_respecting_parens(body: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut depth = 0usize;
    let mut quote: Option<u8> = None;
    let mut start = 0usize;
    let bytes = body.as_bytes();
    for (i, &b) in bytes.iter().enumerate() {
        if let Some(q) = quote {
            if b == q {
                quote = None;
            }
            continue;
        }
        match b {
            b'"' | b'\'' => quote = Some(b),
            b'(' => depth += 1,
            b')' => depth = depth.saturating_sub(1),
            b';' if depth == 0 => {
                parts.push(&body[start..i]);
                start = i + 1;
            }
            _ => {}
        }
    }
    if start < body.len() {
        parts.push(&body[start..]);
    }
    parts
}

fn parse_font_face_src(val: &str) -> Vec<(String, Option<String>)> {
    let mut out = Vec::new();
    // Split on top-level commas (outside quotes and parens, important for data: URIs).
    let mut items = Vec::new();
    let mut depth = 0usize;
    let mut quote: Option<u8> = None;
    let mut start = 0usize;
    for (i, &b) in val.as_bytes().iter().enumerate() {
        if let Some(q) = quote {
            if b == q {
                quote = None;
            }
            continue;
        }
        match b {
            b'"' | b'\'' => quote = Some(b),
            b'(' => depth += 1,
            b')' => depth = depth.saturating_sub(1),
            b',' if depth == 0 => {
                items.push(&val[start..i]);
                start = i + 1;
            }
            _ => {}
        }
    }
    if start < val.len() {
        items.push(&val[start..]);
    }

    for item in items {
        let lower = item.to_ascii_lowercase();
        let Some(url_pos) = lower.find("url(") else {
            continue;
        };
        let rest = &item[url_pos + 4..];
        let Some(end_paren) = rest.find(')') else {
            continue;
        };
        let url = rest[..end_paren]
            .trim()
            .trim_matches(['\'', '"'])
            .to_string();
        if url.is_empty() {
            continue;
        }
        let after = &rest[end_paren + 1..];
        let after_lower = after.to_ascii_lowercase();
        let format_hint = if let Some(fmt_pos) = after_lower.find("format(") {
            let fmt_rest = &after[fmt_pos + 7..];
            fmt_rest
                .find(')')
                .map(|end| fmt_rest[..end].trim().trim_matches(['\'', '"']).to_string())
        } else {
            None
        };
        out.push((url, format_hint));
    }
    out
}

fn parse_page_size(val: &str) -> Option<PageSize> {
    let tokens: Vec<String> = val
        .split_whitespace()
        .map(|s| s.to_ascii_lowercase())
        .collect();
    match tokens.as_slice() {
        [name] => named_page_size(name),
        [name, orient] if orient == "portrait" => named_page_size(name),
        [name, orient] if orient == "landscape" => {
            named_page_size(name).map(|s| PageSize::custom(s.height_pt, s.width_pt))
        }
        [w, h] => {
            let w_pt = parse_positive_length_pt(w)?;
            let h_pt = parse_positive_length_pt(h)?;
            Some(PageSize::custom(w_pt, h_pt))
        }
        _ => None,
    }
}

fn named_page_size(name: &str) -> Option<PageSize> {
    match name {
        // Exact ISO 216 A4 in points (210mm x 297mm * 72 / 25.4) matching WeasyPrint.
        "a4" => Some(PageSize::custom(210.0 * 72.0 / 25.4, 297.0 * 72.0 / 25.4)),
        "letter" => Some(PageSize::LETTER),
        _ => None,
    }
}

fn parse_margin_box_content(val: &str) -> Result<Vec<PageMarginContentPart>, String> {
    let trimmed = val.trim();
    if trimmed == "none" || trimmed == "normal" {
        return Ok(Vec::new());
    }
    let mut parts = Vec::new();
    let bytes = trimmed.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() {
            break;
        }
        if bytes[i] == b'"' || bytes[i] == b'\'' {
            let quote = bytes[i];
            i += 1;
            let start = i;
            while i < bytes.len() && bytes[i] != quote {
                if bytes[i] == b'\\' && i + 1 < bytes.len() {
                    i += 2;
                } else {
                    i += 1;
                }
            }
            if i >= bytes.len() {
                return Err(format!("unterminated string in content: {val}"));
            }
            let text = trimmed[start..i].to_string();
            i += 1;
            parts.push(PageMarginContentPart::Text(text));
        } else {
            let start = i;
            while i < bytes.len() && !bytes[i].is_ascii_whitespace() {
                if bytes[i] == b'(' {
                    while i < bytes.len() && bytes[i] != b')' {
                        i += 1;
                    }
                    if i < bytes.len() {
                        i += 1;
                    }
                    break;
                }
                i += 1;
            }
            let tok = trimmed[start..i].trim().to_ascii_lowercase();
            if tok == "counter(page)" {
                parts.push(PageMarginContentPart::CounterPage);
            } else if tok == "counter(pages)" {
                parts.push(PageMarginContentPart::CounterPages);
            } else {
                return Err(format!("unsupported CSS content token '{tok}'"));
            }
        }
    }
    Ok(parts)
}

fn parse_selector_list(
    text: &str,
    loc: SourceLocation,
    diagnostics: &mut Vec<Diagnostic>,
) -> Vec<Selector> {
    let mut result = Vec::new();
    for raw in text.split(',') {
        let part = raw.trim();
        if part.is_empty() {
            continue;
        }
        if let Some(sel) = parse_selector(part) {
            result.push(sel);
        } else {
            diagnostics.push(
                Diagnostic::new(
                    DiagnosticKind::Unsupported,
                    "unsupported-css-selector",
                    PipelineStage::Styles,
                    part,
                    format!("CSS selector '{part}' is not supported"),
                )
                .with_location(Some(loc.clone()))
                .with_affects_layout(true),
            );
        }
    }
    result
}

fn parse_selector(part: &str) -> Option<Selector> {
    if let Some((left, right)) = part.split_once('+') {
        Some(Selector {
            adjacent: Some(parse_simple_selector(left.trim())?),
            current: parse_simple_selector(right.trim())?,
        })
    } else {
        Some(Selector {
            current: parse_simple_selector(part)?,
            adjacent: None,
        })
    }
}

fn parse_simple_selector(part: &str) -> Option<SimpleSelector> {
    if part.is_empty() {
        return None;
    }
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
                            format!("CSS property '{prop}' is valid but not yet implemented in M2"),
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
        "font-family" => parse_font_family(val)
            .map(|f| PropertyParse::Supported(CssPropertyValue::FontFamily(f)))
            .unwrap_or(PropertyParse::InvalidValue),
        "font-size" => parse_font_size(val)
            .map(|s| PropertyParse::Supported(CssPropertyValue::FontSize(s)))
            .unwrap_or(PropertyParse::InvalidValue),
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
        "line-height" => parse_line_height(val)
            .map(|lh| PropertyParse::Supported(CssPropertyValue::LineHeight(lh)))
            .unwrap_or(PropertyParse::InvalidValue),
        "font" => parse_font_shorthand(val),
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
                "text-align: justify is not supported in M2".to_string(),
            ),
            _ => PropertyParse::InvalidValue,
        },
        "color" => match parse_color(val) {
            Some(c) => PropertyParse::Supported(CssPropertyValue::Color(c)),
            None => PropertyParse::InvalidValue,
        },
        "display" => match val.to_ascii_lowercase().as_str() {
            "block" => PropertyParse::Supported(CssPropertyValue::Display(Display::Block)),
            "inline" => PropertyParse::Supported(CssPropertyValue::Display(Display::Inline)),
            "none" => PropertyParse::Supported(CssPropertyValue::Display(Display::None)),
            "table" => PropertyParse::Supported(CssPropertyValue::Display(Display::Table)),
            "table-header-group" => {
                PropertyParse::Supported(CssPropertyValue::Display(Display::TableHeaderGroup))
            }
            "table-row-group" => {
                PropertyParse::Supported(CssPropertyValue::Display(Display::TableRowGroup))
            }
            "table-footer-group" => {
                PropertyParse::Supported(CssPropertyValue::Display(Display::TableFooterGroup))
            }
            "table-row" => PropertyParse::Supported(CssPropertyValue::Display(Display::TableRow)),
            "table-cell" => PropertyParse::Supported(CssPropertyValue::Display(Display::TableCell)),
            "table-column" => {
                PropertyParse::Supported(CssPropertyValue::Display(Display::TableColumn))
            }
            "table-column-group" => {
                PropertyParse::Supported(CssPropertyValue::Display(Display::TableColumnGroup))
            }
            "flex" | "inline-flex" | "grid" | "inline-grid" | "inline-block" | "list-item"
            | "contents" => PropertyParse::UnsupportedFeature(format!(
                "display: {} is outside M2 scope",
                val.to_ascii_lowercase()
            )),
            _ => PropertyParse::InvalidValue,
        },
        "box-sizing" => match val.to_ascii_lowercase().as_str() {
            "content-box" => {
                PropertyParse::Supported(CssPropertyValue::BoxSizing(BoxSizing::ContentBox))
            }
            "border-box" => {
                PropertyParse::Supported(CssPropertyValue::BoxSizing(BoxSizing::BorderBox))
            }
            _ => PropertyParse::InvalidValue,
        },
        "width" => parse_dimension_spec(val)
            .map(|d| PropertyParse::Supported(CssPropertyValue::Width(d)))
            .unwrap_or(PropertyParse::InvalidValue),
        "height" => parse_dimension_spec(val)
            .map(|d| PropertyParse::Supported(CssPropertyValue::Height(d)))
            .unwrap_or(PropertyParse::InvalidValue),
        "min-width" => parse_dimension_spec(val)
            .map(|d| PropertyParse::Supported(CssPropertyValue::MinWidth(d)))
            .unwrap_or(PropertyParse::InvalidValue),
        "max-width" => parse_max_dimension_spec(val)
            .map(|d| PropertyParse::Supported(CssPropertyValue::MaxWidth(d)))
            .unwrap_or(PropertyParse::InvalidValue),
        "min-height" => parse_dimension_spec(val)
            .map(|d| PropertyParse::Supported(CssPropertyValue::MinHeight(d)))
            .unwrap_or(PropertyParse::InvalidValue),
        "max-height" => parse_max_dimension_spec(val)
            .map(|d| PropertyParse::Supported(CssPropertyValue::MaxHeight(d)))
            .unwrap_or(PropertyParse::InvalidValue),
        "margin-top" => parse_length_spec(val)
            .map(|m| PropertyParse::Supported(CssPropertyValue::MarginTop(m)))
            .unwrap_or(PropertyParse::InvalidValue),
        "margin-right" => parse_length_spec(val)
            .map(|m| PropertyParse::Supported(CssPropertyValue::MarginRight(m)))
            .unwrap_or(PropertyParse::InvalidValue),
        "margin-bottom" => parse_length_spec(val)
            .map(|m| PropertyParse::Supported(CssPropertyValue::MarginBottom(m)))
            .unwrap_or(PropertyParse::InvalidValue),
        "margin-left" => parse_length_spec(val)
            .map(|m| PropertyParse::Supported(CssPropertyValue::MarginLeft(m)))
            .unwrap_or(PropertyParse::InvalidValue),
        "margin" => parse_four_lengths(val)
            .map(|arr| PropertyParse::Supported(CssPropertyValue::MarginAll(arr)))
            .unwrap_or(PropertyParse::InvalidValue),
        "padding-top" => parse_length_spec(val)
            .map(|p| PropertyParse::Supported(CssPropertyValue::PaddingTop(p)))
            .unwrap_or(PropertyParse::InvalidValue),
        "padding-right" => parse_length_spec(val)
            .map(|p| PropertyParse::Supported(CssPropertyValue::PaddingRight(p)))
            .unwrap_or(PropertyParse::InvalidValue),
        "padding-bottom" => parse_length_spec(val)
            .map(|p| PropertyParse::Supported(CssPropertyValue::PaddingBottom(p)))
            .unwrap_or(PropertyParse::InvalidValue),
        "padding-left" => parse_length_spec(val)
            .map(|p| PropertyParse::Supported(CssPropertyValue::PaddingLeft(p)))
            .unwrap_or(PropertyParse::InvalidValue),
        "padding" => parse_four_lengths(val)
            .map(|arr| PropertyParse::Supported(CssPropertyValue::PaddingAll(arr)))
            .unwrap_or(PropertyParse::InvalidValue),
        "background-color" => parse_bg_color(val)
            .map(|c| PropertyParse::Supported(CssPropertyValue::BackgroundColor(c)))
            .unwrap_or(PropertyParse::InvalidValue),
        "background" => parse_background_shorthand(val),
        "border" => parse_border_shorthand(val, CssPropertyValue::BorderAll),
        "border-top" => parse_border_shorthand(val, CssPropertyValue::BorderTop),
        "border-right" => parse_border_shorthand(val, CssPropertyValue::BorderRight),
        "border-bottom" => parse_border_shorthand(val, CssPropertyValue::BorderBottom),
        "border-left" => parse_border_shorthand(val, CssPropertyValue::BorderLeft),
        "border-width" => parse_four_border_widths(val)
            .map(|arr| PropertyParse::Supported(CssPropertyValue::BorderWidth(arr)))
            .unwrap_or(PropertyParse::InvalidValue),
        "border-style" => parse_four_border_styles(val),
        "border-color" => parse_four_border_colors(val)
            .map(|arr| PropertyParse::Supported(CssPropertyValue::BorderColorAll(arr)))
            .unwrap_or(PropertyParse::InvalidValue),
        "border-top-width" => parse_border_width_token(val)
            .map(|w| PropertyParse::Supported(CssPropertyValue::BorderTopWidth(w)))
            .unwrap_or(PropertyParse::InvalidValue),
        "border-right-width" => parse_border_width_token(val)
            .map(|w| PropertyParse::Supported(CssPropertyValue::BorderRightWidth(w)))
            .unwrap_or(PropertyParse::InvalidValue),
        "border-bottom-width" => parse_border_width_token(val)
            .map(|w| PropertyParse::Supported(CssPropertyValue::BorderBottomWidth(w)))
            .unwrap_or(PropertyParse::InvalidValue),
        "border-left-width" => parse_border_width_token(val)
            .map(|w| PropertyParse::Supported(CssPropertyValue::BorderLeftWidth(w)))
            .unwrap_or(PropertyParse::InvalidValue),
        "border-top-style" => parse_border_style_prop(val, CssPropertyValue::BorderTopStyle),
        "border-right-style" => parse_border_style_prop(val, CssPropertyValue::BorderRightStyle),
        "border-bottom-style" => parse_border_style_prop(val, CssPropertyValue::BorderBottomStyle),
        "border-left-style" => parse_border_style_prop(val, CssPropertyValue::BorderLeftStyle),
        "border-top-color" => parse_border_color_token(val)
            .map(|c| PropertyParse::Supported(CssPropertyValue::BorderTopColor(c)))
            .unwrap_or(PropertyParse::InvalidValue),
        "border-right-color" => parse_border_color_token(val)
            .map(|c| PropertyParse::Supported(CssPropertyValue::BorderRightColor(c)))
            .unwrap_or(PropertyParse::InvalidValue),
        "border-bottom-color" => parse_border_color_token(val)
            .map(|c| PropertyParse::Supported(CssPropertyValue::BorderBottomColor(c)))
            .unwrap_or(PropertyParse::InvalidValue),
        "border-left-color" => parse_border_color_token(val)
            .map(|c| PropertyParse::Supported(CssPropertyValue::BorderLeftColor(c)))
            .unwrap_or(PropertyParse::InvalidValue),
        "border-collapse" => match val.to_ascii_lowercase().as_str() {
            "collapse" => {
                PropertyParse::Supported(CssPropertyValue::BorderCollapse(BorderCollapse::Collapse))
            }
            "separate" => {
                PropertyParse::Supported(CssPropertyValue::BorderCollapse(BorderCollapse::Separate))
            }
            _ => PropertyParse::InvalidValue,
        },
        "table-layout" => match val.to_ascii_lowercase().as_str() {
            "fixed" => PropertyParse::Supported(CssPropertyValue::TableLayout(TableLayout::Fixed)),
            "auto" => PropertyParse::Supported(CssPropertyValue::TableLayout(TableLayout::Auto)),
            _ => PropertyParse::InvalidValue,
        },
        "vertical-align" => match val.to_ascii_lowercase().as_str() {
            "baseline" => {
                PropertyParse::Supported(CssPropertyValue::VerticalAlign(VerticalAlign::Baseline))
            }
            "top" => PropertyParse::Supported(CssPropertyValue::VerticalAlign(VerticalAlign::Top)),
            "middle" => {
                PropertyParse::Supported(CssPropertyValue::VerticalAlign(VerticalAlign::Middle))
            }
            "bottom" => {
                PropertyParse::Supported(CssPropertyValue::VerticalAlign(VerticalAlign::Bottom))
            }
            _ => PropertyParse::InvalidValue,
        },
        "break-before" | "break-after" | "break-inside" | "page-break-before"
        | "page-break-after" | "page-break-inside" => {
            let inside = prop.ends_with("-inside");
            let legacy = prop.starts_with("page-");
            let value = val.to_ascii_lowercase();
            let value = match value.as_str() {
                "auto" => BreakValue::Auto,
                "avoid" => BreakValue::Avoid,
                "avoid-page" if !legacy => BreakValue::Avoid,
                "page" if !inside && !legacy => BreakValue::Page,
                "always" if !inside && legacy => BreakValue::Page,
                "left" | "right" | "recto" | "verso" | "column" | "region" | "always" | "all"
                    if !inside =>
                {
                    return PropertyParse::UnsupportedFeature(format!(
                        "unsupported pagination value: {prop}: {value}"
                    ));
                }
                "avoid-column" | "avoid-region" if !legacy => {
                    return PropertyParse::UnsupportedFeature(format!(
                        "unsupported pagination value: {prop}: {value}"
                    ));
                }
                _ => return PropertyParse::InvalidValue,
            };
            PropertyParse::Supported(if inside {
                CssPropertyValue::BreakInside(value)
            } else if prop.ends_with("-before") {
                CssPropertyValue::BreakBefore(value)
            } else {
                CssPropertyValue::BreakAfter(value)
            })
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

fn parse_font_family(val: &str) -> Option<Vec<String>> {
    let fams: Vec<String> = val
        .split(',')
        .map(|s| s.trim().trim_matches(|c| c == '\'' || c == '"').to_string())
        .filter(|s| !s.is_empty())
        .collect();
    if fams.is_empty() { None } else { Some(fams) }
}

fn parse_font_size(val: &str) -> Option<FontSizeValue> {
    let lower = val.trim().to_ascii_lowercase();
    if let Some(pct) = lower
        .strip_suffix('%')
        .and_then(|n| n.trim().parse::<f32>().ok())
        && pct > 0.0
    {
        return Some(FontSizeValue::Percent(pct));
    }
    if let Some(em) = lower
        .strip_suffix("em")
        .and_then(|n| n.trim().parse::<f32>().ok())
        && em > 0.0
    {
        return Some(FontSizeValue::Em(em));
    }
    parse_positive_length_pt(&lower).map(FontSizeValue::Pt)
}

fn parse_line_height(val: &str) -> Option<LineHeight> {
    let lower = val.trim().to_ascii_lowercase();
    if lower == "normal" {
        return Some(LineHeight::Normal);
    }
    if let Ok(num) = lower.parse::<f32>()
        && num > 0.0
        && num.is_finite()
    {
        return Some(LineHeight::Multiplier(num));
    }
    parse_positive_length_pt(&lower).map(LineHeight::LengthPt)
}

fn parse_font_shorthand(val: &str) -> PropertyParse {
    // Format: [font-style] [font-weight] <font-size>[/<line-height>] <font-family>
    let tokens = split_css_tokens_preserving_quotes(val);
    if tokens.len() < 2 {
        return PropertyParse::InvalidValue;
    }

    let mut style = FontStyle::Normal;
    let mut weight = FontWeight::NORMAL;
    let mut idx = 0usize;

    while idx < tokens.len() {
        let low = tokens[idx].to_ascii_lowercase();
        if matches!(low.as_str(), "normal") {
            idx += 1;
            continue;
        }
        if matches!(low.as_str(), "italic" | "oblique") {
            style = if low == "italic" {
                FontStyle::Italic
            } else {
                FontStyle::Oblique
            };
            idx += 1;
            continue;
        }
        if low == "bold" {
            weight = FontWeight::BOLD;
            idx += 1;
            continue;
        }
        if let Ok(n) = low.parse::<u16>()
            && (1..=1000).contains(&n)
        {
            weight = FontWeight(n);
            idx += 1;
            continue;
        }
        break;
    }

    if idx >= tokens.len() {
        return PropertyParse::InvalidValue;
    }

    // Parse <font-size> or <font-size>/<line-height>, accounting for spaces around `/`
    let mut size_tok = tokens[idx].as_str();
    let mut line_height = LineHeight::Normal;
    idx += 1;

    if let Some((sz_part, lh_part)) = size_tok.split_once('/') {
        let Some(sz) = parse_font_size(sz_part) else {
            return PropertyParse::InvalidValue;
        };
        let Some(lh) = parse_line_height(lh_part) else {
            return PropertyParse::InvalidValue;
        };
        let family_str = tokens[idx..].join(" ");
        let Some(family) = parse_font_family(&family_str) else {
            return PropertyParse::InvalidValue;
        };
        return PropertyParse::Supported(CssPropertyValue::FontShorthand {
            style,
            weight,
            size: sz,
            line_height: lh,
            family,
        });
    }

    if idx < tokens.len() && tokens[idx] == "/" {
        idx += 1;
        if idx >= tokens.len() {
            return PropertyParse::InvalidValue;
        }
        let Some(lh) = parse_line_height(&tokens[idx]) else {
            return PropertyParse::InvalidValue;
        };
        line_height = lh;
        idx += 1;
    } else if idx < tokens.len() && tokens[idx].starts_with('/') {
        let Some(lh) = parse_line_height(&tokens[idx][1..]) else {
            return PropertyParse::InvalidValue;
        };
        line_height = lh;
        idx += 1;
    } else if size_tok.ends_with('/') {
        size_tok = &size_tok[..size_tok.len() - 1];
        if idx >= tokens.len() {
            return PropertyParse::InvalidValue;
        }
        let Some(lh) = parse_line_height(&tokens[idx]) else {
            return PropertyParse::InvalidValue;
        };
        line_height = lh;
        idx += 1;
    }

    let Some(size) = parse_font_size(size_tok) else {
        return PropertyParse::InvalidValue;
    };
    let family_str = tokens[idx..].join(" ");
    let Some(family) = parse_font_family(&family_str) else {
        return PropertyParse::InvalidValue;
    };
    PropertyParse::Supported(CssPropertyValue::FontShorthand {
        style,
        weight,
        size,
        line_height,
        family,
    })
}

fn split_css_tokens_preserving_quotes(val: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut quote: Option<char> = None;
    let mut paren_depth = 0usize;

    for ch in val.chars() {
        if let Some(q) = quote {
            cur.push(ch);
            if ch == q {
                quote = None;
            }
        } else if ch == '"' || ch == '\'' {
            quote = Some(ch);
            cur.push(ch);
        } else if ch == '(' {
            paren_depth += 1;
            cur.push(ch);
        } else if ch == ')' {
            paren_depth = paren_depth.saturating_sub(1);
            cur.push(ch);
        } else if ch.is_ascii_whitespace() && paren_depth == 0 {
            if !cur.is_empty() {
                out.push(std::mem::take(&mut cur));
            }
        } else {
            cur.push(ch);
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

fn parse_dimension_spec(val: &str) -> Option<DimensionSpec> {
    if val.trim().eq_ignore_ascii_case("auto") {
        Some(DimensionSpec::Auto)
    } else {
        parse_length_spec(val).map(DimensionSpec::Length)
    }
}

fn parse_max_dimension_spec(val: &str) -> Option<DimensionSpec> {
    if val.trim().eq_ignore_ascii_case("none") {
        Some(DimensionSpec::Auto)
    } else {
        parse_dimension_spec(val)
    }
}

fn parse_length_spec(val: &str) -> Option<LengthSpec> {
    let lower = val.trim().to_ascii_lowercase();
    if let Some(pct) = lower
        .strip_suffix('%')
        .and_then(|n| n.trim().parse::<f32>().ok())
        && pct.is_finite()
        && pct >= 0.0
    {
        return Some(LengthSpec::Percent(pct));
    }
    if let Some(em) = lower
        .strip_suffix("em")
        .and_then(|n| n.trim().parse::<f32>().ok())
        && em.is_finite()
        && em >= 0.0
    {
        return Some(LengthSpec::Em(em));
    }
    parse_nonneg_length_pt(&lower).map(LengthSpec::Pt)
}

fn parse_four_lengths(val: &str) -> Option<[LengthSpec; 4]> {
    let parts: Option<Vec<LengthSpec>> = val.split_whitespace().map(parse_length_spec).collect();
    match parts.as_deref() {
        Some([a]) => Some([*a, *a, *a, *a]),
        Some([v, h]) => Some([*v, *h, *v, *h]),
        Some([t, h, b]) => Some([*t, *h, *b, *h]),
        Some([t, r, b, l]) => Some([*t, *r, *b, *l]),
        _ => None,
    }
}

fn parse_bg_color(val: &str) -> Option<Option<Color>> {
    let lower = val.trim().to_ascii_lowercase();
    if lower == "transparent" || lower == "none" {
        Some(None)
    } else {
        parse_color(val).map(Some)
    }
}

fn parse_background_shorthand(val: &str) -> PropertyParse {
    let lower = val.trim().to_ascii_lowercase();
    if lower.contains("linear-gradient")
        || lower.contains("radial-gradient")
        || lower.contains("url(")
    {
        return PropertyParse::UnsupportedFeature(
            "background images/gradients are outside M2 scope".to_string(),
        );
    }
    match parse_bg_color(val) {
        Some(bg) => PropertyParse::Supported(CssPropertyValue::BackgroundColor(bg)),
        None => PropertyParse::InvalidValue,
    }
}

fn parse_border_shorthand<F>(val: &str, wrap: F) -> PropertyParse
where
    F: FnOnce(BorderSpec) -> CssPropertyValue,
{
    let lower = val.trim().to_ascii_lowercase();
    if lower == "none" || lower == "0" {
        return PropertyParse::Supported(wrap(BorderSpec {
            width_pt: Some(0.0),
            style: Some(BorderStyle::None),
            color: Some(None),
        }));
    }

    let tokens = split_css_tokens_preserving_quotes(val);
    if tokens.is_empty() || tokens.len() > 3 {
        return PropertyParse::InvalidValue;
    }

    let mut width_pt: Option<f32> = None;
    let mut style: Option<BorderStyle> = None;
    let mut color: Option<Option<Color>> = None;

    for tok in &tokens {
        let low = tok.to_ascii_lowercase();
        if width_pt.is_none()
            && let Some(w) = parse_border_width_token(&low)
        {
            width_pt = Some(w);
            continue;
        }
        if style.is_none() {
            match low.as_str() {
                "none" => {
                    style = Some(BorderStyle::None);
                    continue;
                }
                "hidden" => {
                    style = Some(BorderStyle::Hidden);
                    continue;
                }
                "solid" => {
                    style = Some(BorderStyle::Solid);
                    continue;
                }
                "dashed" | "dotted" | "double" | "groove" | "ridge" | "inset" | "outset" => {
                    return PropertyParse::UnsupportedFeature(format!(
                        "border-style: {low} is outside M2 scope"
                    ));
                }
                _ => {}
            }
        }
        if color.is_none()
            && let Some(c) = parse_border_color_token(tok)
        {
            color = Some(c);
            continue;
        }
        return PropertyParse::InvalidValue;
    }

    PropertyParse::Supported(wrap(BorderSpec {
        width_pt,
        style,
        color,
    }))
}

fn parse_border_width_token(val: &str) -> Option<f32> {
    let lower = val.trim().to_ascii_lowercase();
    match lower.as_str() {
        "thin" => Some(0.75),
        "medium" => Some(2.25),
        "thick" => Some(3.75),
        _ => parse_nonneg_length_pt(&lower),
    }
}

fn parse_four_border_widths(val: &str) -> Option<[f32; 4]> {
    let parts: Option<Vec<f32>> = val
        .split_whitespace()
        .map(parse_border_width_token)
        .collect();
    match parts.as_deref() {
        Some([a]) => Some([*a, *a, *a, *a]),
        Some([v, h]) => Some([*v, *h, *v, *h]),
        Some([t, h, b]) => Some([*t, *h, *b, *h]),
        Some([t, r, b, l]) => Some([*t, *r, *b, *l]),
        _ => None,
    }
}

fn parse_border_style_token(val: &str) -> Result<BorderStyle, Result<String, ()>> {
    match val.trim().to_ascii_lowercase().as_str() {
        "none" => Ok(BorderStyle::None),
        "hidden" => Ok(BorderStyle::Hidden),
        "solid" => Ok(BorderStyle::Solid),
        other @ ("dashed" | "dotted" | "double" | "groove" | "ridge" | "inset" | "outset") => {
            Err(Ok(format!("border-style: {other} is outside M2 scope")))
        }
        _ => Err(Err(())),
    }
}

fn parse_border_style_prop<F>(val: &str, wrap: F) -> PropertyParse
where
    F: FnOnce(BorderStyle) -> CssPropertyValue,
{
    match parse_border_style_token(val) {
        Ok(s) => PropertyParse::Supported(wrap(s)),
        Err(Ok(msg)) => PropertyParse::UnsupportedFeature(msg),
        Err(Err(())) => PropertyParse::InvalidValue,
    }
}

fn parse_four_border_styles(val: &str) -> PropertyParse {
    let mut parsed = Vec::new();
    for tok in val.split_whitespace() {
        match parse_border_style_token(tok) {
            Ok(s) => parsed.push(s),
            Err(Ok(msg)) => return PropertyParse::UnsupportedFeature(msg),
            Err(Err(())) => return PropertyParse::InvalidValue,
        }
    }
    let arr = match parsed.as_slice() {
        [a] => [*a, *a, *a, *a],
        [v, h] => [*v, *h, *v, *h],
        [t, h, b] => [*t, *h, *b, *h],
        [t, r, b, l] => [*t, *r, *b, *l],
        _ => return PropertyParse::InvalidValue,
    };
    PropertyParse::Supported(CssPropertyValue::BorderStyleAll(arr))
}

fn parse_border_color_token(val: &str) -> Option<Option<Color>> {
    let lower = val.trim().to_ascii_lowercase();
    if lower == "currentcolor" {
        Some(None)
    } else if lower == "transparent" {
        Some(Some(Color::WHITE))
    } else {
        parse_color(val).map(Some)
    }
}

fn parse_four_border_colors(val: &str) -> Option<[Option<Color>; 4]> {
    let tokens = split_css_tokens_preserving_quotes(val);
    let parts: Option<Vec<Option<Color>>> =
        tokens.iter().map(|t| parse_border_color_token(t)).collect();
    match parts.as_deref() {
        Some([a]) => Some([*a, *a, *a, *a]),
        Some([v, h]) => Some([*v, *h, *v, *h]),
        Some([t, h, b]) => Some([*t, *h, *b, *h]),
        Some([t, r, b, l]) => Some([*t, *r, *b, *l]),
        _ => None,
    }
}

fn parse_positive_length_pt(s: &str) -> Option<f32> {
    parse_nonneg_length_pt(s).filter(|&v| v > 0.0)
}

fn parse_nonneg_length_pt(s: &str) -> Option<f32> {
    let s = s.trim();
    let val = if s == "0" {
        Some(0.0)
    } else if let Some(num) = s.strip_suffix("pt") {
        num.trim().parse::<f32>().ok()
    } else if let Some(num) = s.strip_suffix("px") {
        num.trim().parse::<f32>().ok().map(|px| px * 0.75)
    } else if let Some(num) = s.strip_suffix("mm") {
        num.trim().parse::<f32>().ok().map(|mm| mm * 72.0 / 25.4)
    } else if let Some(num) = s.strip_suffix("cm") {
        num.trim().parse::<f32>().ok().map(|cm| cm * 72.0 / 2.54)
    } else if let Some(num) = s.strip_suffix("in") {
        num.trim().parse::<f32>().ok().map(|inch| inch * 72.0)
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
    if let Some(inner) = lower.strip_prefix("rgb(").and_then(|s| s.strip_suffix(')')) {
        let parts: Vec<&str> = inner.split(',').collect();
        if parts.len() == 3 {
            let r = parts[0].trim().parse::<u8>().ok()?;
            let g = parts[1].trim().parse::<u8>().ok()?;
            let b = parts[2].trim().parse::<u8>().ok()?;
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
        "white" => Some(Color::WHITE),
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
