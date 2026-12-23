//! Stage 3: Safe CSS parsing, standard-ignored vs. unimplemented diagnostics,
//! cascade specificity, inheritance, box model, tables, `@page`, and computed styles.

use std::collections::BTreeMap;
use std::sync::Arc;

mod tokens;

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
    Justify,
    /// Logical inline-start, resolved against the paragraph direction.
    Start,
    /// Logical inline-end, resolved against the paragraph direction.
    End,
}

/// Computed CSS `display` value.
#[derive(Debug, Clone, Copy, Default, Eq, PartialEq, Hash)]
pub enum Display {
    Block,
    InlineBlock,
    ListItem,
    #[default]
    Inline,
    None,
    Table,
    TableCaption,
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
                | Self::ListItem
                | Self::Table
                | Self::TableCaption
                | Self::TableHeaderGroup
                | Self::TableRowGroup
                | Self::TableFooterGroup
                | Self::TableRow
                | Self::TableCell
        )
    }
}

/// Computed CSS `list-style-type`.
#[derive(Debug, Clone, Copy, Default, Eq, PartialEq, Hash)]
pub enum ListStyleType {
    #[default]
    Disc,
    Circle,
    Square,
    Decimal,
    LowerAlpha,
    UpperAlpha,
    LowerRoman,
    UpperRoman,
    None,
}

/// Computed CSS `list-style-position`.
#[derive(Debug, Clone, Copy, Default, Eq, PartialEq, Hash)]
pub enum ListStylePosition {
    #[default]
    Outside,
    Inside,
}

/// Computed CSS `text-decoration`.
#[derive(Debug, Clone, Copy, Default, Eq, PartialEq, Hash)]
pub struct TextDecoration {
    pub underline: bool,
    pub line_through: bool,
}

impl TextDecoration {
    pub const NONE: Self = Self {
        underline: false,
        line_through: false,
    };
}

/// Computed CSS `text-transform`.
#[derive(Debug, Clone, Copy, Default, Eq, PartialEq, Hash)]
pub enum TextTransform {
    #[default]
    None,
    Uppercase,
    Lowercase,
    Capitalize,
}

/// Computed vertical shift for `vertical-align: sub | super`.
#[derive(Debug, Clone, Copy, Default, Eq, PartialEq, Hash)]
pub enum VerticalShift {
    #[default]
    Baseline,
    Sub,
    Super,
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
    Dashed,
    Dotted,
    Double,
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
            BorderStyle::Solid
            | BorderStyle::Dashed
            | BorderStyle::Dotted
            | BorderStyle::Double => self.width_pt.max(0.0),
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
    StyledCounter {
        total: bool,
        format: PageNumberFormat,
    },
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub enum PageNumberFormat {
    LeadingZero,
    Roman { upper: bool },
    Alpha { upper: bool },
}

/// Computed style and content for one `@page` margin box.
#[derive(Debug, Clone, PartialEq)]
pub struct PageMarginBoxStyle {
    pub content: Vec<PageMarginContentPart>,
    pub style: ComputedStyle,
}

// Slots follow reading order: top left through bottom right.
type BoxContents = [Option<Vec<PageMarginContentPart>>; 6];

#[derive(Debug, Clone, Default, PartialEq)]
pub struct PageBoxOverrides {
    first: BoxContents,
    first_counter: Option<(u32, bool)>,
    left: BoxContents,
    right: BoxContents,
    important: [bool; 6],
    provisional: [bool; 6],
}

impl PageBoxOverrides {
    pub(crate) fn first_number(&self) -> usize {
        self.first_counter.map_or(1, |(n, _)| n as usize)
    }

    fn reset_first_counter(&mut self, value: &str) -> bool {
        let (args, important) = match value.split_once('!') {
            Some((args, flag)) if flag.trim().eq_ignore_ascii_case("important") => (args, true),
            Some(_) => return false,
            None => (value, false),
        };
        let mut tokens = args.split_ascii_whitespace();
        if tokens.next() != Some("page") {
            return false;
        }
        let Some(n) = tokens.next().unwrap_or("0").parse::<u32>().ok() else {
            return false;
        };
        if n > i32::MAX as u32 || tokens.next().is_some() {
            return false;
        }
        if important || !matches!(self.first_counter, Some((_, true))) {
            self.first_counter = Some((n, important));
        }
        true
    }

    pub(crate) fn content(&self, page: usize, slot: usize) -> Option<&[PageMarginContentPart]> {
        if self.important[slot] {
            return None;
        }
        let side = if page.is_multiple_of(2) {
            &self.left
        } else {
            &self.right
        };
        if page == 1 && self.first[slot].is_some() {
            return self.first[slot].as_deref();
        }
        side[slot].as_deref()
    }
}

/// Resolved `@page` rule properties and margin boxes.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PageStyle {
    pub overrides: PageBoxOverrides,
    /// Horizontal margins (left, right) for even and odd pages in LTR progression.
    pub left_page: Option<(f32, f32)>,
    pub right_page: Option<(f32, f32)>,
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

/// Resolved inline base direction (`direction` CSS property / HTML `dir` attribute).
#[derive(Debug, Clone, Copy, Default, Eq, PartialEq)]
pub enum TextDirection {
    #[default]
    Ltr,
    Rtl,
    Auto,
}

/// Computed styles for a single element.
#[derive(Debug, Clone, PartialEq)]
pub struct ComputedStyle {
    /// Computed custom properties inherited by descendants.
    pub custom_properties: Arc<BTreeMap<String, String>>,
    pub font_family: Vec<String>,
    pub font_size_pt: f32,
    pub font_weight: FontWeight,
    pub font_style: FontStyle,
    pub line_height: LineHeight,
    pub white_space: WhiteSpace,
    pub text_align: TextAlign,
    pub text_align_explicit: bool,
    pub direction: TextDirection,
    pub containing_direction: TextDirection,
    /// HTML dir boundaries, shared by descendants of each inline isolate.
    pub bidi_isolates: Vec<std::sync::Arc<TextDirection>>,
    pub color: Color,
    pub display: Display,
    pub box_sizing: BoxSizing,
    pub width: Dimension,
    pub height: Dimension,
    pub min_width: Dimension,
    pub max_width: Dimension,
    pub min_height: Dimension,
    pub max_height: Dimension,
    pub flex_column: bool,
    pub flex_row: bool,
    pub row_direction: bool,
    pub flex_wrap: bool,
    pub grid: bool,
    pub grid_tracks: usize,
    pub row_gap_pt: f32,
    pub relative: bool,
    pub fixed: bool,
    /// Physical offsets in top, right, bottom, left order. None means auto.
    pub insets_pt: [Option<f32>; 4],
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
    pub orphans: usize,
    pub widows: usize,
    pub column_count: Option<usize>,
    pub column_width_pt: Option<f32>,
    pub column_gap_pt: Option<f32>,
    pub column_rule: BorderSide,
    pub list_style_type: ListStyleType,
    pub list_style_position: ListStylePosition,
    pub text_decoration: TextDecoration,
    pub text_transform: TextTransform,
    pub letter_spacing_pt: f32,
    pub text_indent: LengthOrPercent,
    pub border_radius_pt: f32,
    pub opacity: f32,
    pub border_spacing_pt: f32,
    pub vertical_shift: VerticalShift,
    pub is_block: bool,
}

impl ComputedStyle {
    pub fn root_default(page: &PageOptions) -> Self {
        Self {
            custom_properties: Arc::new(BTreeMap::new()),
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
            text_align_explicit: false,
            direction: TextDirection::Ltr,
            containing_direction: TextDirection::Ltr,
            bidi_isolates: Vec::new(),
            color: Color::BLACK,
            display: Display::Block,
            box_sizing: BoxSizing::ContentBox,
            width: Dimension::Auto,
            height: Dimension::Auto,
            min_width: Dimension::Auto,
            max_width: Dimension::Auto,
            min_height: Dimension::Auto,
            max_height: Dimension::Auto,
            flex_column: false,
            flex_row: false,
            row_direction: false,
            flex_wrap: false,
            grid: false,
            grid_tracks: 0,
            row_gap_pt: 0.,
            relative: false,
            fixed: false,
            insets_pt: [None; 4],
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
            orphans: 2,
            widows: 2,
            column_count: None,
            column_width_pt: None,
            column_gap_pt: None,
            column_rule: BorderSide::NONE,
            list_style_type: ListStyleType::Disc,
            list_style_position: ListStylePosition::Outside,
            text_decoration: TextDecoration::NONE,
            text_transform: TextTransform::None,
            letter_spacing_pt: 0.0,
            text_indent: LengthOrPercent::Pt(0.0),
            border_radius_pt: 0.0,
            opacity: 1.0,
            border_spacing_pt: 0.0,
            vertical_shift: VerticalShift::Baseline,
            is_block: true,
        }
    }

    fn inherit_from(parent: &Self, display: Display) -> Self {
        Self {
            custom_properties: parent.custom_properties.clone(),
            font_family: parent.font_family.clone(),
            font_size_pt: parent.font_size_pt,
            font_weight: parent.font_weight,
            font_style: parent.font_style,
            line_height: parent.line_height,
            white_space: parent.white_space,
            text_align: parent.text_align,
            text_align_explicit: parent.text_align_explicit,
            direction: parent.direction,
            containing_direction: parent.direction,
            bidi_isolates: parent.bidi_isolates.clone(),
            color: parent.color,
            display,
            box_sizing: BoxSizing::ContentBox,
            width: Dimension::Auto,
            height: Dimension::Auto,
            min_width: Dimension::Auto,
            max_width: Dimension::Auto,
            min_height: Dimension::Auto,
            max_height: Dimension::Auto,
            flex_column: false,
            flex_row: false,
            row_direction: false,
            flex_wrap: false,
            grid: false,
            grid_tracks: 0,
            row_gap_pt: 0.,
            relative: false,
            fixed: false,
            insets_pt: [None; 4],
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
            orphans: parent.orphans,
            widows: parent.widows,
            column_count: None,
            column_width_pt: None,
            column_gap_pt: None,
            column_rule: BorderSide::NONE,
            list_style_type: parent.list_style_type,
            list_style_position: parent.list_style_position,
            text_decoration: parent.text_decoration,
            text_transform: parent.text_transform,
            letter_spacing_pt: parent.letter_spacing_pt,
            text_indent: parent.text_indent,
            border_radius_pt: 0.0,
            opacity: 1.0,
            border_spacing_pt: parent.border_spacing_pt,
            vertical_shift: VerticalShift::Baseline,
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
        id: Option<String>,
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
    pub author: Option<String>,
    pub subject: Option<String>,
    pub keywords: Vec<String>,
    pub lang: Option<String>,
    pub page_style: PageStyle,
    pub custom_fonts: Vec<FontFaceData>,
    pub nodes: Vec<StyledNode>,
}

/// Known standard CSS properties not yet implemented.
/// Any declaration using one of these (even on a non-matching selector) emits
/// `DiagnosticKind::Unsupported` instead of `IgnoredByStandard`.
const KNOWN_UNIMPLEMENTED_CSS_PROPERTIES: &[&str] = &[
    "inset",
    "inset-block",
    "inset-inline",
    "inset-block-start",
    "inset-block-end",
    "inset-inline-start",
    "inset-inline-end",
    "float",
    "clear",
    "background-image",
    "background-position",
    "background-repeat",
    "background-size",
    "box-shadow",
    "flex",
    "flex-direction",
    "flex-wrap",
    "flex-flow",
    "flex-grow",
    "flex-shrink",
    "flex-basis",
    "order",
    "align-self",
    "align-content",
    "row-gap",
    "column-gap", // handled by the supported multi-column parser
    "justify-content",
    "align-items",
    "gap",
    "grid",
    "grid-template-columns",
    "grid-template-rows",
    "grid-template-areas",
    "grid-auto-columns",
    "grid-auto-rows",
    "grid-auto-flow",
    "grid-column",
    "grid-row",
    "grid-area",
    "grid-template",
    "grid-column-start",
    "grid-column-end",
    "grid-row-start",
    "grid-row-end",
    "grid-gap",
    "grid-row-gap",
    "grid-column-gap",
    "justify-items",
    "justify-self",
    "place-items",
    "place-content",
    "place-self",
    "unicode-bidi",
    "margin-inline",
    "margin-inline-start",
    "margin-inline-end",
    "padding-inline",
    "padding-inline-start",
    "padding-inline-end",
    "border-inline",
    "border-inline-start",
    "border-inline-end",
    "overflow",
    "overflow-x",
    "overflow-y",
    "z-index",
    "transform",
    "visibility",
    "word-spacing",
    "word-break",
    "overflow-wrap",
    "hyphens",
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

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
enum Combinator {
    Descendant,
    Child,
    AdjacentSibling,
    GeneralSibling,
}

#[derive(Debug, Clone, Eq, PartialEq)]
enum AttrOp {
    Present,
    Exact(String),
    Prefix(String),
    Suffix(String),
    Substring(String),
    DashMatch(String),
    Includes(String),
}

#[derive(Debug, Clone, Eq, PartialEq)]
struct AttrSelector {
    name: String,
    op: AttrOp,
}

impl AttrSelector {
    fn matches(&self, elem: &NormalizedElement) -> bool {
        let Some(val) = elem.attrs.get(&self.name) else {
            return false;
        };
        match &self.op {
            AttrOp::Present => true,
            AttrOp::Exact(expected) => val == expected,
            AttrOp::Prefix(prefix) => !prefix.is_empty() && val.starts_with(prefix),
            AttrOp::Suffix(suffix) => !suffix.is_empty() && val.ends_with(suffix),
            AttrOp::Substring(sub) => !sub.is_empty() && val.contains(sub),
            AttrOp::DashMatch(prefix) => {
                val == prefix || (val.starts_with(prefix) && val[prefix.len()..].starts_with('-'))
            }
            AttrOp::Includes(word) => {
                !word.is_empty() && val.split_ascii_whitespace().any(|w| w == word)
            }
        }
    }
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
enum PseudoClass {
    Root,
    FirstChild,
    LastChild,
    OnlyChild,
    NthChild { a: i32, b: i32 },
    Empty,
}

impl PseudoClass {
    fn matches(self, elem: &NormalizedElement, elem_index: usize, total_elems: usize) -> bool {
        let one_based = i32::try_from(elem_index + 1).unwrap_or(i32::MAX);
        match self {
            Self::Root => elem.tag == "html",
            Self::FirstChild => elem_index == 0,
            Self::LastChild => elem_index + 1 == total_elems,
            Self::OnlyChild => total_elems == 1,
            Self::NthChild { a, b } => {
                if a == 0 {
                    one_based == b
                } else {
                    let diff = one_based - b;
                    diff % a == 0 && (diff / a) >= 0
                }
            }
            Self::Empty => {
                elem.tag != "html"
                    && elem.children.iter().all(|c| match c {
                        NormalizedNode::Text(t) => t.is_empty(),
                        NormalizedNode::Element(_) | NormalizedNode::LineBreak => false,
                    })
            }
        }
    }
}

#[derive(Debug, Clone)]
struct Selector {
    first: SimpleSelector,
    steps: Vec<(Combinator, SimpleSelector)>,
}

#[derive(Clone, Copy)]
struct ElementContext<'a> {
    element: &'a NormalizedElement,
    siblings: &'a [&'a NormalizedElement],
    elem_index: usize,
}

impl Selector {
    fn specificity(&self) -> (usize, usize, usize) {
        let mut total = self.first.specificity();
        for (_, sel) in &self.steps {
            let (a, b, c) = sel.specificity();
            total.0 += a;
            total.1 += b;
            total.2 += c;
        }
        total
    }

    fn matches(&self, ctx: ElementContext<'_>, ancestors: &[ElementContext<'_>]) -> bool {
        let last_sel = self.steps.last().map_or(&self.first, |(_, sel)| sel);
        if !last_sel.matches(ctx.element, ctx.elem_index, ctx.siblings.len()) {
            return false;
        }
        if self.steps.is_empty() {
            return true;
        }
        self.match_step(self.steps.len() - 1, ctx, ancestors)
    }

    fn match_step(
        &self,
        step_idx: usize,
        ctx: ElementContext<'_>,
        ancestors: &[ElementContext<'_>],
    ) -> bool {
        let (comb, _) = &self.steps[step_idx];
        let prev_sel = if step_idx == 0 {
            &self.first
        } else {
            &self.steps[step_idx - 1].1
        };

        let check_next = |candidate: ElementContext<'_>, cand_ancestors: &[ElementContext<'_>]| {
            if !prev_sel.matches(
                candidate.element,
                candidate.elem_index,
                candidate.siblings.len(),
            ) {
                return false;
            }
            if step_idx == 0 {
                true
            } else {
                self.match_step(step_idx - 1, candidate, cand_ancestors)
            }
        };

        match comb {
            Combinator::Child => {
                if let Some((parent, rest_ancestors)) = ancestors.split_last() {
                    check_next(*parent, rest_ancestors)
                } else {
                    false
                }
            }
            Combinator::Descendant => {
                for i in (0..ancestors.len()).rev() {
                    if check_next(ancestors[i], &ancestors[..i]) {
                        return true;
                    }
                }
                false
            }
            Combinator::AdjacentSibling => {
                if ctx.elem_index == 0 {
                    return false;
                }
                let prev_ctx = ElementContext {
                    element: ctx.siblings[ctx.elem_index - 1],
                    siblings: ctx.siblings,
                    elem_index: ctx.elem_index - 1,
                };
                check_next(prev_ctx, ancestors)
            }
            Combinator::GeneralSibling => {
                for i in (0..ctx.elem_index).rev() {
                    let prev_ctx = ElementContext {
                        element: ctx.siblings[i],
                        siblings: ctx.siblings,
                        elem_index: i,
                    };
                    if check_next(prev_ctx, ancestors) {
                        return true;
                    }
                }
                false
            }
        }
    }
}

#[derive(Debug, Clone, Eq, PartialEq)]
struct SimpleSelector {
    tag: Option<String>,
    id: Option<String>,
    classes: Vec<String>,
    attrs: Vec<AttrSelector>,
    pseudos: Vec<PseudoClass>,
    universal: bool,
}

impl SimpleSelector {
    fn specificity(&self) -> (usize, usize, usize) {
        let a = usize::from(self.id.is_some());
        let b = self.classes.len() + self.attrs.len() + self.pseudos.len();
        let c = usize::from(self.tag.is_some());
        (a, b, c)
    }

    fn matches(&self, elem: &NormalizedElement, elem_index: usize, total_elems: usize) -> bool {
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
        for attr in &self.attrs {
            if !attr.matches(elem) {
                return false;
            }
        }
        for pseudo in &self.pseudos {
            if !pseudo.matches(elem, elem_index, total_elems) {
                return false;
            }
        }
        self.universal
            || self.tag.is_some()
            || self.id.is_some()
            || !self.classes.is_empty()
            || !self.attrs.is_empty()
            || !self.pseudos.is_empty()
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

#[derive(Clone, Copy, Debug, PartialEq)]
enum Position {
    Static,
    Relative,
    Fixed,
}

#[derive(Debug, Clone)]
enum CssPropertyValue {
    CustomProperty(String, String),
    DeferredVariable(String, String),
    InvalidVariable(String),
    UnsupportedRem,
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
    FlexDisplay,
    FlexDirection(bool),
    FlexWrap(bool),
    Grid,
    GridTracks(usize),
    Gap(f32),
    RowGap(f32),
    Position(Position),
    Inset(usize, Option<f32>),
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
    Orphans(usize),
    Widows(usize),
    ColumnCount(Option<usize>),
    ColumnWidth(Option<f32>),
    Columns {
        count: Option<usize>,
        width: Option<f32>,
    },
    ColumnGap(Option<f32>),
    ColumnRule(BorderSpec),
    ColumnRuleWidth(f32),
    ColumnRuleStyle(BorderStyle),
    ColumnRuleColor(Option<Color>),
    ListStyle {
        list_type: Option<ListStyleType>,
        position: Option<ListStylePosition>,
    },
    ListStyleType(ListStyleType),
    ListStylePosition(ListStylePosition),
    TextDecoration(TextDecoration),
    TextTransform(TextTransform),
    LetterSpacing(f32),
    TextIndent(LengthSpec),
    BorderRadius(f32),
    Opacity(f32),
    BorderSpacing(f32),
    VerticalShift(VerticalShift),
    Direction(TextDirection),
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

    // Normalization retains the HTML root separately. Resolve tokens and inherited
    // color and font size once, without introducing a root layout box.
    let facing = page_style.left_page.is_some()
        || page_style.right_page.is_some()
        || page_style
            .overrides
            .left
            .iter()
            .chain(&page_style.overrides.right)
            .any(Option::is_some);
    let mut root_style = ComputedStyle::root_default(page);
    let mut root_direction = TextDirection::Ltr;
    if let Some(root) = &doc.root_element {
        let node = NormalizedNode::Element(root.clone());
        if let StyledNode::Element { style, .. } = style_node(
            &node,
            &[root],
            0,
            &[],
            &root_style,
            &rules,
            doc.source_label.as_deref(),
            limits,
            resolver,
            diagnostics,
        )? {
            root_direction = style.direction;
            root_style.custom_properties = style.custom_properties;
            root_style.color = style.color;
            root_style.font_size_pt = style.font_size_pt;
        }
        // The root is not an ancestor in the normal selector matcher yet.
        if rules.iter().any(|rule| {
            rule.selectors.iter().any(|selector| {
                selector.first.tag.as_deref() == Some("html") && !selector.steps.is_empty()
            }) && rule.declarations.iter().any(|decl| {
                matches!(
                    decl.value,
                    CssPropertyValue::CustomProperty(..) | CssPropertyValue::DeferredVariable(..)
                )
            })
        }) {
            diagnostics.push(
                Diagnostic::new(
                    DiagnosticKind::Unsupported,
                    "unsupported-css-variable",
                    PipelineStage::Styles,
                    "html selector",
                    "Custom properties under selectors with an HTML ancestor are unsupported",
                )
                .with_affects_layout(true),
            );
        }
    }
    if facing {
        // Unsupported selectors or direction values could affect the root cascade.
        // In compatible mode, do not silently assume they are irrelevant.
        let uncertain = diagnostics.iter().any(|d| {
            d.code == "unsupported-css-selector" || d.feature.eq_ignore_ascii_case("direction")
        });
        if root_direction != TextDirection::Ltr || uncertain {
            diagnostics.push(Diagnostic::new(
                DiagnosticKind::Unsupported, "unsupported-rtl-facing-pages",
                PipelineStage::Styles, "@page",
                "Facing pages require a resolved LTR root direction; RTL, auto and uncertain cascades are unsupported",
            ).with_affects_layout(true));
            page_style.left_page = None;
            page_style.right_page = None;
            page_style.overrides.left = Default::default();
            page_style.overrides.right = Default::default();
        }
    }

    // Validate after all stylesheets, including a later unqualified @page.
    let margins = page_style.margins.unwrap_or(page.margins);
    for (selector, pair) in [
        (":left", &mut page_style.left_page),
        (":right", &mut page_style.right_page),
    ] {
        if let Some((left, right)) = *pair
            && (left + right - (margins.left + margins.right)).abs() > 0.0001
        {
            diagnostics.push(
                Diagnostic::new(
                    DiagnosticKind::Unsupported,
                    "unsupported-css-page-margins",
                    PipelineStage::Styles,
                    selector,
                    "Facing pages must preserve the base content width",
                )
                .with_affects_layout(true),
            );
            *pair = None;
        }
    }

    let styled_nodes = style_siblings(
        &doc.body,
        &[],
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
        let code = if first_blocking.code == "resource-denied"
            || first_blocking.code == "disallowed-link-scheme"
        {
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
        author: doc.author.clone(),
        subject: doc.subject.clone(),
        keywords: doc.keywords.clone(),
        lang: doc.lang.clone(),
        page_style,
        custom_fonts,
        nodes: styled_nodes,
    })
}

#[allow(clippy::too_many_arguments)]
fn style_siblings(
    nodes: &[NormalizedNode],
    ancestors: &[ElementContext<'_>],
    parent_style: &ComputedStyle,
    rules: &[CssRule],
    source_label: Option<&str>,
    limits: &RenderLimits,
    resolver: &dyn ResourceResolver,
    diagnostics: &mut Vec<Diagnostic>,
) -> Result<Vec<StyledNode>, RenderError> {
    let elem_siblings: Vec<&NormalizedElement> = nodes
        .iter()
        .filter_map(|n| match n {
            NormalizedNode::Element(e) => Some(e),
            _ => None,
        })
        .collect();
    let mut elem_index = 0usize;
    let mut styled = Vec::with_capacity(nodes.len());
    for node in nodes {
        let cur_idx = elem_index;
        styled.push(style_node(
            node,
            &elem_siblings,
            cur_idx,
            ancestors,
            parent_style,
            rules,
            source_label,
            limits,
            resolver,
            diagnostics,
        )?);
        if matches!(node, NormalizedNode::Element(_)) {
            elem_index += 1;
        }
    }
    Ok(styled)
}

#[allow(clippy::too_many_arguments)]
fn style_node(
    node: &NormalizedNode,
    siblings: &[&NormalizedElement],
    elem_index: usize,
    ancestors: &[ElementContext<'_>],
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
            apply_ua_defaults(&elem.tag, elem, parent_style.font_size_pt, &mut computed);

            let ctx = ElementContext {
                element: elem,
                siblings,
                elem_index,
            };

            type CascadeKey = (bool, u8, (usize, usize, usize), usize);
            let mut cascade: Vec<(CascadeKey, ParsedDeclaration)> = Vec::new();
            for rule in rules {
                let best_spec = rule
                    .selectors
                    .iter()
                    .filter(|s| s.matches(ctx, ancestors))
                    .map(Selector::specificity)
                    .max();
                if let Some(spec) = best_spec {
                    if elem.tag == "html"
                        && rule.selectors.iter().any(|s| {
                            s.first.pseudos.contains(&PseudoClass::Root)
                                && s.matches(ctx, ancestors)
                        })
                        && rule.declarations.iter().any(|d| {
                            !matches!(
                                d.value,
                                CssPropertyValue::CustomProperty(..)
                                    | CssPropertyValue::DeferredVariable(..)
                                    | CssPropertyValue::Color(_)
                                    | CssPropertyValue::FontSize(_)
                                    | CssPropertyValue::UnsupportedRem
                            )
                        })
                    {
                        diagnostics.push(Diagnostic::new(DiagnosticKind::Unsupported,
                            "unsupported-root-property", PipelineStage::Styles, ":root",
                            "Only custom properties, color and font-size are supported on :root")
                            .with_affects_layout(true));
                    }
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

            // Resolve custom properties before consuming declarations. The winning
            // declaration is selected by the same cascade as ordinary properties.
            let mut local = BTreeMap::new();
            for (_, decl) in &cascade {
                if let CssPropertyValue::CustomProperty(name, value) = &decl.value {
                    local.insert(name.clone(), value.clone());
                }
            }
            if !local.is_empty() {
                match tokens::compute(&parent_style.custom_properties, &local) {
                    Ok(env) => computed.custom_properties = Arc::new(env),
                    Err(msg) => {
                        diagnostics.push(
                            Diagnostic::new(
                                DiagnosticKind::Unsupported,
                                "unsupported-css-variable",
                                PipelineStage::Styles,
                                "custom-properties",
                                msg,
                            )
                            .with_affects_layout(true),
                        );
                        computed.custom_properties = Arc::new(BTreeMap::new());
                    }
                }
            }
            for (_, decl) in &mut cascade {
                if let CssPropertyValue::DeferredVariable(prop, raw) = &decl.value {
                    if elem.tag == "html" && !matches!(prop.as_str(), "color" | "font-size") {
                        diagnostics.push(
                            Diagnostic::new(
                                DiagnosticKind::Unsupported,
                                "unsupported-css-variable",
                                PipelineStage::Styles,
                                prop,
                                "The HTML root has no layout box for variable dimensions",
                            )
                            .with_affects_layout(true),
                        );
                        continue;
                    }
                    let replacement = match tokens::resolve(raw, &computed.custom_properties) {
                        Ok(v) => {
                            if matches!(
                                v.trim().to_ascii_lowercase().as_str(),
                                "inherit" | "initial" | "unset" | "revert" | "revert-layer"
                            ) {
                                diagnostics.push(Diagnostic::new(DiagnosticKind::Unsupported, "unsupported-css-variable", PipelineStage::Styles, prop, "CSS-wide keywords after var() substitution are unsupported").with_affects_layout(true));
                                None
                            } else {
                                match parse_supported_property(prop, &v) {
                                    PropertyParse::Supported(value) => Some(value),
                                    PropertyParse::UnsupportedFeature(msg) => {
                                        diagnostics.push(
                                            Diagnostic::new(
                                                DiagnosticKind::Unsupported,
                                                "unsupported-css-variable",
                                                PipelineStage::Styles,
                                                prop,
                                                msg,
                                            )
                                            .with_affects_layout(true),
                                        );
                                        None
                                    }
                                    _ => None,
                                }
                            }
                        }
                        Err(msg) => {
                            if msg != tokens::MISSING {
                                diagnostics.push(
                                    Diagnostic::new(
                                        DiagnosticKind::Unsupported,
                                        "unsupported-css-variable",
                                        PipelineStage::Styles,
                                        prop,
                                        msg,
                                    )
                                    .with_affects_layout(true),
                                );
                            }
                            None
                        }
                    };
                    decl.value = replacement
                        .unwrap_or_else(|| CssPropertyValue::InvalidVariable(prop.clone()));
                }
            }

            let winning_font_size = cascade.iter().rev().find(|(_, decl)| matches!(
                &decl.value,
                CssPropertyValue::FontSize(_) | CssPropertyValue::FontShorthand { .. }
                    | CssPropertyValue::UnsupportedRem
            ) || matches!(&decl.value, CssPropertyValue::InvalidVariable(prop) if prop == "font-size"));
            if winning_font_size
                .is_some_and(|(_, decl)| matches!(decl.value, CssPropertyValue::UnsupportedRem))
            {
                diagnostics.push(
                    Diagnostic::new(
                        DiagnosticKind::Unsupported,
                        "unsupported-css-value",
                        PipelineStage::Styles,
                        "font-size",
                        "rem font-size is not supported",
                    )
                    .with_affects_layout(true),
                );
            }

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
                    CssPropertyValue::UnsupportedRem => {
                        computed.font_size_pt = parent_style.font_size_pt;
                        font_size_override = true;
                    }
                    CssPropertyValue::InvalidVariable(prop) if prop == "font-size" => {
                        computed.font_size_pt = parent_style.font_size_pt;
                        font_size_override = true;
                    }
                    _ => {}
                }
            }

            if font_size_override {
                apply_ua_font_dependent_margins(&elem.tag, &mut computed);
            }

            for (_, decl) in &cascade {
                if matches!(&decl.value, CssPropertyValue::UnsupportedRem) {
                    computed.font_size_pt = parent_style.font_size_pt;
                } else if let CssPropertyValue::InvalidVariable(prop) = &decl.value {
                    match prop.as_str() {
                        "color" => computed.color = parent_style.color,
                        "font-size" => computed.font_size_pt = parent_style.font_size_pt,
                        "width" => computed.width = Dimension::Auto,
                        "margin-left" => {
                            computed.margin_left = LengthOrPercent::Pt(0.0);
                            computed.margin_left_pt = 0.0;
                        }
                        _ => unreachable!(),
                    }
                } else {
                    apply_declaration(&decl.value, parent_style.font_size_pt, &mut computed);
                }
            }
            computed.is_block = computed.display.is_block_like();

            if computed.display != Display::Inline {
                computed.bidi_isolates.clear();
            } else if elem.attrs.contains_key("dir") {
                computed
                    .bidi_isolates
                    .push(std::sync::Arc::new(computed.direction));
            }

            let mut child_ancestors = ancestors.to_vec();
            child_ancestors.push(ctx);
            let mut children = style_siblings(
                &elem.children,
                &child_ancestors,
                &computed,
                rules,
                source_label,
                limits,
                resolver,
                diagnostics,
            )?;

            // An out-of-flow box amid anonymous inline content needs inline
            // reconstruction when it falls back; reject that combination.
            if elem.tag == "body"
                && (!plain_fixed_box(&computed)
                    || children.iter().any(|child| match child {
                        StyledNode::Text(t) => !t.trim().is_empty(),
                        StyledNode::LineBreak => true,
                        StyledNode::Element { style, .. } => {
                            style.display == Display::Inline
                                || style.display == Display::InlineBlock
                        }
                    }))
            {
                for child in &mut children {
                    if let StyledNode::Element { style, .. } = child
                        && style.fixed
                    {
                        diagnostics.push(
                            Diagnostic::new(
                                DiagnosticKind::Unsupported,
                                "unsupported-css-value",
                                PipelineStage::Styles,
                                "position",
                                "fixed text requires a plain body box with block siblings",
                            )
                            .with_affects_layout(true),
                        );
                        style.fixed = false;
                    }
                }
            }

            if computed.flex_column && computed.row_direction {
                computed.flex_row = true;
                computed.flex_column = false;
            }
            if (computed.flex_column || computed.flex_row || computed.grid)
                && ((computed.flex_column && computed.flex_wrap)
                    || (computed.grid && computed.grid_tracks == 0)
                    || ancestors.last().is_none_or(|a| a.element.tag != "body")
                    || parent_style.column_count.is_some()
                    || parent_style.column_width_pt.is_some()
                    || !auto_column_box(&computed)
                    || children.iter().any(|item| match item {
                        StyledNode::Text(t) => !t.trim().is_empty(),
                        StyledNode::LineBreak => true,
                        StyledNode::Element {
                            style, children, ..
                        } => {
                            style.display != Display::None
                                && (style.display != Display::Block
                                    || style.grid
                                    || style.flex_column
                                    || style.flex_row
                                    || if computed.flex_row {
                                        !fixed_row_item(style)
                                    } else {
                                        !auto_column_box(style)
                                    }
                                    || ((computed.grid || computed.flex_row)
                                        && (!has_grid_text(children)
                                            || style.background_color.is_some()
                                            || [
                                                style.border_top,
                                                style.border_bottom,
                                                style.border_left,
                                                style.border_right,
                                            ]
                                            .iter()
                                            .any(|b| b.effective_width_pt() > 0.)))
                                    || children.iter().all(
                                        |n| matches!(n, StyledNode::Text(t) if t.trim().is_empty()),
                                    )
                                    || contains_block(children))
                        }
                    }))
            {
                diagnostics.push(
                    Diagnostic::new(
                        DiagnosticKind::Unsupported,
                        "unsupported-css-value",
                        PipelineStage::Styles,
                        "display",
                        if computed.flex_row {"Flex rows require fixed-width undecorated leaf text blocks in an auto-sized body child"} else if computed.grid {
                            "Grid requires 2–8 equal 1fr tracks on an auto-sized body child with undecorated leaf text blocks"
                        } else {
                            "Flex columns require an auto-sized body child with leaf block items"
                        },
                    )
                    .with_affects_layout(true),
                );
                computed.flex_column = false;
                computed.flex_row = false;
                computed.grid = false;
            }

            // Fixed text is deliberately limited to undecorated, direct body text blocks.
            if computed.fixed
                && (elem.tag != "div"
                    || !plain_fixed_box(&computed)
                    || ancestors.last().is_none_or(|a| a.element.tag != "body")
                    || ancestors.iter().any(|a| a.element.id.is_some())
                    || elem.id.is_some()
                    || elem.image.is_some()
                    || elem.svg.is_some()
                    || children.is_empty()
                    || children.iter().any(|n| !matches!(n, StyledNode::Text(_)))
                    || computed.insets_pt[0].is_none_or(|x| !x.is_finite() || x < 0.)
                    || computed.insets_pt[3].is_none_or(|x| !x.is_finite() || x < 0.)
                    || computed.insets_pt[1].is_some()
                    || computed.insets_pt[2].is_some()
                    || computed.text_align != TextAlign::Left
                    || !matches!(computed.text_indent, LengthOrPercent::Pt(n) if n == 0.))
            {
                diagnostics.push(Diagnostic::new(DiagnosticKind::Unsupported, "unsupported-css-value",
                    PipelineStage::Styles, "position", "fixed positioning requires an undecorated direct body div with plain text and explicit nonnegative left and top").with_affects_layout(true));
                computed.fixed = false;
            }

            // Nested containers, cells and columns have different fragmentation paths.
            if computed.relative
                && (computed.display != Display::Block
                    || ancestors.last().is_none_or(|a| a.element.tag != "body")
                    || parent_style.display != Display::Block
                    || parent_style.column_count.is_some()
                    || parent_style.column_width_pt.is_some()
                    || computed.column_count.is_some()
                    || computed.column_width_pt.is_some()
                    || elem.image.is_some()
                    || elem.svg.is_some()
                    || contains_block(&children))
            {
                diagnostics.push(
                    Diagnostic::new(
                        DiagnosticKind::Unsupported,
                        "unsupported-css-value",
                        PipelineStage::Styles,
                        "position",
                        "relative positioning requires a direct body block with inline content",
                    )
                    .with_affects_layout(true),
                );
                computed.relative = false;
            }
            Ok(StyledNode::Element {
                tag: elem.tag.clone(),
                id: elem.id.clone(),
                style: computed,
                attrs: elem.attrs.clone(),
                image: elem.image.clone(),
                svg: elem.svg.clone(),
                children,
            })
        }
    }
}

// Container margins, IDs and breaks propagate to the first/last flow item.
// A decorated ancestor can also switch to a nested pagination path.
fn plain_fixed_box(style: &ComputedStyle) -> bool {
    !(style.display != Display::Block
        || !auto_column_box(style)
        || style.flex_row
        || style.flex_column
        || style.grid
        || [
            style.margin_top,
            style.margin_right,
            style.margin_bottom,
            style.margin_left,
            style.padding_top,
            style.padding_right,
            style.padding_bottom,
            style.padding_left,
        ]
        .iter()
        .any(|v| !matches!(v, LengthOrPercent::Pt(n) if *n == 0.))
        || style.background_color.is_some()
        || style.opacity != 1.
        || [
            style.border_top,
            style.border_right,
            style.border_bottom,
            style.border_left,
        ]
        .iter()
        .any(|b| b.effective_width_pt() > 0.)
        || style.break_before != BreakValue::Auto
        || style.break_after != BreakValue::Auto
        || style.break_inside != BreakValue::Auto)
}

fn fixed_row_item(style: &ComputedStyle) -> bool {
    matches!(style.width,Dimension::Pt(w) if w>=1. && w.is_finite())
        && style.box_sizing == BoxSizing::ContentBox
        && [
            style.padding_left,
            style.padding_right,
            style.padding_top,
            style.padding_bottom,
        ]
        .iter()
        .all(|v| matches!(v,LengthOrPercent::Pt(n) if *n==0.))
        && unconstrained_box(style)
}
fn auto_column_box(style: &ComputedStyle) -> bool {
    style.width == Dimension::Auto && unconstrained_box(style)
}
fn unconstrained_box(style: &ComputedStyle) -> bool {
    style.column_count.is_none()
        && style.column_width_pt.is_none()
        && [
            style.height,
            style.min_width,
            style.min_height,
            style.max_width,
            style.max_height,
        ]
        .iter()
        .all(|v| *v == Dimension::Auto)
}

fn has_grid_text(nodes: &[StyledNode]) -> bool {
    nodes.iter().any(|node| match node {
        StyledNode::Text(text) => !text.trim().is_empty(),
        StyledNode::Element {
            style, children, ..
        } => style.display == Display::Inline && has_grid_text(children),
        StyledNode::LineBreak => false,
    })
}

fn contains_block(nodes: &[StyledNode]) -> bool {
    nodes.iter().any(|node| match node {
        StyledNode::Element {
            style, children, ..
        } => {
            style.display.is_block_like()
                || (style.display == Display::Inline && contains_block(children))
        }
        _ => false,
    })
}

fn default_display_for_tag(tag: &str) -> Display {
    match tag {
        "body" | "p" | "div" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "pre" | "section"
        | "article" | "main" | "header" | "footer" | "figure" | "figcaption" | "ul" | "ol"
        | "dl" | "dt" | "dd" | "hr" | "blockquote" | "address" | "aside" | "nav" => Display::Block,
        "li" => Display::ListItem,
        "table" => Display::Table,
        "caption" => Display::TableCaption,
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

fn apply_ua_defaults(
    tag: &str,
    elem: &NormalizedElement,
    parent_font_size: f32,
    style: &mut ComputedStyle,
) {
    if let Some(dir) = elem.attrs.get("dir") {
        match dir.trim().to_ascii_lowercase().as_str() {
            "ltr" => style.direction = TextDirection::Ltr,
            "rtl" => style.direction = TextDirection::Rtl,
            "auto" => style.direction = TextDirection::Auto,
            _ => {}
        }
    }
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
        "p" | "dl" => {
            apply_ua_font_dependent_margins(tag, style);
        }
        "ul" => {
            apply_ua_font_dependent_margins(tag, style);
            style.padding_left = LengthOrPercent::Pt(30.0);
            style.list_style_type = match elem.attrs.get("type").map(String::as_str) {
                Some("circle") => ListStyleType::Circle,
                Some("square") => ListStyleType::Square,
                Some("none") => ListStyleType::None,
                _ => ListStyleType::Disc,
            };
        }
        "ol" => {
            apply_ua_font_dependent_margins(tag, style);
            style.padding_left = LengthOrPercent::Pt(30.0);
            style.list_style_type = match elem.attrs.get("type").map(String::as_str) {
                Some("a") => ListStyleType::LowerAlpha,
                Some("A") => ListStyleType::UpperAlpha,
                Some("i") => ListStyleType::LowerRoman,
                Some("I") => ListStyleType::UpperRoman,
                _ => ListStyleType::Decimal,
            };
        }
        "dd" => {
            style.margin_left_pt = 30.0;
            style.margin_left = LengthOrPercent::Pt(30.0);
        }
        "blockquote" => {
            apply_ua_font_dependent_margins(tag, style);
            style.margin_left_pt = 30.0;
            style.margin_right_pt = 30.0;
            style.margin_left = LengthOrPercent::Pt(30.0);
            style.margin_right = LengthOrPercent::Pt(30.0);
        }
        "hr" => {
            set_uniform_vertical_margin(style, 6.0, 6.0);
            style.border_top = BorderSide {
                width_pt: 0.75,
                style: BorderStyle::Solid,
                color: None,
            };
        }
        "figure" => {
            apply_ua_font_dependent_margins(tag, style);
            style.margin_left_pt = 30.0;
            style.margin_right_pt = 30.0;
            style.margin_left = LengthOrPercent::Pt(30.0);
            style.margin_right = LengthOrPercent::Pt(30.0);
        }
        "a" if elem.attrs.contains_key("href") => {
            style.color = Color {
                r: 0.0,
                g: 0.0,
                b: 238.0 / 255.0,
            };
            style.text_decoration.underline = true;
        }
        "strong" | "b" => {
            style.font_weight = FontWeight::BOLD;
        }
        "em" | "i" => {
            style.font_style = FontStyle::Italic;
        }
        "small" => {
            style.font_size_pt = (parent_font_size * 0.8333333).max(1.0);
        }
        "sub" => {
            style.font_size_pt = (parent_font_size * 0.8333333).max(1.0);
            style.vertical_shift = VerticalShift::Sub;
        }
        "sup" => {
            style.font_size_pt = (parent_font_size * 0.8333333).max(1.0);
            style.vertical_shift = VerticalShift::Super;
        }
        "u" => {
            style.text_decoration.underline = true;
        }
        "s" | "del" => {
            style.text_decoration.line_through = true;
        }
        "mark" => {
            style.background_color = Some(Color {
                r: 1.0,
                g: 1.0,
                b: 0.0,
            });
        }
        "code" => {
            style.font_family = vec!["monospace".to_string()];
        }
        "pre" => {
            style.font_family = vec!["monospace".to_string()];
            style.white_space = WhiteSpace::Pre;
            set_uniform_vertical_margin(style, 6.0, 6.0);
        }
        "caption" => {
            style.text_align = TextAlign::Center;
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
        "p" | "figure" | "ul" | "ol" | "dl" | "blockquote" => {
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
        CssPropertyValue::CustomProperty(..)
        | CssPropertyValue::DeferredVariable(..)
        | CssPropertyValue::InvalidVariable(..)
        | CssPropertyValue::UnsupportedRem => {}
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
        CssPropertyValue::TextAlign(ta) => {
            style.text_align = *ta;
            style.text_align_explicit = true;
        }
        CssPropertyValue::Color(c) => style.color = *c,
        CssPropertyValue::Grid => {
            style.grid = true;
            style.flex_column = false;
            style.display = Display::Block;
        }
        CssPropertyValue::GridTracks(n) => style.grid_tracks = *n,
        CssPropertyValue::Gap(g) => {
            style.column_gap_pt = Some(*g);
            style.row_gap_pt = *g;
        }
        CssPropertyValue::FlexDirection(row) => style.row_direction = *row,
        CssPropertyValue::FlexWrap(wrap) => style.flex_wrap = *wrap,
        CssPropertyValue::FlexDisplay => {
            style.grid = false;
            style.display = Display::Block;
            style.flex_column = true;
        }
        CssPropertyValue::RowGap(gap) => style.row_gap_pt = *gap,
        CssPropertyValue::Display(d) => {
            style.grid = false;
            style.flex_column = false;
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
        CssPropertyValue::Position(position) => {
            style.relative = *position == Position::Relative;
            style.fixed = *position == Position::Fixed;
        }
        CssPropertyValue::Inset(side, value) => style.insets_pt[*side] = *value,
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
        CssPropertyValue::Orphans(n) => style.orphans = *n,
        CssPropertyValue::Widows(n) => style.widows = *n,
        CssPropertyValue::ColumnCount(c) => style.column_count = *c,
        CssPropertyValue::ColumnWidth(w) => style.column_width_pt = *w,
        CssPropertyValue::Columns { count, width } => {
            style.column_count = *count;
            style.column_width_pt = *width;
        }
        CssPropertyValue::ColumnGap(g) => style.column_gap_pt = *g,
        CssPropertyValue::ColumnRule(spec) => apply_border_spec(&mut style.column_rule, *spec),
        CssPropertyValue::ColumnRuleWidth(w) => style.column_rule.width_pt = *w,
        CssPropertyValue::ColumnRuleStyle(s) => style.column_rule.style = *s,
        CssPropertyValue::ColumnRuleColor(c) => style.column_rule.color = *c,
        CssPropertyValue::ListStyle {
            list_type,
            position,
        } => {
            if let Some(lt) = list_type {
                style.list_style_type = *lt;
            }
            if let Some(pos) = position {
                style.list_style_position = *pos;
            }
        }
        CssPropertyValue::ListStyleType(lt) => style.list_style_type = *lt,
        CssPropertyValue::ListStylePosition(pos) => style.list_style_position = *pos,
        CssPropertyValue::TextDecoration(td) => style.text_decoration = *td,
        CssPropertyValue::TextTransform(tt) => style.text_transform = *tt,
        CssPropertyValue::LetterSpacing(pt) => style.letter_spacing_pt = *pt,
        CssPropertyValue::TextIndent(ti) => style.text_indent = ti.resolve_margin(elem_font_size),
        CssPropertyValue::BorderRadius(r) => style.border_radius_pt = *r,
        CssPropertyValue::Opacity(o) => style.opacity = *o,
        CssPropertyValue::BorderSpacing(bs) => style.border_spacing_pt = *bs,
        CssPropertyValue::VerticalShift(vs) => style.vertical_shift = *vs,
        CssPropertyValue::Direction(dir) => style.direction = *dir,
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
    let page_body = &stmt[open_brace + 1..];
    let has_custom = contains_custom_declaration(page_body);
    if has_custom || contains_var_function(page_body) {
        diagnostics.push(
            Diagnostic::new(
                DiagnosticKind::Unsupported,
                "unsupported-css-variable",
                PipelineStage::Styles,
                "@page",
                "Custom properties and var() in @page and margin boxes are unsupported",
            )
            .with_location(Some(loc.clone()))
            .with_affects_layout(true),
        );
    }
    let prelude = stmt["@page".len()..open_brace].trim();
    let side = prelude.eq_ignore_ascii_case(":left") || prelude.eq_ignore_ascii_case(":right");
    let first = prelude.eq_ignore_ascii_case(":first");
    if side && !stmt[open_brace + 1..].contains('@') {
        let body = stmt[open_brace + 1..].strip_suffix('}').unwrap_or_default();
        if let Some(pair) = facing_margins(body) {
            if prelude.eq_ignore_ascii_case(":left") {
                page_style.left_page = Some(pair);
            } else {
                page_style.right_page = Some(pair);
            }
        } else {
            diagnostics.push(
                Diagnostic::new(
                    DiagnosticKind::Unsupported,
                    "unsupported-css-page-margins",
                    PipelineStage::Styles,
                    prelude,
                    "Facing pages require only margin-left and margin-right with absolute lengths; !important is unsupported",
                )
                .with_location(Some(loc))
                .with_affects_layout(true),
            );
        }
        return Ok(());
    }
    if !prelude.is_empty() && !side && !first {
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

    if first && !page_decls_text.trim().is_empty() {
        for decl in page_decls_text
            .split(';')
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            if let Some((prop, value)) = decl.split_once(':')
                && prop.trim().eq_ignore_ascii_case("counter-reset")
                && page_style.overrides.reset_first_counter(value)
            {
                continue;
            }
            diagnostics.push(Diagnostic::new(
                DiagnosticKind::Unsupported, "unsupported-css-page-margins",
                PipelineStage::Styles, prelude,
                "Only counter-reset: page with an optional nonnegative 32-bit signed integer is supported on :first",
            ).with_location(Some(loc.clone())).with_affects_layout(true));
        }
        page_decls_text.clear();
        if margin_boxes.is_empty() {
            return Ok(());
        }
    }
    if (side || first) && (!page_decls_text.trim().is_empty() || margin_boxes.is_empty()) {
        diagnostics.push(
            Diagnostic::new(
                DiagnosticKind::Unsupported,
                "unsupported-css-page-margins",
                PipelineStage::Styles,
                prelude,
                "Use separate page rules for margin-box content and facing margins",
            )
            .with_location(Some(loc))
            .with_affects_layout(true),
        );
        return Ok(());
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
            "size" => match parse_page_size(val, page_opts.size) {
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
        let (slot, target, align) = match box_name.as_str() {
            "@top-left" => (0, &mut page_style.top_left, TextAlign::Left),
            "@top-center" => (1, &mut page_style.top_center, TextAlign::Center),
            "@top-right" => (2, &mut page_style.top_right, TextAlign::Right),
            "@bottom-left" => (3, &mut page_style.bottom_left, TextAlign::Left),
            "@bottom-center" => (4, &mut page_style.bottom_center, TextAlign::Center),
            "@bottom-right" => (5, &mut page_style.bottom_right, TextAlign::Right),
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
        style.text_align = align;
        if first || side {
            // Stage a complete override before changing the fallback box.
            match parse_box_override(&box_body) {
                Ok(content) => {
                    let overrides = &mut page_style.overrides;
                    let slots = if first {
                        &mut overrides.first
                    } else if prelude.eq_ignore_ascii_case(":left") {
                        &mut overrides.left
                    } else {
                        &mut overrides.right
                    };
                    slots[slot] = Some(content);
                    if target.is_none() {
                        page_style.overrides.provisional[slot] = true;
                        *target = Some(PageMarginBoxStyle {
                            content: Vec::new(),
                            style,
                        });
                    }
                }
                Err(msg) => diagnostics.push(
                    Diagnostic::new(
                        DiagnosticKind::Unsupported,
                        "unsupported-css-page-box-override",
                        PipelineStage::Styles,
                        &box_name,
                        msg,
                    )
                    .with_location(Some(make_location(box_line, 1, source_label)))
                    .with_affects_layout(true),
                ),
            }
            continue;
        }
        if !page_style.overrides.provisional[slot]
            && let Some(previous) = target.as_ref()
        {
            style = previous.style.clone();
        }
        page_style.overrides.provisional[slot] = false;
        let mut content = target
            .as_ref()
            .map(|b| b.content.clone())
            .unwrap_or_default();
        let mut important = page_style.overrides.important[slot];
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
                    Ok(parts) => {
                        if !important || raw_val.trim().ends_with("!important") {
                            important = raw_val.trim().ends_with("!important");
                            content = parts;
                        }
                    }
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
                if raw_val.trim().ends_with("!important") {
                    diagnostics.push(
                        Diagnostic::new(
                            DiagnosticKind::Unsupported,
                            "unsupported-css-page-box-important",
                            PipelineStage::Styles,
                            &prop,
                            "Important margin-box style declarations are unsupported",
                        )
                        .with_location(Some(make_location(box_line, 1, source_label)))
                        .with_affects_layout(true),
                    );
                    continue;
                }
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
        page_style.overrides.important[slot] = important;
        *target = Some(PageMarginBoxStyle { content, style });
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
                    format!(
                        "@font-face src denied: {}",
                        crate::security::sanitize_uri_for_log(url)
                    ),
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

fn parse_page_size(val: &str, default: PageSize) -> Option<PageSize> {
    let tokens: Vec<String> = val
        .split_whitespace()
        .map(str::to_ascii_lowercase)
        .collect();
    let orient = |size: PageSize, landscape: bool| {
        let short = size.width_pt.min(size.height_pt);
        let long = size.width_pt.max(size.height_pt);
        if landscape {
            PageSize::custom(long, short)
        } else {
            PageSize::custom(short, long)
        }
    };
    match tokens.as_slice() {
        [value] if value == "auto" => Some(default),
        [value] if value == "portrait" || value == "landscape" => {
            Some(orient(default, value == "landscape"))
        }
        [value] => named_page_size(value).or_else(|| {
            let side = parse_positive_length_pt(value)?;
            Some(PageSize::custom(side, side))
        }),
        [first, second] if first == "portrait" || first == "landscape" => {
            named_page_size(second).map(|size| orient(size, first == "landscape"))
        }
        [first, second] if second == "portrait" || second == "landscape" => {
            named_page_size(first).map(|size| orient(size, second == "landscape"))
        }
        [w, h] => Some(PageSize::custom(
            parse_positive_length_pt(w)?,
            parse_positive_length_pt(h)?,
        )),
        _ => None,
    }
}

fn named_page_size(name: &str) -> Option<PageSize> {
    let mm = |width: f32, height: f32| PageSize::custom(width * 72.0 / 25.4, height * 72.0 / 25.4);
    match name {
        "a3" => Some(mm(297.0, 420.0)),
        "a4" => Some(mm(210.0, 297.0)),
        "a5" => Some(mm(148.0, 210.0)),
        "b4" => Some(mm(250.0, 353.0)),
        "b5" => Some(mm(176.0, 250.0)),
        "jis-b4" => Some(mm(257.0, 364.0)),
        "jis-b5" => Some(mm(182.0, 257.0)),
        "letter" => Some(PageSize::LETTER),
        "legal" => Some(PageSize::custom(612.0, 1008.0)),
        "ledger" => Some(PageSize::custom(792.0, 1224.0)),
        _ => None,
    }
}

fn parse_box_override(body: &str) -> Result<Vec<PageMarginContentPart>, String> {
    let mut content = None;
    for declaration in body.split(';').map(str::trim).filter(|s| !s.is_empty()) {
        if let Some((name, value)) = declaration.split_once(':')
            && name.trim().eq_ignore_ascii_case("content")
            && !value.trim().is_empty()
        {
            content = Some(parse_margin_box_content(value)?);
        } else {
            return Err("Only content declarations are supported in selected page boxes".into());
        }
    }
    content.ok_or_else(|| "Missing margin-box content".into())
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
            let unsupported = || format!("unsupported CSS content token '{tok}'");
            let args = tok
                .strip_prefix("counter(")
                .and_then(|v| v.strip_suffix(')'))
                .ok_or_else(unsupported)?;
            let mut args = args.split(',').map(str::trim);
            let total = match args.next() {
                Some("page") => false,
                Some("pages") => true,
                _ => return Err(unsupported()),
            };
            let format = match args.next() {
                None | Some("decimal") => None,
                Some("decimal-leading-zero") => Some(PageNumberFormat::LeadingZero),
                Some("lower-roman") => Some(PageNumberFormat::Roman { upper: false }),
                Some("upper-roman") => Some(PageNumberFormat::Roman { upper: true }),
                Some("lower-alpha" | "lower-latin") => {
                    Some(PageNumberFormat::Alpha { upper: false })
                }
                Some("upper-alpha" | "upper-latin") => {
                    Some(PageNumberFormat::Alpha { upper: true })
                }
                _ => return Err(unsupported()),
            };
            if args.next().is_some() {
                return Err(unsupported());
            }
            parts.push(match format {
                Some(format) => PageMarginContentPart::StyledCounter { total, format },
                None if total => PageMarginContentPart::CounterPages,
                None => PageMarginContentPart::CounterPage,
            });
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
    for raw in split_selector_commas(text) {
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

fn split_selector_commas(text: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut start = 0usize;
    let mut bracket = 0usize;
    let mut paren = 0usize;
    let mut quote: Option<u8> = None;
    let bytes = text.as_bytes();
    for (i, &b) in bytes.iter().enumerate() {
        if let Some(q) = quote {
            if b == q {
                quote = None;
            }
        } else {
            match b {
                b'"' | b'\'' => quote = Some(b),
                b'[' => bracket += 1,
                b']' => bracket = bracket.saturating_sub(1),
                b'(' => paren += 1,
                b')' => paren = paren.saturating_sub(1),
                b',' if bracket == 0 && paren == 0 => {
                    out.push(&text[start..i]);
                    start = i + 1;
                }
                _ => {}
            }
        }
    }
    out.push(&text[start..]);
    out
}

fn parse_selector(part: &str) -> Option<Selector> {
    let trimmed = part.trim();
    if trimmed.is_empty() {
        return None;
    }

    #[derive(Clone, Copy)]
    enum Token<'a> {
        Simple(&'a str),
        Comb(Combinator),
    }

    let bytes = trimmed.as_bytes();
    let mut tokens = Vec::new();
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i].is_ascii_whitespace() {
            while i < bytes.len() && bytes[i].is_ascii_whitespace() {
                i += 1;
            }
            if !tokens.is_empty()
                && i < bytes.len()
                && !matches!(bytes[i], b'>' | b'+' | b'~')
                && !matches!(tokens.last(), Some(Token::Comb(_)))
            {
                tokens.push(Token::Comb(Combinator::Descendant));
            }
            continue;
        }
        if matches!(bytes[i], b'>' | b'+' | b'~') {
            let comb = match bytes[i] {
                b'>' => Combinator::Child,
                b'+' => Combinator::AdjacentSibling,
                b'~' => Combinator::GeneralSibling,
                _ => unreachable!(),
            };
            if tokens.is_empty()
                || matches!(
                    tokens.last(),
                    Some(Token::Comb(
                        Combinator::Child
                            | Combinator::AdjacentSibling
                            | Combinator::GeneralSibling
                    ))
                )
            {
                return None;
            }
            if matches!(tokens.last(), Some(Token::Comb(Combinator::Descendant))) {
                tokens.pop();
            }
            tokens.push(Token::Comb(comb));
            i += 1;
            while i < bytes.len() && bytes[i].is_ascii_whitespace() {
                i += 1;
            }
            continue;
        }

        let start = i;
        let mut bracket = 0usize;
        let mut paren = 0usize;
        let mut quote: Option<u8> = None;
        while i < bytes.len() {
            let b = bytes[i];
            if let Some(q) = quote {
                if b == q {
                    quote = None;
                }
                i += 1;
            } else {
                match b {
                    b'"' | b'\'' => {
                        quote = Some(b);
                        i += 1;
                    }
                    b'[' => {
                        bracket += 1;
                        i += 1;
                    }
                    b']' => {
                        bracket = bracket.checked_sub(1)?;
                        i += 1;
                    }
                    b'(' => {
                        paren += 1;
                        i += 1;
                    }
                    b')' => {
                        paren = paren.checked_sub(1)?;
                        i += 1;
                    }
                    b if (b.is_ascii_whitespace() || matches!(b, b'>' | b'+' | b'~'))
                        && bracket == 0
                        && paren == 0 =>
                    {
                        break;
                    }
                    _ => i += 1,
                }
            }
        }
        if bracket != 0 || paren != 0 || quote.is_some() {
            return None;
        }
        tokens.push(Token::Simple(&trimmed[start..i]));
    }

    let first_str = match tokens.first()? {
        Token::Simple(s) => *s,
        Token::Comb(_) => return None,
    };
    let first = parse_simple_selector(first_str)?;
    let mut steps = Vec::new();
    let mut idx = 1usize;
    while idx < tokens.len() {
        let comb = match tokens[idx] {
            Token::Comb(c) => c,
            Token::Simple(_) => return None,
        };
        let simple_str = match tokens.get(idx + 1)? {
            Token::Simple(s) => *s,
            Token::Comb(_) => return None,
        };
        steps.push((comb, parse_simple_selector(simple_str)?));
        idx += 2;
    }

    // The normalized HTML element is styled separately from the body tree.
    if !steps.is_empty()
        && (first.pseudos.contains(&PseudoClass::Root)
            || steps
                .iter()
                .any(|(_, s)| s.pseudos.contains(&PseudoClass::Root)))
    {
        return None;
    }
    Some(Selector { first, steps })
}

fn parse_simple_selector(part: &str) -> Option<SimpleSelector> {
    if part.is_empty() {
        return None;
    }
    let mut tag = None;
    let mut id = None;
    let mut classes = Vec::new();
    let mut attrs = Vec::new();
    let mut pseudos = Vec::new();
    let mut universal = false;

    let mut rest = part;
    if !matches!(rest.as_bytes()[0], b'.' | b'#' | b'[' | b':') {
        let next = rest.find(['.', '#', '[', ':']).unwrap_or(rest.len());
        let head = &rest[..next];
        if head == "*" {
            universal = true;
        } else if is_css_ident(head) {
            tag = Some(head.to_ascii_lowercase());
        } else {
            return None;
        }
        rest = &rest[next..];
    }

    while !rest.is_empty() {
        let sigil = rest.as_bytes()[0];
        match sigil {
            b'.' | b'#' => {
                let tail = &rest[1..];
                let next = tail.find(['.', '#', '[', ':']).unwrap_or(tail.len());
                let ident = &tail[..next];
                if !is_css_ident(ident) {
                    return None;
                }
                if sigil == b'.' {
                    classes.push(ident.to_string());
                } else {
                    if id.is_some() {
                        return None;
                    }
                    id = Some(ident.to_string());
                }
                rest = &tail[next..];
            }
            b'[' => {
                let tail = &rest[1..];
                let end = find_closing_delimiter(tail, b'[', b']')?;
                let attr_sel = parse_attr_selector(&tail[..end])?;
                attrs.push(attr_sel);
                rest = &tail[end + 1..];
            }
            b':' => {
                if rest.starts_with("::") {
                    return None;
                }
                let tail = &rest[1..];
                let next_delim = tail.find(['.', '#', '[', ':', '(']).unwrap_or(tail.len());
                let (pseudo, consumed) =
                    if next_delim < tail.len() && tail.as_bytes()[next_delim] == b'(' {
                        let close = find_closing_delimiter(&tail[next_delim + 1..], b'(', b')')?;
                        let name = tail[..next_delim].to_ascii_lowercase();
                        let arg = tail[next_delim + 1..next_delim + 1 + close].trim();
                        let p = match name.as_str() {
                            "nth-child" => parse_nth_child(arg)?,
                            _ => return None,
                        };
                        (p, next_delim + 1 + close + 1)
                    } else {
                        let name = tail[..next_delim].to_ascii_lowercase();
                        let p = match name.as_str() {
                            "root" => PseudoClass::Root,
                            "first-child" => PseudoClass::FirstChild,
                            "last-child" => PseudoClass::LastChild,
                            "only-child" => PseudoClass::OnlyChild,
                            "empty" => PseudoClass::Empty,
                            _ => return None,
                        };
                        (p, next_delim)
                    };
                pseudos.push(pseudo);
                rest = &tail[consumed..];
            }
            _ => return None,
        }
    }

    Some(SimpleSelector {
        tag,
        id,
        classes,
        attrs,
        pseudos,
        universal,
    })
}

fn find_closing_delimiter(s: &str, open: u8, close: u8) -> Option<usize> {
    let mut depth = 1usize;
    let mut quote: Option<u8> = None;
    for (i, &b) in s.as_bytes().iter().enumerate() {
        if let Some(q) = quote {
            if b == q {
                quote = None;
            }
        } else if b == b'"' || b == b'\'' {
            quote = Some(b);
        } else if b == open {
            depth += 1;
        } else if b == close {
            depth -= 1;
            if depth == 0 {
                return Some(i);
            }
        }
    }
    None
}

fn parse_attr_selector(inner: &str) -> Option<AttrSelector> {
    let trimmed = inner.trim();
    if trimmed.is_empty() {
        return None;
    }
    type AttrCtor = fn(String) -> AttrOp;
    let ops: [(&str, AttrCtor); 6] = [
        ("^=", AttrOp::Prefix),
        ("$=", AttrOp::Suffix),
        ("*=", AttrOp::Substring),
        ("|=", AttrOp::DashMatch),
        ("~=", AttrOp::Includes),
        ("=", AttrOp::Exact),
    ];
    for (sym, mk_op) in ops {
        if let Some((name, raw_val)) = trimmed.split_once(sym) {
            let attr_name = name.trim().to_ascii_lowercase();
            if !is_css_ident(&attr_name) {
                return None;
            }
            let val = raw_val.trim();
            let unquoted = if (val.starts_with('"') && val.ends_with('"') && val.len() >= 2)
                || (val.starts_with('\'') && val.ends_with('\'') && val.len() >= 2)
            {
                val[1..val.len() - 1].to_string()
            } else if !val.is_empty() && !val.contains(char::is_whitespace) {
                val.to_string()
            } else {
                return None;
            };
            return Some(AttrSelector {
                name: attr_name,
                op: mk_op(unquoted),
            });
        }
    }
    let attr_name = trimmed.to_ascii_lowercase();
    is_css_ident(&attr_name).then_some(AttrSelector {
        name: attr_name,
        op: AttrOp::Present,
    })
}

fn parse_nth_child(arg: &str) -> Option<PseudoClass> {
    let clean: String = arg
        .chars()
        .filter(|c| !c.is_ascii_whitespace())
        .collect::<String>()
        .to_ascii_lowercase();
    if clean == "odd" {
        return Some(PseudoClass::NthChild { a: 2, b: 1 });
    }
    if clean == "even" {
        return Some(PseudoClass::NthChild { a: 2, b: 0 });
    }
    if let Ok(b) = clean.parse::<i32>() {
        return Some(PseudoClass::NthChild { a: 0, b });
    }
    if let Some((a_part, b_part)) = clean.split_once('n') {
        let a = match a_part {
            "" | "+" => 1,
            "-" => -1,
            other => other.parse::<i32>().ok()?,
        };
        let b = if b_part.is_empty() {
            0
        } else {
            b_part.parse::<i32>().ok()?
        };
        return Some(PseudoClass::NthChild { a, b });
    }
    None
}

fn is_css_ident(s: &str) -> bool {
    !s.is_empty()
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

// Detect function tokens outside quoted strings; a font family or URL may contain
// the literal characters "var(" without invoking a custom property.
fn contains_var_function(value: &str) -> bool {
    let bytes = value.as_bytes();
    let mut i = 0;
    let mut quote = None;
    while i < bytes.len() {
        let b = bytes[i];
        if b == b'\\' {
            i = (i + 2).min(bytes.len());
            continue;
        }
        if let Some(q) = quote {
            if b == q {
                quote = None;
            }
        } else if b == b'\'' || b == b'"' {
            quote = Some(b);
        } else if i + 4 <= bytes.len()
            && bytes[i..i + 4].eq_ignore_ascii_case(b"var(")
            && (i == 0
                || !(bytes[i - 1].is_ascii_alphanumeric()
                    || bytes[i - 1] == b'-'
                    || bytes[i - 1] == b'_'))
        {
            return true;
        }
        i += 1;
    }
    false
}

// Find declarations without treating quoted text as CSS syntax.
fn contains_custom_declaration(css: &str) -> bool {
    let css = strip_css_comments(css);
    let mut start = 0;
    let mut quote = None;
    let mut escaped = false;
    for (i, b) in css.bytes().enumerate() {
        if escaped {
            escaped = false;
            continue;
        }
        if b == b'\\' {
            escaped = true;
            continue;
        }
        if let Some(q) = quote {
            if b == q {
                quote = None;
            }
        } else if b == b'\'' || b == b'"' {
            quote = Some(b);
        } else if matches!(b, b';' | b'{' | b'}') {
            start = i + 1;
        } else if b == b':' && css[start..i].trim().starts_with("--") {
            return true;
        }
    }
    false
}

fn strip_important(value: &str) -> (&str, bool) {
    let mut quote = None;
    let mut escaped = false;
    let mut bang = None;
    for (i, b) in value.bytes().enumerate() {
        if escaped {
            escaped = false;
            continue;
        }
        if b == b'\\' {
            escaped = true;
            continue;
        }
        if let Some(q) = quote {
            if b == q {
                quote = None;
            }
        } else if b == b'\'' || b == b'"' {
            quote = Some(b);
        } else if b == b'!' {
            bang = Some(i);
        }
    }
    if let Some(i) = bang
        && value[i + 1..].trim().eq_ignore_ascii_case("important")
    {
        return (value[..i].trim_end(), true);
    }
    (value, false)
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
    // Require explicit direction alongside display, even on unused selectors.
    let has_direction = cleaned
        .split(';')
        .filter_map(|d| d.split_once(':'))
        .any(|(p, v)| {
            p.trim().eq_ignore_ascii_case("flex-direction")
                && matches!(
                    v.split('!')
                        .next()
                        .unwrap()
                        .trim()
                        .to_ascii_lowercase()
                        .as_str(),
                    "column" | "row"
                )
        });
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
            let safe_decl = crate::security::sanitize_for_log(trimmed);
            diagnostics.push(
                Diagnostic::new(
                    DiagnosticKind::IgnoredByStandard,
                    "css-syntax-ignored",
                    PipelineStage::Styles,
                    "css-declaration",
                    format!("malformed CSS declaration '{safe_decl}' ignored by standard"),
                )
                .with_location(Some(loc))
                .with_affects_layout(false),
            );
            continue;
        };

        let raw_name = raw_prop.trim();
        let prop = if raw_name.starts_with("--") {
            raw_name.to_string()
        } else {
            raw_name.to_ascii_lowercase()
        };
        let val_trimmed = raw_val.trim();
        let (val_no_imp, important) = strip_important(val_trimmed);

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
                format!(
                    "CSS url() resource denied in {prop}: {}",
                    crate::security::sanitize_uri_for_log(&uri)
                ),
                diagnostics.clone(),
            ));
        }

        if prop.starts_with("--") {
            if tokens::valid_name(&prop) {
                result.push(ParsedDeclaration {
                    value: CssPropertyValue::CustomProperty(prop, val_no_imp.to_string()),
                    important,
                });
            } else {
                diagnostics.push(
                    Diagnostic::new(
                        DiagnosticKind::Unsupported,
                        "unsupported-css-variable",
                        PipelineStage::Styles,
                        &prop,
                        "Unsupported custom property name or value",
                    )
                    .with_location(Some(loc))
                    .with_affects_layout(true),
                );
            }
            continue;
        }
        if contains_var_function(val_no_imp) {
            if matches!(
                prop.as_str(),
                "color" | "width" | "font-size" | "margin-left"
            ) {
                result.push(ParsedDeclaration {
                    value: CssPropertyValue::DeferredVariable(prop, val_no_imp.to_string()),
                    important,
                });
            } else {
                diagnostics.push(
                    Diagnostic::new(
                        DiagnosticKind::Unsupported,
                        "unsupported-css-variable",
                        PipelineStage::Styles,
                        &prop,
                        "var() is unsupported for this property",
                    )
                    .with_location(Some(loc))
                    .with_affects_layout(true),
                );
            }
            continue;
        }

        let parsed = match prop.as_str() {
            "display" if val_no_imp.eq_ignore_ascii_case("grid") => {
                PropertyParse::Supported(CssPropertyValue::Grid)
            }
            "grid-template-columns" => {
                let mut tracks = val_no_imp.split_ascii_whitespace();
                let n = tracks.clone().count();
                if (2..=8).contains(&n) && tracks.all(|t| t.eq_ignore_ascii_case("1fr")) {
                    PropertyParse::Supported(CssPropertyValue::GridTracks(n))
                } else {
                    PropertyParse::UnsupportedFeature(
                        "Grid requires two to eight literal 1fr tracks".into(),
                    )
                }
            }
            "display" if has_direction && val_no_imp.eq_ignore_ascii_case("flex") => {
                PropertyParse::Supported(CssPropertyValue::FlexDisplay)
            }
            "flex-direction"
                if matches!(val_no_imp.to_ascii_lowercase().as_str(), "column" | "row") =>
            {
                PropertyParse::Supported(CssPropertyValue::FlexDirection(
                    val_no_imp.eq_ignore_ascii_case("row"),
                ))
            }
            "flex-wrap"
                if matches!(val_no_imp.to_ascii_lowercase().as_str(), "wrap" | "nowrap") =>
            {
                PropertyParse::Supported(CssPropertyValue::FlexWrap(
                    val_no_imp.eq_ignore_ascii_case("wrap"),
                ))
            }
            "gap" | "row-gap" => parse_nonneg_length_pt(&val_no_imp.to_ascii_lowercase())
                .map(|v| {
                    PropertyParse::Supported(if prop == "gap" {
                        CssPropertyValue::Gap(v)
                    } else {
                        CssPropertyValue::RowGap(v)
                    })
                })
                .unwrap_or_else(|| {
                    PropertyParse::UnsupportedFeature(
                        "column gap requires a single absolute length".into(),
                    )
                }),
            _ => parse_supported_property(&prop, val_no_imp),
        };
        match parsed {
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
                let safe_val = crate::security::sanitize_for_log(val_no_imp);
                diagnostics.push(
                    Diagnostic::new(
                        DiagnosticKind::IgnoredByStandard,
                        "css-invalid-value",
                        PipelineStage::Styles,
                        &prop,
                        format!(
                            "invalid CSS value '{safe_val}' for '{prop}' ignored per CSS specification"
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
        "font-size" => {
            let lower = val.trim().to_ascii_lowercase();
            if lower
                .strip_suffix("rem")
                .and_then(|n| n.trim().parse::<f32>().ok())
                .is_some_and(|n| n.is_finite() && n > 0.0)
            {
                PropertyParse::Supported(CssPropertyValue::UnsupportedRem)
            } else {
                parse_font_size(val)
                    .map(|s| PropertyParse::Supported(CssPropertyValue::FontSize(s)))
                    .unwrap_or(PropertyParse::InvalidValue)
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
            "left" => PropertyParse::Supported(CssPropertyValue::TextAlign(TextAlign::Left)),
            "center" => PropertyParse::Supported(CssPropertyValue::TextAlign(TextAlign::Center)),
            "right" => PropertyParse::Supported(CssPropertyValue::TextAlign(TextAlign::Right)),
            "justify" => PropertyParse::Supported(CssPropertyValue::TextAlign(TextAlign::Justify)),
            "start" => PropertyParse::Supported(CssPropertyValue::TextAlign(TextAlign::Start)),
            "end" => PropertyParse::Supported(CssPropertyValue::TextAlign(TextAlign::End)),
            _ => PropertyParse::InvalidValue,
        },
        "color" => match parse_color(val) {
            Some(c) => PropertyParse::Supported(CssPropertyValue::Color(c)),
            None => PropertyParse::InvalidValue,
        },
        "display" => match val.to_ascii_lowercase().as_str() {
            "block" => PropertyParse::Supported(CssPropertyValue::Display(Display::Block)),
            "inline-block" => {
                PropertyParse::Supported(CssPropertyValue::Display(Display::InlineBlock))
            }
            "list-item" => PropertyParse::Supported(CssPropertyValue::Display(Display::ListItem)),
            "inline" => PropertyParse::Supported(CssPropertyValue::Display(Display::Inline)),
            "none" => PropertyParse::Supported(CssPropertyValue::Display(Display::None)),
            "table" => PropertyParse::Supported(CssPropertyValue::Display(Display::Table)),
            "table-caption" => {
                PropertyParse::Supported(CssPropertyValue::Display(Display::TableCaption))
            }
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
            "flex" | "inline-flex" | "grid" | "inline-grid" | "contents" => {
                PropertyParse::UnsupportedFeature(format!(
                    "display: {} is outside supported scope",
                    val.to_ascii_lowercase()
                ))
            }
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
        "position" => match val.to_ascii_lowercase().as_str() {
            "relative" => PropertyParse::Supported(CssPropertyValue::Position(Position::Relative)),
            "static" => PropertyParse::Supported(CssPropertyValue::Position(Position::Static)),
            "fixed" => PropertyParse::Supported(CssPropertyValue::Position(Position::Fixed)),
            _ => PropertyParse::UnsupportedFeature(
                "only static, relative and restricted fixed positioning are supported".into(),
            ),
        },
        "top" | "right" | "bottom" | "left" => {
            let side = match prop {
                "top" => 0,
                "right" => 1,
                "bottom" => 2,
                _ => 3,
            };
            let lower = val.to_ascii_lowercase();
            if lower == "auto" {
                return PropertyParse::Supported(CssPropertyValue::Inset(side, None));
            }
            match parse_signed_length_pt(&lower) {
                Some(n) => PropertyParse::Supported(CssPropertyValue::Inset(side, Some(n))),
                None => PropertyParse::UnsupportedFeature(
                    "insets require auto or an absolute length".into(),
                ),
            }
        }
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
            "sub" => PropertyParse::Supported(CssPropertyValue::VerticalShift(VerticalShift::Sub)),
            "super" => {
                PropertyParse::Supported(CssPropertyValue::VerticalShift(VerticalShift::Super))
            }
            _ => PropertyParse::InvalidValue,
        },
        "orphans" => match val.trim().parse::<usize>() {
            Ok(n) if n >= 1 => PropertyParse::Supported(CssPropertyValue::Orphans(n)),
            _ => PropertyParse::InvalidValue,
        },
        "widows" => match val.trim().parse::<usize>() {
            Ok(n) if n >= 1 => PropertyParse::Supported(CssPropertyValue::Widows(n)),
            _ => PropertyParse::InvalidValue,
        },
        "column-count" => match val.trim().to_ascii_lowercase().as_str() {
            "auto" => PropertyParse::Supported(CssPropertyValue::ColumnCount(None)),
            other => match other.parse::<usize>() {
                Ok(n) if n >= 1 => PropertyParse::Supported(CssPropertyValue::ColumnCount(Some(n))),
                _ => PropertyParse::InvalidValue,
            },
        },
        "column-width" => match val.trim().to_ascii_lowercase().as_str() {
            "auto" => PropertyParse::Supported(CssPropertyValue::ColumnWidth(None)),
            other => parse_positive_length_pt(other)
                .map(|pt| PropertyParse::Supported(CssPropertyValue::ColumnWidth(Some(pt))))
                .unwrap_or(PropertyParse::InvalidValue),
        },
        "columns" => parse_columns_shorthand(val),
        "column-gap" => match val.trim().to_ascii_lowercase().as_str() {
            "normal" => PropertyParse::Supported(CssPropertyValue::ColumnGap(None)),
            other => parse_nonneg_length_pt(other)
                .map(|pt| PropertyParse::Supported(CssPropertyValue::ColumnGap(Some(pt))))
                .unwrap_or(PropertyParse::InvalidValue),
        },
        "column-rule" => parse_border_shorthand(val, CssPropertyValue::ColumnRule),
        "column-rule-width" => parse_border_width_token(val)
            .map(|w| PropertyParse::Supported(CssPropertyValue::ColumnRuleWidth(w)))
            .unwrap_or(PropertyParse::InvalidValue),
        "column-rule-style" => parse_border_style_prop(val, CssPropertyValue::ColumnRuleStyle),
        "column-rule-color" => parse_border_color_token(val)
            .map(|c| PropertyParse::Supported(CssPropertyValue::ColumnRuleColor(c)))
            .unwrap_or(PropertyParse::InvalidValue),
        "list-style" => parse_list_style_shorthand(val),
        "list-style-type" => parse_list_style_type(val)
            .map(|lt| PropertyParse::Supported(CssPropertyValue::ListStyleType(lt)))
            .unwrap_or(PropertyParse::InvalidValue),
        "list-style-position" => match val.trim().to_ascii_lowercase().as_str() {
            "outside" => PropertyParse::Supported(CssPropertyValue::ListStylePosition(
                ListStylePosition::Outside,
            )),
            "inside" => PropertyParse::Supported(CssPropertyValue::ListStylePosition(
                ListStylePosition::Inside,
            )),
            _ => PropertyParse::InvalidValue,
        },
        "text-decoration" => parse_text_decoration(val)
            .map(|td| PropertyParse::Supported(CssPropertyValue::TextDecoration(td)))
            .unwrap_or(PropertyParse::InvalidValue),
        "text-transform" => match val.trim().to_ascii_lowercase().as_str() {
            "none" => {
                PropertyParse::Supported(CssPropertyValue::TextTransform(TextTransform::None))
            }
            "uppercase" => {
                PropertyParse::Supported(CssPropertyValue::TextTransform(TextTransform::Uppercase))
            }
            "lowercase" => {
                PropertyParse::Supported(CssPropertyValue::TextTransform(TextTransform::Lowercase))
            }
            "capitalize" => {
                PropertyParse::Supported(CssPropertyValue::TextTransform(TextTransform::Capitalize))
            }
            _ => PropertyParse::InvalidValue,
        },
        "letter-spacing" => match val.trim().to_ascii_lowercase().as_str() {
            "normal" => PropertyParse::Supported(CssPropertyValue::LetterSpacing(0.0)),
            other => parse_signed_length_pt(other)
                .map(|pt| PropertyParse::Supported(CssPropertyValue::LetterSpacing(pt)))
                .unwrap_or(PropertyParse::InvalidValue),
        },
        "text-indent" => parse_length_spec(val)
            .map(|ls| PropertyParse::Supported(CssPropertyValue::TextIndent(ls)))
            .unwrap_or(PropertyParse::InvalidValue),
        "border-radius" => parse_border_radius(val)
            .map(|r| PropertyParse::Supported(CssPropertyValue::BorderRadius(r)))
            .unwrap_or(PropertyParse::InvalidValue),
        "opacity" => match val.trim().parse::<f32>() {
            Ok(v) if v.is_finite() => {
                PropertyParse::Supported(CssPropertyValue::Opacity(v.clamp(0.0, 1.0)))
            }
            _ => PropertyParse::InvalidValue,
        },
        "border-spacing" => parse_border_spacing(val)
            .map(|bs| PropertyParse::Supported(CssPropertyValue::BorderSpacing(bs)))
            .unwrap_or(PropertyParse::InvalidValue),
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
            "ltr" => PropertyParse::Supported(CssPropertyValue::Direction(TextDirection::Ltr)),
            "rtl" => PropertyParse::Supported(CssPropertyValue::Direction(TextDirection::Rtl)),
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
                "dashed" => {
                    style = Some(BorderStyle::Dashed);
                    continue;
                }
                "dotted" => {
                    style = Some(BorderStyle::Dotted);
                    continue;
                }
                "double" => {
                    style = Some(BorderStyle::Double);
                    continue;
                }
                "groove" | "ridge" | "inset" | "outset" => {
                    return PropertyParse::UnsupportedFeature(format!(
                        "border-style: {low} is not supported"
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
        "dashed" => Ok(BorderStyle::Dashed),
        "dotted" => Ok(BorderStyle::Dotted),
        "double" => Ok(BorderStyle::Double),
        other @ ("groove" | "ridge" | "inset" | "outset") => {
            Err(Ok(format!("border-style: {other} is not supported")))
        }
        _ => Err(Err(())),
    }
}

fn parse_columns_shorthand(val: &str) -> PropertyParse {
    let tokens: Vec<&str> = val.split_whitespace().collect();
    if tokens.is_empty() || tokens.len() > 2 {
        return PropertyParse::InvalidValue;
    }
    let mut count: Option<Option<usize>> = None;
    let mut width: Option<Option<f32>> = None;
    for tok in tokens {
        let low = tok.to_ascii_lowercase();
        if low == "auto" {
            if width.is_none() {
                width = Some(None);
            } else if count.is_none() {
                count = Some(None);
            } else {
                return PropertyParse::InvalidValue;
            }
            continue;
        }
        if count.is_none()
            && let Ok(n) = low.parse::<usize>()
            && n >= 1
        {
            count = Some(Some(n));
            continue;
        }
        if width.is_none()
            && let Some(pt) = parse_positive_length_pt(&low)
        {
            width = Some(Some(pt));
            continue;
        }
        return PropertyParse::InvalidValue;
    }
    PropertyParse::Supported(CssPropertyValue::Columns {
        count: count.flatten(),
        width: width.flatten(),
    })
}

fn parse_list_style_type(val: &str) -> Option<ListStyleType> {
    match val.trim().to_ascii_lowercase().as_str() {
        "disc" => Some(ListStyleType::Disc),
        "circle" => Some(ListStyleType::Circle),
        "square" => Some(ListStyleType::Square),
        "decimal" => Some(ListStyleType::Decimal),
        "lower-alpha" | "lower-latin" => Some(ListStyleType::LowerAlpha),
        "upper-alpha" | "upper-latin" => Some(ListStyleType::UpperAlpha),
        "lower-roman" => Some(ListStyleType::LowerRoman),
        "upper-roman" => Some(ListStyleType::UpperRoman),
        "none" => Some(ListStyleType::None),
        _ => None,
    }
}

fn parse_list_style_shorthand(val: &str) -> PropertyParse {
    let mut list_type = None;
    let mut position = None;
    for tok in val.split_whitespace() {
        let low = tok.to_ascii_lowercase();
        if list_type.is_none()
            && let Some(lt) = parse_list_style_type(&low)
        {
            list_type = Some(lt);
            continue;
        }
        if position.is_none() {
            match low.as_str() {
                "outside" => {
                    position = Some(ListStylePosition::Outside);
                    continue;
                }
                "inside" => {
                    position = Some(ListStylePosition::Inside);
                    continue;
                }
                _ => {}
            }
        }
        return PropertyParse::InvalidValue;
    }
    if list_type.is_none() && position.is_none() {
        PropertyParse::InvalidValue
    } else {
        PropertyParse::Supported(CssPropertyValue::ListStyle {
            list_type,
            position,
        })
    }
}

fn parse_text_decoration(val: &str) -> Option<TextDecoration> {
    let mut td = TextDecoration::NONE;
    let mut any = false;
    for tok in val.split_whitespace() {
        match tok.to_ascii_lowercase().as_str() {
            "none" => {
                td = TextDecoration::NONE;
                any = true;
            }
            "underline" => {
                td.underline = true;
                any = true;
            }
            "line-through" => {
                td.line_through = true;
                any = true;
            }
            _ => {}
        }
    }
    any.then_some(td)
}

fn parse_border_radius(val: &str) -> Option<f32> {
    let main = val.split('/').next()?.trim();
    let parts: Option<Vec<f32>> = main
        .split_whitespace()
        .map(parse_nonneg_length_pt)
        .collect();
    parts.and_then(|v| (!v.is_empty() && v.len() <= 4).then(|| v[0]))
}

fn parse_border_spacing(val: &str) -> Option<f32> {
    let parts: Option<Vec<f32>> = val.split_whitespace().map(parse_nonneg_length_pt).collect();
    parts.and_then(|v| (!v.is_empty() && v.len() <= 2).then(|| v[0]))
}

fn parse_signed_length_pt(s: &str) -> Option<f32> {
    let trimmed = s.trim();
    if let Some(rest) = trimmed.strip_prefix('-') {
        parse_nonneg_length_pt(rest).map(|v| -v)
    } else {
        parse_nonneg_length_pt(trimmed.strip_prefix('+').unwrap_or(trimmed))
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

fn facing_margins(body: &str) -> Option<(f32, f32)> {
    let mut left = None;
    let mut right = None;
    for decl in body.split(';').map(str::trim).filter(|d| !d.is_empty()) {
        let (name, value) = decl.split_once(':')?;
        let length = parse_nonneg_length_pt(&value.trim().to_ascii_lowercase())?;
        match name.trim().to_ascii_lowercase().as_str() {
            "margin-left" => left = Some(length),
            "margin-right" => right = Some(length),
            _ => return None,
        }
    }
    left.zip(right)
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
    let mut in_quote: Option<u8> = None;

    while i < bytes.len() {
        if let Some(q) = in_quote {
            if bytes[i] == b'\\' {
                let ch = input[i..].chars().next().unwrap();
                out.push(ch);
                i += ch.len_utf8();
                if i < bytes.len() {
                    let next_ch = input[i..].chars().next().unwrap();
                    out.push(next_ch);
                    i += next_ch.len_utf8();
                }
                continue;
            }
            if bytes[i] == q {
                in_quote = None;
            }
            let ch = input[i..].chars().next().unwrap();
            out.push(ch);
            i += ch.len_utf8();
            continue;
        }

        if bytes[i] == b'"' || bytes[i] == b'\'' {
            in_quote = Some(bytes[i]);
            out.push(bytes[i] as char);
            i += 1;
        } else if i + 1 < bytes.len() && bytes[i] == b'/' && bytes[i + 1] == b'*' {
            i += 2;
            let mut closed = false;
            while i < bytes.len() {
                if i + 1 < bytes.len() && bytes[i] == b'*' && bytes[i + 1] == b'/' {
                    i += 2;
                    closed = true;
                    break;
                }
                if bytes[i] == b'\n' {
                    out.push('\n');
                }
                i += 1;
            }
            if !closed {
                break;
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
