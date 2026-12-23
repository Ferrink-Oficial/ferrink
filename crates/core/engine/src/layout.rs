//! Stage 4: Whitespace normalization, NFC/NFD cluster handling, multi-font glyph fallback,
//! OpenType shaping (`harfrust`), UAX #14 line breaking, CSS box model, and table layout.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::Arc;
use std::time::Instant;

use unicode_linebreak::{BreakOpportunity, linebreaks};
use unicode_normalization::UnicodeNormalization;
use unicode_segmentation::UnicodeSegmentation;

use crate::assets::DecodedImage;
use crate::diagnostics::{
    CompatibilityMode, Diagnostic, DiagnosticKind, ErrorCode, PipelineStage, RenderError,
};
use crate::fonts::{FontCatalog, FontFaceData, FontId};
use crate::options::{PageOptions, RenderLimits};
use crate::styles::{
    BorderCollapse, BorderSide, BorderStyle, BoxSizing, BreakValue, Color, ComputedStyle,
    Dimension, Display, LengthOrPercent, ListStylePosition, ListStyleType, PageStyle,
    StyledDocument, StyledNode, TableLayout, TextAlign, TextDecoration, TextTransform,
    VerticalAlign, VerticalShift, WhiteSpace,
};
use crate::svg::{SvgPicture, SvgTree};

/// A single shaped glyph in Stage 4 IR.
#[derive(Debug, Clone, PartialEq)]
pub struct ShapedGlyph {
    pub glyph_id: u16,
    pub x_advance_pt: f32,
    pub y_advance_pt: f32,
    pub x_offset_pt: f32,
    pub y_offset_pt: f32,
    /// Canonical Unicode sequence represented by this glyph (used for `/ToUnicode`).
    pub unicode: String,
}

/// A contiguous shaped run sharing one font, size, color, and style.
#[derive(Debug, Clone, PartialEq)]
pub struct ShapedRun {
    pub font_id: FontId,
    pub font_size_pt: f32,
    pub color: Color,
    pub x_offset_pt: f32,
    pub width_pt: f32,
    pub glyphs: Vec<ShapedGlyph>,
    pub text: String,
    pub text_decoration: TextDecoration,
    pub vertical_shift: VerticalShift,
    pub opacity: f32,
    pub href: Option<String>,
    pub synthetic_oblique: bool,
}

/// A positioned inline-block subtree placed within a [`LayoutLine`].
#[derive(Debug, Clone, PartialEq)]
pub struct LayoutInlineBox {
    pub outer_width_pt: f32,
    pub outer_height_pt: f32,
    pub border_box_width_pt: f32,
    pub border_box_height_pt: f32,
    pub margin_top_pt: f32,
    pub margin_left_pt: f32,
    pub padding_top_pt: f32,
    pub padding_left_pt: f32,
    pub content_width_pt: f32,
    pub vertical_align: VerticalAlign,
    pub background_color: Option<Color>,
    pub borders: ResolvedBorders,
    pub border_radius_pt: f32,
    pub opacity: f32,
    pub blocks: Vec<LayoutBlock>,
}

/// A positioned `display: inline-block` box within a [`LayoutLine`].
#[derive(Debug, Clone, PartialEq)]
pub struct InlineBoxPlacement {
    pub x_offset_pt: f32,
    pub y_offset_pt: f32,
    pub inline_box: LayoutInlineBox,
}

/// A positioned inline image placed within a [`LayoutLine`].
#[derive(Debug, Clone, PartialEq)]
pub struct InlineImagePlacement {
    pub x_offset_pt: f32,
    pub y_offset_pt: f32,
    pub width_pt: f32,
    pub height_pt: f32,
    pub border_box_x_offset_pt: f32,
    pub border_box_y_offset_pt: f32,
    pub border_box_width_pt: f32,
    pub border_box_height_pt: f32,
    pub background_color: Option<Color>,
    pub borders: ResolvedBorders,
    pub border_radius_pt: f32,
    pub opacity: f32,
    pub image: Arc<DecodedImage>,
}

/// A positioned inline SVG placed within a [`LayoutLine`].
#[derive(Debug, Clone, PartialEq)]
pub struct InlineSvgPlacement {
    pub x_offset_pt: f32,
    pub y_offset_pt: f32,
    pub width_pt: f32,
    pub height_pt: f32,
    pub border_box_x_offset_pt: f32,
    pub border_box_y_offset_pt: f32,
    pub border_box_width_pt: f32,
    pub border_box_height_pt: f32,
    pub background_color: Option<Color>,
    pub borders: ResolvedBorders,
    pub border_radius_pt: f32,
    pub opacity: f32,
    pub picture: Arc<SvgPicture>,
}

/// A single laid-out line within a block or table cell.
#[derive(Debug, Clone, PartialEq)]
pub struct LayoutLine {
    pub runs: Vec<ShapedRun>,
    pub images: Vec<InlineImagePlacement>,
    pub svgs: Vec<InlineSvgPlacement>,
    pub inline_boxes: Vec<InlineBoxPlacement>,
    pub width_pt: f32,
    pub line_height_pt: f32,
    pub ascent_pt: f32,
    pub descent_pt: f32,
    pub text_align: TextAlign,
    pub is_last_line: bool,
    pub x_indent_pt: f32,
}

/// Resolved border edge geometry, style, and color.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct ResolvedBorderEdge {
    pub width_pt: f32,
    pub style: BorderStyle,
    pub color: Color,
}

/// Resolved four-sided borders for a box.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct ResolvedBorders {
    pub top: ResolvedBorderEdge,
    pub right: ResolvedBorderEdge,
    pub bottom: ResolvedBorderEdge,
    pub left: ResolvedBorderEdge,
}

/// A laid-out table cell.
#[derive(Debug, Clone, PartialEq)]
pub struct LayoutTableCell {
    pub col_index: usize,
    pub colspan: usize,
    pub rowspan: usize,
    pub col_width_pt: f32,
    pub spanned_height_pt: f32,
    pub content_width_pt: f32,
    pub padding_top_pt: f32,
    pub padding_right_pt: f32,
    pub padding_bottom_pt: f32,
    pub padding_left_pt: f32,
    pub border_top_pt: f32,
    pub border_right_pt: f32,
    pub border_bottom_pt: f32,
    pub border_left_pt: f32,
    pub background_color: Option<Color>,
    pub vertical_align: VerticalAlign,
    pub lines: Vec<LayoutLine>,
    pub anchor_ids: Vec<String>,
}

/// A laid-out table row.
#[derive(Debug, Clone, PartialEq)]
pub struct LayoutTableRow {
    pub height_pt: f32,
    pub is_header: bool,
    pub break_inside: BreakValue,
    pub break_before: BreakValue,
    pub break_after: BreakValue,
    pub background_color: Option<Color>,
    pub cells: Vec<LayoutTableCell>,
}

/// A resolved grid edge in a collapsed or separated table border model.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct TableBorderSegment {
    pub width_pt: f32,
    pub style: BorderStyle,
    pub color: Color,
}

/// A laid-out CSS table with fixed column widths and resolved row/border geometry.
#[derive(Debug, Clone, PartialEq)]
pub struct LayoutTable {
    pub width_pt: f32,
    pub col_widths_pt: Vec<f32>,
    pub border_collapse: BorderCollapse,
    pub border_spacing_pt: f32,
    pub rows: Vec<LayoutTableRow>,
    /// Horizontal borders: `(rows.len() + 1)` rows of `col_widths.len()` segments.
    pub h_borders: Vec<Vec<TableBorderSegment>>,
    /// Vertical borders: `rows.len()` rows of `(col_widths.len() + 1)` segments.
    pub v_borders: Vec<Vec<TableBorderSegment>>,
    /// Separate-model cell border rects (used when `border_collapse == Separate`).
    pub cell_borders: Vec<Vec<ResolvedBorders>>,
}

/// A laid-out CSS multi-column container.
#[derive(Debug, Clone, PartialEq)]
pub struct LayoutColumns {
    pub column_count: usize,
    pub column_gap_pt: f32,
    pub column_width_pt: f32,
    pub column_rule: ResolvedBorderEdge,
    pub blocks: Vec<LayoutBlock>,
}

/// A laid-out vertical block of lines, a table, or a multi-column container.
#[derive(Debug, Clone, PartialEq)]
pub struct LayoutBlock {
    pub grid_row: bool,
    /// Some for a flex column or grid, including a zero gutter.
    pub flex_gap_pt: Option<f32>,
    /// Paint translation only. Never included in flow measurements.
    pub relative_offset_pt: (f32, f32),
    pub fixed_position_pt: Option<(f32, f32)>,
    pub margin_top_pt: f32,
    pub margin_bottom_pt: f32,
    pub margin_left_pt: f32,
    pub available_width_pt: f32,
    pub padding_top_pt: f32,
    pub padding_right_pt: f32,
    pub padding_bottom_pt: f32,
    pub padding_left_pt: f32,
    pub box_width_pt: f32,
    pub box_height_pt: Option<f32>,
    pub background_color: Option<Color>,
    pub borders: ResolvedBorders,
    pub border_radius_pt: f32,
    pub opacity: f32,
    pub lines: Vec<LayoutLine>,
    pub children: Vec<LayoutBlock>,
    pub list_marker: Option<LayoutLine>,
    pub table: Option<LayoutTable>,
    pub columns: Option<LayoutColumns>,
    pub break_before: BreakValue,
    pub break_after: BreakValue,
    pub break_inside: BreakValue,
    pub orphans: usize,
    pub widows: usize,
    pub anchor_ids: Vec<String>,
    pub heading: Option<(u8, String)>,
}

/// Stage 4 intermediate representation snapshot.
#[derive(Debug, Clone, PartialEq)]
pub struct LayoutDocument {
    pub title: Option<String>,
    pub author: Option<String>,
    pub subject: Option<String>,
    pub keywords: Vec<String>,
    pub lang: Option<String>,
    pub page_width_pt: f32,
    pub page_height_pt: f32,
    pub content_left_pt: f32,
    pub content_right_pt: f32,
    pub content_top_pt: f32,
    pub content_bottom_pt: f32,
    pub page_style: PageStyle,
    pub blocks: Vec<LayoutBlock>,
    pub fixed_blocks: Vec<LayoutBlock>,
    pub total_glyphs: usize,
}

#[derive(Debug, Clone)]
enum InlineContent {
    Text(String),
    HardBreak,
    Image {
        image: Arc<DecodedImage>,
        attrs: BTreeMap<String, String>,
    },
    Svg {
        svg: Arc<SvgTree>,
        attrs: BTreeMap<String, String>,
    },
    InlineBox {
        children: Vec<StyledNode>,
    },
}

#[derive(Debug, Clone)]
struct InlinePiece {
    content: InlineContent,
    style: ComputedStyle,
    href: Option<String>,
}

#[derive(Debug, Clone)]
enum ReplacedContent {
    Image(Arc<DecodedImage>),
    Svg(Arc<SvgPicture>),
}

#[derive(Debug, Clone)]
struct ResolvedReplacedBox {
    content: ReplacedContent,
    content_width_pt: f32,
    content_height_pt: f32,
    margin_top_pt: f32,
    margin_right_pt: f32,
    margin_bottom_pt: f32,
    margin_left_pt: f32,
    pad_top_pt: f32,
    pad_right_pt: f32,
    pad_bottom_pt: f32,
    pad_left_pt: f32,
    borders: ResolvedBorders,
    background_color: Option<Color>,
    border_radius_pt: f32,
    opacity: f32,
    is_block: bool,
    vertical_align: VerticalAlign,
}

impl ResolvedReplacedBox {
    fn outer_width_pt(&self) -> f32 {
        self.margin_left_pt
            + self.borders.left.width_pt
            + self.pad_left_pt
            + self.content_width_pt
            + self.pad_right_pt
            + self.borders.right.width_pt
            + self.margin_right_pt
    }

    fn outer_height_pt(&self) -> f32 {
        self.margin_top_pt
            + self.borders.top.width_pt
            + self.pad_top_pt
            + self.content_height_pt
            + self.pad_bottom_pt
            + self.borders.bottom.width_pt
            + self.margin_bottom_pt
    }

    fn border_box_width_pt(&self) -> f32 {
        self.borders.left.width_pt
            + self.pad_left_pt
            + self.content_width_pt
            + self.pad_right_pt
            + self.borders.right.width_pt
    }

    fn border_box_height_pt(&self) -> f32 {
        self.borders.top.width_pt
            + self.pad_top_pt
            + self.content_height_pt
            + self.pad_bottom_pt
            + self.borders.bottom.width_pt
    }
}

#[derive(Debug, Clone)]
#[allow(clippy::large_enum_variant)]
enum RawItem {
    Block {
        style: ComputedStyle,
        extra_left_margin_pt: f32,
        extra_right_margin_pt: f32,
        inlines: Vec<InlinePiece>,
        outside_marker: Option<(String, ComputedStyle)>,
        anchor_ids: Vec<String>,
        heading: Option<(u8, String)>,
    },
    Table {
        style: ComputedStyle,
        extra_left_margin_pt: f32,
        extra_right_margin_pt: f32,
        node: RawTable,
        anchor_ids: Vec<String>,
    },
    Columns {
        style: ComputedStyle,
        extra_left_margin_pt: f32,
        extra_right_margin_pt: f32,
        items: Vec<RawItem>,
        anchor_ids: Vec<String>,
    },
    Container {
        style: ComputedStyle,
        extra_left_margin_pt: f32,
        extra_right_margin_pt: f32,
        items: Vec<RawItem>,
        outside_marker: Option<(String, ComputedStyle)>,
        anchor_ids: Vec<String>,
        heading: Option<(u8, String)>,
    },
}

impl RawItem {
    fn style_mut(&mut self) -> &mut ComputedStyle {
        match self {
            Self::Block { style, .. }
            | Self::Table { style, .. }
            | Self::Columns { style, .. }
            | Self::Container { style, .. } => style,
        }
    }

    fn anchor_ids_mut(&mut self) -> &mut Vec<String> {
        match self {
            Self::Block { anchor_ids, .. }
            | Self::Table { anchor_ids, .. }
            | Self::Columns { anchor_ids, .. }
            | Self::Container { anchor_ids, .. } => anchor_ids,
        }
    }
}

fn propagate_container_breaks(items: &mut [RawItem], container: &ComputedStyle) {
    if let Some(first) = items.first_mut() {
        let style = first.style_mut();
        if style.break_before == BreakValue::Auto || container.break_before == BreakValue::Page {
            style.break_before = container.break_before;
        }
        if container.margin_top_pt > 0.0
            && container.padding_top.as_pt_or_zero() == 0.0
            && container.border_top.effective_width_pt() == 0.0
            && style.margin_top_pt < container.margin_top_pt
        {
            style.margin_top = LengthOrPercent::Pt(container.margin_top_pt);
            style.margin_top_pt = container.margin_top_pt;
        }
    }
    let last_index = items.len().saturating_sub(1);
    for (index, item) in items.iter_mut().enumerate() {
        let style = item.style_mut();
        if index == last_index {
            if style.break_after == BreakValue::Auto || container.break_after == BreakValue::Page {
                style.break_after = container.break_after;
            }
            if container.margin_bottom_pt > 0.0
                && container.padding_bottom.as_pt_or_zero() == 0.0
                && container.border_bottom.effective_width_pt() == 0.0
                && style.margin_bottom_pt < container.margin_bottom_pt
            {
                style.margin_bottom = LengthOrPercent::Pt(container.margin_bottom_pt);
                style.margin_bottom_pt = container.margin_bottom_pt;
            }
        } else if container.break_inside == BreakValue::Avoid
            && style.break_after == BreakValue::Auto
        {
            style.break_after = BreakValue::Avoid;
        }
        if container.break_inside == BreakValue::Avoid {
            style.break_inside = BreakValue::Avoid;
        }
    }
}

#[derive(Debug, Clone)]
struct RawCaption {
    style: ComputedStyle,
    inlines: Vec<InlinePiece>,
}

#[derive(Debug, Clone)]
struct RawTable {
    cols: Vec<ComputedStyle>,
    rows: Vec<RawTableRow>,
    captions: Vec<RawCaption>,
}

#[derive(Debug, Clone)]
struct RawTableRow {
    style: ComputedStyle,
    group_style: Option<ComputedStyle>,
    section_id: usize,
    is_header: bool,
    cells: Vec<RawTableCell>,
}

#[derive(Debug, Clone)]
struct RawTableCell {
    style: ComputedStyle,
    colspan: usize,
    rowspan: usize,
    inlines: Vec<InlinePiece>,
    anchor_ids: Vec<String>,
}

#[derive(Debug, Clone)]
enum ResolvedUnitKind {
    Cluster { text: String, font_id: FontId },
    Replaced(ResolvedReplacedBox),
    InlineBox(LayoutInlineBox),
}

#[derive(Debug, Clone)]
struct ResolvedUnit {
    kind: ResolvedUnitKind,
    style: Arc<ComputedStyle>,
    href: Option<Arc<str>>,
}

impl ResolvedUnit {
    fn is_space(&self) -> bool {
        matches!(&self.kind, ResolvedUnitKind::Cluster { text, .. } if text == " ")
    }
}

/// Text work performed inside layout. Duration excludes page-margin text.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TextMetrics {
    pub elapsed: std::time::Duration,
    pub width_requests: usize,
    pub width_cache_hits: usize,
    pub width_shapes: usize,
}

const WIDTH_CACHE_ENTRIES: usize = 4096;
const WIDTH_CACHE_TEXT_BYTES: usize = 256;

pub(crate) struct TextWork<'a> {
    fonts: &'a FontCatalog,
    widths: HashMap<(FontId, u32), HashMap<String, f32>>,
    entries: usize,
    use_cache: bool,
    profile: bool,
    glyphs: usize,
    cancel: Option<crate::options::CancelToken>,
    pub(crate) metrics: TextMetrics,
}

impl<'a> TextWork<'a> {
    pub(crate) fn new(fonts: &'a FontCatalog, use_cache: bool, profile: bool) -> Self {
        Self {
            fonts,
            widths: HashMap::new(),
            entries: 0,
            use_cache,
            profile,
            glyphs: 0,
            cancel: None,
            metrics: TextMetrics::default(),
        }
    }

    pub(crate) fn with_cancel(mut self, cancel: crate::options::CancelToken) -> Self {
        self.cancel = Some(cancel);
        self
    }

    fn check_cancel(&self, stage: PipelineStage) -> Result<(), RenderError> {
        if let Some(token) = &self.cancel {
            token.check(stage)?;
        }
        Ok(())
    }

    fn width(
        &mut self,
        font: FontId,
        font_size_pt: f32,
        letter_spacing_pt: f32,
        text: String,
    ) -> f32 {
        self.metrics.width_requests += 1;
        let key = (font, font_size_pt.to_bits());
        let cacheable =
            self.use_cache && letter_spacing_pt == 0.0 && text.len() <= WIDTH_CACHE_TEXT_BYTES;
        if cacheable && let Some(width) = self.widths.get(&key).and_then(|values| values.get(&text))
        {
            self.metrics.width_cache_hits += 1;
            return *width;
        }
        self.metrics.width_shapes += 1;
        // Width depends on the resolved font, exact text and font size. Style
        // fields such as color never enter the shaping buffer.
        let mut width = self
            .fonts
            .get(font)
            .and_then(|face| {
                let scale = font_size_pt / f32::from(face.units_per_em);
                let buffer = shape_buffer(face, &text, crate::bidi::contains_rtl(&text))?;
                Some(
                    buffer
                        .glyph_positions()
                        .iter()
                        .map(|glyph| glyph.x_advance as f32 * scale)
                        .sum::<f32>(),
                )
            })
            .unwrap_or(0.0);
        if letter_spacing_pt != 0.0 {
            let clusters = text.graphemes(true).count();
            width += letter_spacing_pt * (clusters as f32);
        }
        if cacheable && self.entries < WIDTH_CACHE_ENTRIES {
            self.widths.entry(key).or_default().insert(text, width);
            self.entries += 1;
        }
        width
    }
}

/// Lays out a [`StyledDocument`] using pinned font metrics, OpenType shaping, box model,
/// and table layout.
pub fn layout_document(
    styled: &StyledDocument,
    page: &PageOptions,
    fonts: &FontCatalog,
    mode: CompatibilityMode,
    limits: &RenderLimits,
    diagnostics: &mut Vec<Diagnostic>,
) -> Result<LayoutDocument, RenderError> {
    layout_with_text_work(
        styled,
        page,
        mode,
        limits,
        diagnostics,
        &mut TextWork::new(fonts, true, false),
    )
}

pub(crate) fn layout_with_text_work(
    styled: &StyledDocument,
    page: &PageOptions,
    mode: CompatibilityMode,
    limits: &RenderLimits,
    diagnostics: &mut Vec<Diagnostic>,
    text: &mut TextWork<'_>,
) -> Result<LayoutDocument, RenderError> {
    let eff_size = styled.page_style.size.unwrap_or(page.size);
    let eff_margins = styled.page_style.margins.unwrap_or(page.margins);

    let mut raw_items = Vec::new();
    let default_style = ComputedStyle::root_default(page);
    collect_blocks(
        &styled.nodes,
        &default_style,
        0.0,
        0.0,
        None,
        None,
        &mut raw_items,
    );

    let base_avail_width = (eff_size.width_pt - eff_margins.left - eff_margins.right).max(1.0);
    let layout_blocks =
        layout_raw_items(raw_items, base_avail_width, mode, limits, diagnostics, text)?;
    let mut fixed_blocks = Vec::new();
    let blocks = if layout_blocks.iter().any(|b| b.fixed_position_pt.is_some()) {
        let mut blocks = Vec::new();
        for mut block in layout_blocks {
            if let Some((left, top)) = block.fixed_position_pt {
                // A line with no shaped glyphs cannot paint and must not be repeated.
                if block
                    .lines
                    .iter()
                    .all(|line| line.runs.iter().all(|run| run.glyphs.is_empty()))
                {
                    continue;
                }
                let fits = block.lines.len() == 1
                    && left + block.lines[0].width_pt <= base_avail_width
                    && top + block.lines[0].line_height_pt
                        <= eff_size.height_pt - eff_margins.top - eff_margins.bottom;
                if !fits {
                    let diagnostic = Diagnostic::new(
                        DiagnosticKind::Unsupported,
                        "unsupported-css-value",
                        PipelineStage::Layout,
                        "position",
                        "fixed text must fit on one line inside the page content area",
                    )
                    .with_affects_layout(true);
                    diagnostics.push(diagnostic);
                    if mode == CompatibilityMode::Strict {
                        return Err(RenderError::new(
                            ErrorCode::UnsupportedFeature,
                            PipelineStage::Layout,
                            "fixed text must fit on one line inside the page content area",
                            diagnostics.clone(),
                        ));
                    }
                    block.fixed_position_pt = None;
                    blocks.push(block);
                } else {
                    fixed_blocks.push(block);
                }
            } else {
                blocks.push(block);
            }
        }

        blocks
    } else {
        layout_blocks
    };
    Ok(LayoutDocument {
        title: styled.title.clone(),
        author: styled.author.clone(),
        subject: styled.subject.clone(),
        keywords: styled.keywords.clone(),
        lang: styled.lang.clone(),
        page_width_pt: eff_size.width_pt,
        page_height_pt: eff_size.height_pt,
        content_left_pt: eff_margins.left,
        content_right_pt: eff_margins.right,
        content_top_pt: eff_margins.top,
        content_bottom_pt: eff_margins.bottom,
        page_style: styled.page_style.clone(),
        blocks,
        fixed_blocks,
        total_glyphs: text.glyphs,
    })
}

#[allow(clippy::too_many_arguments)]
fn layout_raw_items(
    raw_items: Vec<RawItem>,
    base_avail_width: f32,
    mode: CompatibilityMode,
    limits: &RenderLimits,
    diagnostics: &mut Vec<Diagnostic>,
    text: &mut TextWork<'_>,
) -> Result<Vec<LayoutBlock>, RenderError> {
    let mut layout_blocks = Vec::new();

    for item in raw_items {
        match item {
            RawItem::Block {
                style,
                extra_left_margin_pt,
                extra_right_margin_pt,
                inlines,
                outside_marker,
                anchor_ids,
                heading,
            } => {
                if style.display == Display::None {
                    continue;
                }
                let margin_top = style.margin_top.resolve(base_avail_width);
                let margin_bottom = style.margin_bottom.resolve(base_avail_width);
                let margin_left = style.margin_left.resolve(base_avail_width);
                let margin_right = style.margin_right.resolve(base_avail_width);
                let total_left = extra_left_margin_pt + margin_left;
                let total_right = extra_right_margin_pt + margin_right;
                let containing_w = (base_avail_width - total_left - total_right).max(1.0);

                let pad_top = style.padding_top.resolve(containing_w);
                let pad_right = style.padding_right.resolve(containing_w);
                let pad_bottom = style.padding_bottom.resolve(containing_w);
                let pad_left = style.padding_left.resolve(containing_w);
                let borders = resolve_box_borders(&style);

                let content_width = resolve_block_content_width(
                    &style,
                    containing_w,
                    pad_left + pad_right,
                    borders.left.width_pt + borders.right.width_pt,
                );
                let border_box_width = content_width
                    + pad_left
                    + pad_right
                    + borders.left.width_pt
                    + borders.right.width_pt;
                let explicit_height = resolve_explicit_box_height(
                    &style,
                    pad_top + pad_bottom,
                    borders.top.width_pt + borders.bottom.width_pt,
                );

                let lines = layout_block_inlines(
                    &inlines,
                    &style,
                    content_width,
                    mode,
                    limits,
                    diagnostics,
                    text,
                )?;
                let list_marker = if let Some((marker_text, marker_style)) = outside_marker {
                    Some(shape_margin_box_line(
                        &marker_text,
                        &marker_style,
                        text.fonts,
                        mode,
                        limits,
                        diagnostics,
                    )?)
                } else {
                    None
                };
                let has_box_chrome = style.background_color.is_some()
                    || borders.top.width_pt > 0.0
                    || borders.right.width_pt > 0.0
                    || borders.bottom.width_pt > 0.0
                    || borders.left.width_pt > 0.0
                    || explicit_height.is_some()
                    || list_marker.is_some()
                    || !anchor_ids.is_empty();
                if !lines.is_empty() || has_box_chrome {
                    layout_blocks.push(LayoutBlock {
                        grid_row: false,
                        flex_gap_pt: None,
                        fixed_position_pt: if style.fixed {
                            style.insets_pt[3].zip(style.insets_pt[0])
                        } else {
                            None
                        },
                        relative_offset_pt: if style.relative {
                            let [top, right, bottom, left] = style.insets_pt;
                            let dx = match (left, right) {
                                (Some(_), Some(r))
                                    if style.containing_direction
                                        == crate::styles::TextDirection::Rtl =>
                                {
                                    -r
                                }
                                (Some(l), _) => l,
                                (_, r) => -r.unwrap_or_default(),
                            };
                            (dx, top.unwrap_or_else(|| -bottom.unwrap_or_default()))
                        } else {
                            (0.0, 0.0)
                        },
                        margin_top_pt: margin_top,
                        margin_bottom_pt: margin_bottom,
                        margin_left_pt: total_left,
                        available_width_pt: content_width,
                        padding_top_pt: pad_top,
                        padding_right_pt: pad_right,
                        padding_bottom_pt: pad_bottom,
                        padding_left_pt: pad_left,
                        box_width_pt: border_box_width,
                        box_height_pt: explicit_height,
                        background_color: style.background_color,
                        borders,
                        border_radius_pt: style.border_radius_pt,
                        opacity: style.opacity,
                        lines,
                        children: Vec::new(),
                        list_marker,
                        table: None,
                        columns: None,
                        break_before: style.break_before,
                        break_after: style.break_after,
                        break_inside: style.break_inside,
                        orphans: style.orphans,
                        widows: style.widows,
                        anchor_ids,
                        heading,
                    });
                }
            }
            RawItem::Table {
                style,
                extra_left_margin_pt,
                extra_right_margin_pt,
                node,
                mut anchor_ids,
            } => {
                if style.display == Display::None {
                    continue;
                }
                let margin_top = style.margin_top.resolve(base_avail_width);
                let margin_bottom = style.margin_bottom.resolve(base_avail_width);
                let margin_left = style.margin_left.resolve(base_avail_width);
                let margin_right = style.margin_right.resolve(base_avail_width);
                let total_left = extra_left_margin_pt + margin_left;
                let total_right = extra_right_margin_pt + margin_right;
                let containing_w = (base_avail_width - total_left - total_right).max(1.0);

                for cap in &node.captions {
                    let cap_mt = cap.style.margin_top.resolve(containing_w);
                    let cap_mb = cap.style.margin_bottom.resolve(containing_w);
                    let cap_pt = cap.style.padding_top.resolve(containing_w);
                    let cap_pr = cap.style.padding_right.resolve(containing_w);
                    let cap_pb = cap.style.padding_bottom.resolve(containing_w);
                    let cap_pl = cap.style.padding_left.resolve(containing_w);
                    let cap_borders = resolve_box_borders(&cap.style);
                    let cap_cw = resolve_block_content_width(
                        &cap.style,
                        containing_w,
                        cap_pl + cap_pr,
                        cap_borders.left.width_pt + cap_borders.right.width_pt,
                    );
                    let cap_lines = layout_block_inlines(
                        &cap.inlines,
                        &cap.style,
                        cap_cw,
                        mode,
                        limits,
                        diagnostics,
                        text,
                    )?;
                    if !cap_lines.is_empty() {
                        layout_blocks.push(LayoutBlock {
                            grid_row: false,
                            flex_gap_pt: None,
                            relative_offset_pt: (0.0, 0.0),
                            fixed_position_pt: None,
                            margin_top_pt: cap_mt,
                            margin_bottom_pt: cap_mb,
                            margin_left_pt: total_left
                                + cap.style.margin_left.resolve(containing_w),
                            available_width_pt: cap_cw,
                            padding_top_pt: cap_pt,
                            padding_right_pt: cap_pr,
                            padding_bottom_pt: cap_pb,
                            padding_left_pt: cap_pl,
                            box_width_pt: cap_cw
                                + cap_pl
                                + cap_pr
                                + cap_borders.left.width_pt
                                + cap_borders.right.width_pt,
                            box_height_pt: None,
                            background_color: cap.style.background_color,
                            borders: cap_borders,
                            border_radius_pt: cap.style.border_radius_pt,
                            opacity: cap.style.opacity,
                            lines: cap_lines,
                            children: Vec::new(),
                            list_marker: None,
                            table: None,
                            columns: None,
                            break_before: style.break_before,
                            break_after: BreakValue::Avoid,
                            break_inside: BreakValue::Avoid,
                            orphans: cap.style.orphans,
                            widows: cap.style.widows,
                            anchor_ids: Vec::new(),
                            heading: None,
                        });
                    }
                }

                let table =
                    layout_table(&node, &style, containing_w, mode, limits, diagnostics, text)?;
                let cap_present = !node.captions.is_empty();
                layout_blocks.push(LayoutBlock {
                    grid_row: false,
                    flex_gap_pt: None,
                    relative_offset_pt: (0.0, 0.0),
                    fixed_position_pt: None,
                    margin_top_pt: margin_top,
                    margin_bottom_pt: margin_bottom,
                    margin_left_pt: total_left,
                    available_width_pt: table.width_pt,
                    padding_top_pt: 0.0,
                    padding_right_pt: 0.0,
                    padding_bottom_pt: 0.0,
                    padding_left_pt: 0.0,
                    box_width_pt: table.width_pt,
                    box_height_pt: None,
                    background_color: style.background_color,
                    borders: ResolvedBorders::default(),
                    border_radius_pt: style.border_radius_pt,
                    opacity: style.opacity,
                    lines: Vec::new(),
                    children: Vec::new(),
                    list_marker: None,
                    table: Some(table),
                    columns: None,
                    break_before: if cap_present {
                        BreakValue::Avoid
                    } else {
                        style.break_before
                    },
                    break_after: style.break_after,
                    break_inside: style.break_inside,
                    orphans: style.orphans,
                    widows: style.widows,
                    anchor_ids: std::mem::take(&mut anchor_ids),
                    heading: None,
                });
            }
            RawItem::Columns {
                style,
                extra_left_margin_pt,
                extra_right_margin_pt,
                items,
                anchor_ids,
            } => {
                if style.display == Display::None {
                    continue;
                }
                let margin_top = style.margin_top.resolve(base_avail_width);
                let margin_bottom = style.margin_bottom.resolve(base_avail_width);
                let margin_left = style.margin_left.resolve(base_avail_width);
                let margin_right = style.margin_right.resolve(base_avail_width);
                let total_left = extra_left_margin_pt + margin_left;
                let total_right = extra_right_margin_pt + margin_right;
                let containing_w = (base_avail_width - total_left - total_right).max(1.0);
                let pad_top = style.padding_top.resolve(containing_w);
                let pad_right = style.padding_right.resolve(containing_w);
                let pad_bottom = style.padding_bottom.resolve(containing_w);
                let pad_left = style.padding_left.resolve(containing_w);
                let borders = resolve_box_borders(&style);
                let content_width = resolve_block_content_width(
                    &style,
                    containing_w,
                    pad_left + pad_right,
                    borders.left.width_pt + borders.right.width_pt,
                );
                let gap = style.column_gap_pt.unwrap_or(style.font_size_pt).max(0.0);
                let col_count = match (style.column_count, style.column_width_pt) {
                    (Some(n), Some(w)) => {
                        let max_fit = (((content_width + gap) / (w + gap)).floor() as usize).max(1);
                        n.min(max_fit).max(1)
                    }
                    (Some(n), None) => n.max(1),
                    (None, Some(w)) => {
                        (((content_width + gap) / (w + gap)).floor() as usize).max(1)
                    }
                    (None, None) => 1,
                };
                let col_width = ((content_width - gap * ((col_count.saturating_sub(1)) as f32))
                    / (col_count as f32))
                    .max(1.0);
                let col_blocks =
                    layout_raw_items(items, col_width, mode, limits, diagnostics, text)?;
                let column_rule = ResolvedBorderEdge {
                    width_pt: style.column_rule.effective_width_pt(),
                    style: style.column_rule.style,
                    color: style.column_rule.effective_color(style.color),
                };
                layout_blocks.push(LayoutBlock {
                    grid_row: false,
                    flex_gap_pt: None,
                    relative_offset_pt: (0.0, 0.0),
                    fixed_position_pt: None,
                    margin_top_pt: margin_top,
                    margin_bottom_pt: margin_bottom,
                    margin_left_pt: total_left,
                    available_width_pt: content_width,
                    padding_top_pt: pad_top,
                    padding_right_pt: pad_right,
                    padding_bottom_pt: pad_bottom,
                    padding_left_pt: pad_left,
                    box_width_pt: content_width
                        + pad_left
                        + pad_right
                        + borders.left.width_pt
                        + borders.right.width_pt,
                    box_height_pt: None,
                    background_color: style.background_color,
                    borders,
                    border_radius_pt: style.border_radius_pt,
                    opacity: style.opacity,
                    lines: Vec::new(),
                    children: Vec::new(),
                    list_marker: None,
                    table: None,
                    columns: Some(LayoutColumns {
                        column_count: col_count,
                        column_gap_pt: gap,
                        column_width_pt: col_width,
                        column_rule,
                        blocks: col_blocks,
                    }),
                    break_before: style.break_before,
                    break_after: style.break_after,
                    break_inside: style.break_inside,
                    orphans: style.orphans,
                    widows: style.widows,
                    anchor_ids,
                    heading: None,
                });
            }
            RawItem::Container {
                style,
                extra_left_margin_pt,
                extra_right_margin_pt,
                items,
                outside_marker,
                anchor_ids,
                heading,
            } => {
                if style.display == Display::None {
                    continue;
                }
                let margin_top = style.margin_top.resolve(base_avail_width);
                let margin_bottom = style.margin_bottom.resolve(base_avail_width);
                let margin_left = style.margin_left.resolve(base_avail_width);
                let margin_right = style.margin_right.resolve(base_avail_width);
                let total_left = extra_left_margin_pt + margin_left;
                let total_right = extra_right_margin_pt + margin_right;
                let containing_w = (base_avail_width - total_left - total_right).max(1.0);

                let pad_top = style.padding_top.resolve(containing_w);
                let pad_right = style.padding_right.resolve(containing_w);
                let pad_bottom = style.padding_bottom.resolve(containing_w);
                let pad_left = style.padding_left.resolve(containing_w);
                let borders = resolve_box_borders(&style);
                let content_width = resolve_block_content_width(
                    &style,
                    containing_w,
                    pad_left + pad_right,
                    borders.left.width_pt + borders.right.width_pt,
                );
                let border_box_width = content_width
                    + pad_left
                    + pad_right
                    + borders.left.width_pt
                    + borders.right.width_pt;
                let explicit_height = resolve_explicit_box_height(
                    &style,
                    pad_top + pad_bottom,
                    borders.top.width_pt + borders.bottom.width_pt,
                );
                let list_marker = if let Some((marker_text, marker_style)) = outside_marker {
                    Some(shape_margin_box_line(
                        &marker_text,
                        &marker_style,
                        text.fonts,
                        mode,
                        limits,
                        diagnostics,
                    )?)
                } else {
                    None
                };
                let children = if style.flex_row {
                    let rights: Vec<_> = items
                        .iter()
                        .filter_map(|item| match item {
                            RawItem::Block { style, .. } => {
                                Some(style.margin_right.resolve(content_width))
                            }
                            _ => None,
                        })
                        .collect();
                    let cells =
                        layout_raw_items(items, content_width, mode, limits, diagnostics, text)?;
                    flex_rows(cells, rights, &style, content_width, diagnostics)?
                } else if style.grid {
                    let gap = style.column_gap_pt.unwrap_or_default();
                    let track = (content_width - gap * (style.grid_tracks - 1) as f32)
                        / style.grid_tracks as f32;
                    if !track.is_finite() || track <= 0. {
                        return Err(RenderError::new(
                            ErrorCode::UnsupportedFeature,
                            PipelineStage::Layout,
                            "Grid gaps leave no track width",
                            diagnostics.clone(),
                        ));
                    }
                    let cells = layout_raw_items(items, track, mode, limits, diagnostics, text)?;
                    if cells.iter().any(|cell| {
                        cell.margin_left_pt + cell.box_width_pt > track + 1e-4
                            || cell.lines.iter().any(|line| {
                                line.width_pt + line.x_indent_pt > cell.available_width_pt + 1e-4
                            })
                    }) {
                        return Err(RenderError::new(
                            ErrorCode::UnsupportedFeature,
                            PipelineStage::Layout,
                            "Grid item overflows its equal track",
                            diagnostics.clone(),
                        ));
                    }
                    grid_rows(cells, &style, content_width, track + gap)
                } else {
                    layout_raw_items(items, content_width, mode, limits, diagnostics, text)?
                };
                if !children.is_empty()
                    || element_has_box_chrome(&style)
                    || list_marker.is_some()
                    || !anchor_ids.is_empty()
                {
                    layout_blocks.push(LayoutBlock {
                        grid_row: false,
                        flex_gap_pt: (style.flex_column || style.flex_row || style.grid)
                            .then_some(style.row_gap_pt),
                        relative_offset_pt: (0.0, 0.0),
                        fixed_position_pt: None,
                        margin_top_pt: margin_top,
                        margin_bottom_pt: margin_bottom,
                        margin_left_pt: total_left,
                        available_width_pt: content_width,
                        padding_top_pt: pad_top,
                        padding_right_pt: pad_right,
                        padding_bottom_pt: pad_bottom,
                        padding_left_pt: pad_left,
                        box_width_pt: border_box_width,
                        box_height_pt: explicit_height,
                        background_color: style.background_color,
                        borders,
                        border_radius_pt: style.border_radius_pt,
                        opacity: style.opacity,
                        lines: Vec::new(),
                        children,
                        list_marker,
                        table: None,
                        columns: None,
                        break_before: style.break_before,
                        break_after: style.break_after,
                        break_inside: style.break_inside,
                        orphans: style.orphans,
                        widows: style.widows,
                        anchor_ids,
                        heading,
                    });
                }
            }
        }
    }

    Ok(layout_blocks)
}

// Keep source order for navigation and glyph accounting. Only the inline offset
// depends on direction, including for a partially filled last row.
fn grid_rows(
    cells: Vec<LayoutBlock>,
    style: &ComputedStyle,
    width: f32,
    stride: f32,
) -> Vec<LayoutBlock> {
    let mut rows = Vec::new();
    let mut cells = cells.into_iter();
    while cells.len() > 0 {
        let mut children: Vec<_> = cells.by_ref().take(style.grid_tracks).collect();
        for (i, c) in children.iter_mut().enumerate() {
            let col = if style.direction == crate::styles::TextDirection::Rtl {
                style.grid_tracks - 1 - i
            } else {
                i
            };
            c.margin_left_pt += col as f32 * stride;
        }
        rows.push(horizontal_row(children, width));
    }
    rows
}

fn flex_rows(
    cells: Vec<LayoutBlock>,
    rights: Vec<f32>,
    style: &ComputedStyle,
    width: f32,
    diagnostics: &[Diagnostic],
) -> Result<Vec<LayoutBlock>, RenderError> {
    let error = || {
        RenderError::new(
            ErrorCode::UnsupportedFeature,
            PipelineStage::Layout,
            "Flex rows require fixed items that fit without shrinking or overflow",
            diagnostics.to_vec(),
        )
    };
    if cells.len() != rights.len() {
        return Err(error());
    }
    let mut rows = Vec::new();
    let mut line = Vec::new();
    let mut used = 0.;
    let gap = style.column_gap_pt.unwrap_or_default();
    for (mut cell, right) in cells.into_iter().zip(rights) {
        let outer = cell.margin_left_pt + cell.box_width_pt + right;
        if outer > width + 1e-4
            || cell
                .lines
                .iter()
                .any(|l| l.width_pt + l.x_indent_pt > cell.available_width_pt + 1e-4)
        {
            return Err(error());
        }
        if !line.is_empty() {
            if used + gap + outer > width + 1e-4 {
                if !style.flex_wrap {
                    return Err(error());
                }
                rows.push(horizontal_row(std::mem::take(&mut line), width));
                used = 0.;
            } else {
                used += gap;
            }
        }
        cell.margin_left_pt += if style.direction == crate::styles::TextDirection::Rtl {
            width - used - outer
        } else {
            used
        };
        used += outer;
        line.push(cell);
    }
    if !line.is_empty() {
        rows.push(horizontal_row(line, width));
    }
    Ok(rows)
}

fn horizontal_row(children: Vec<LayoutBlock>, width: f32) -> LayoutBlock {
    fn boundary(values: impl Iterator<Item = BreakValue>) -> BreakValue {
        values
            .max_by_key(|b| match b {
                BreakValue::Auto => 0,
                BreakValue::Avoid => 1,
                BreakValue::Page => 2,
            })
            .unwrap_or_default()
    }
    LayoutBlock {
        grid_row: true,
        flex_gap_pt: None,
        relative_offset_pt: (0., 0.),
        fixed_position_pt: None,
        margin_top_pt: 0.,
        margin_bottom_pt: 0.,
        margin_left_pt: 0.,
        available_width_pt: width,
        padding_top_pt: 0.,
        padding_right_pt: 0.,
        padding_bottom_pt: 0.,
        padding_left_pt: 0.,
        box_width_pt: width,
        box_height_pt: None,
        background_color: None,
        borders: ResolvedBorders::default(),
        border_radius_pt: 0.,
        opacity: 1.,
        lines: Vec::new(),
        list_marker: None,
        table: None,
        columns: None,
        break_before: boundary(children.iter().map(|c| c.break_before)),
        break_after: boundary(children.iter().map(|c| c.break_after)),
        break_inside: BreakValue::Avoid,
        orphans: 1,
        widows: 1,
        anchor_ids: Vec::new(),
        heading: None,
        children,
    }
}

/// Shapes a single pre-resolved text string using a [`ComputedStyle`], used for `@page` margin boxes.
pub fn shape_margin_box_line(
    text: &str,
    style: &ComputedStyle,
    fonts: &FontCatalog,
    mode: CompatibilityMode,
    limits: &RenderLimits,
    diagnostics: &mut Vec<Diagnostic>,
) -> Result<LayoutLine, RenderError> {
    let pieces = [InlinePiece {
        content: InlineContent::Text(text.to_string()),
        style: style.clone(),
        href: None,
    }];
    let mut work = TextWork::new(fonts, true, false);
    let resolved = resolve_units_and_fonts(&pieces, 0.0, mode, limits, diagnostics, &mut work)?;
    let bidi = ParagraphLayout::new(&resolved, style);
    let line = build_shaped_line(&resolved, fonts, true, 0.0, &bidi, 0, None);
    let glyph_count: usize = line.runs.iter().map(|r| r.glyphs.len()).sum();
    check_glyph_limit(glyph_count, limits, diagnostics)?;
    Ok(line)
}

fn resolve_box_borders(style: &ComputedStyle) -> ResolvedBorders {
    ResolvedBorders {
        top: ResolvedBorderEdge {
            width_pt: style.border_top.effective_width_pt(),
            style: style.border_top.style,
            color: style.border_top.effective_color(style.color),
        },
        right: ResolvedBorderEdge {
            width_pt: style.border_right.effective_width_pt(),
            style: style.border_right.style,
            color: style.border_right.effective_color(style.color),
        },
        bottom: ResolvedBorderEdge {
            width_pt: style.border_bottom.effective_width_pt(),
            style: style.border_bottom.style,
            color: style.border_bottom.effective_color(style.color),
        },
        left: ResolvedBorderEdge {
            width_pt: style.border_left.effective_width_pt(),
            style: style.border_left.style,
            color: style.border_left.effective_color(style.color),
        },
    }
}

fn resolve_block_content_width(
    style: &ComputedStyle,
    containing_width_pt: f32,
    horiz_pad_pt: f32,
    horiz_border_pt: f32,
) -> f32 {
    match style.width.resolve(containing_width_pt) {
        None => (containing_width_pt - horiz_pad_pt - horiz_border_pt).max(1.0),
        Some(w) => match style.box_sizing {
            BoxSizing::ContentBox => w.max(1.0),
            BoxSizing::BorderBox => (w - horiz_pad_pt - horiz_border_pt).max(1.0),
        },
    }
}

fn resolve_explicit_box_height(
    style: &ComputedStyle,
    vert_pad_pt: f32,
    vert_border_pt: f32,
) -> Option<f32> {
    match style.height {
        Dimension::Auto | Dimension::Percent(_) => None,
        Dimension::Pt(h) => {
            let total = match style.box_sizing {
                BoxSizing::ContentBox => h + vert_pad_pt + vert_border_pt,
                BoxSizing::BorderBox => h.max(vert_pad_pt + vert_border_pt),
            };
            Some(total.max(0.0))
        }
    }
}

fn has_inline_content(inlines: &[InlinePiece]) -> bool {
    inlines.iter().any(|piece| match &piece.content {
        InlineContent::HardBreak
        | InlineContent::Image { .. }
        | InlineContent::Svg { .. }
        | InlineContent::InlineBox { .. } => true,
        InlineContent::Text(text) => {
            !text.is_empty()
                && (matches!(
                    piece.style.white_space,
                    WhiteSpace::Pre | WhiteSpace::PreWrap
                ) || !text.chars().all(is_collapsible_ws))
        }
    })
}

fn anonymous_wrapper_style(block_style: &ComputedStyle) -> ComputedStyle {
    ComputedStyle {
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
        break_before: BreakValue::Auto,
        break_after: BreakValue::Auto,
        break_inside: BreakValue::Auto,
        ..block_style.clone()
    }
}

fn block_replaced_wrapper_style(img_style: &ComputedStyle) -> ComputedStyle {
    ComputedStyle {
        display: Display::Block,
        box_sizing: BoxSizing::ContentBox,
        width: Dimension::Auto,
        height: Dimension::Auto,
        min_width: Dimension::Auto,
        max_width: Dimension::Auto,
        min_height: Dimension::Auto,
        max_height: Dimension::Auto,
        padding_top: LengthOrPercent::Pt(0.0),
        padding_right: LengthOrPercent::Pt(0.0),
        padding_bottom: LengthOrPercent::Pt(0.0),
        padding_left: LengthOrPercent::Pt(0.0),
        background_color: None,
        border_top: BorderSide::NONE,
        border_right: BorderSide::NONE,
        border_bottom: BorderSide::NONE,
        border_left: BorderSide::NONE,
        ..img_style.clone()
    }
}

fn replaced_inner_style(img_style: &ComputedStyle) -> ComputedStyle {
    ComputedStyle {
        margin_top_pt: 0.0,
        margin_right_pt: 0.0,
        margin_bottom_pt: 0.0,
        margin_left_pt: 0.0,
        margin_top: LengthOrPercent::Pt(0.0),
        margin_right: LengthOrPercent::Pt(0.0),
        margin_bottom: LengthOrPercent::Pt(0.0),
        margin_left: LengthOrPercent::Pt(0.0),
        ..img_style.clone()
    }
}

fn replaced_inline_piece(
    image: Option<&Arc<DecodedImage>>,
    svg: Option<&Arc<SvgTree>>,
    attrs: &BTreeMap<String, String>,
    style: &ComputedStyle,
    href: Option<&str>,
) -> Option<InlinePiece> {
    let inner_style = if style.display.is_block_like() {
        replaced_inner_style(style)
    } else {
        style.clone()
    };
    if let Some(svg_tree) = svg {
        Some(InlinePiece {
            content: InlineContent::Svg {
                svg: svg_tree.clone(),
                attrs: attrs.clone(),
            },
            style: inner_style,
            href: href.map(str::to_string),
        })
    } else if let Some(img) = image {
        Some(InlinePiece {
            content: InlineContent::Image {
                image: img.clone(),
                attrs: attrs.clone(),
            },
            style: inner_style,
            href: href.map(str::to_string),
        })
    } else {
        attrs
            .get("alt")
            .filter(|s| !s.is_empty())
            .map(|alt| InlinePiece {
                content: InlineContent::Text(alt.clone()),
                style: style.clone(),
                href: href.map(str::to_string),
            })
    }
}

#[derive(Debug, Clone, Copy)]
struct ListCounterState {
    ordered: bool,
    next_val: i32,
    step: i32,
}

impl ListCounterState {
    fn from_container(
        tag: &str,
        attrs: &BTreeMap<String, String>,
        children: &[StyledNode],
    ) -> Option<Self> {
        match tag {
            "ul" => Some(Self {
                ordered: false,
                next_val: 1,
                step: 1,
            }),
            "ol" => {
                let reversed = attrs.contains_key("reversed");
                let start = attrs
                    .get("start")
                    .and_then(|s| s.trim().parse::<i32>().ok());
                let li_count = children
                    .iter()
                    .filter(|n| {
                        matches!(
                            n,
                            StyledNode::Element { style, .. }
                                if style.display == Display::ListItem
                        )
                    })
                    .count() as i32;
                let next_val = if reversed {
                    start.unwrap_or(li_count.max(1))
                } else {
                    start.unwrap_or(1)
                };
                Some(Self {
                    ordered: true,
                    next_val,
                    step: if reversed { -1 } else { 1 },
                })
            }
            _ => None,
        }
    }

    fn take_item(&mut self, attrs: &BTreeMap<String, String>) -> i32 {
        let cur = if let Some(val) = attrs
            .get("value")
            .and_then(|s| s.trim().parse::<i32>().ok())
        {
            val
        } else {
            self.next_val
        };
        if self.ordered {
            self.next_val = cur.saturating_add(self.step);
        } else {
            self.next_val = cur.saturating_add(1);
        }
        cur
    }
}

fn format_list_marker(style: &ComputedStyle, index: i32) -> Option<String> {
    match style.list_style_type {
        ListStyleType::Disc => Some("\u{2022}".to_string()),
        ListStyleType::Circle => Some("\u{25E6}".to_string()),
        ListStyleType::Square => Some("\u{25AA}".to_string()),
        ListStyleType::Decimal => Some(format!("{index}.")),
        ListStyleType::LowerAlpha => Some(format!("{}.", encode_alpha(index, false))),
        ListStyleType::UpperAlpha => Some(format!("{}.", encode_alpha(index, true))),
        ListStyleType::LowerRoman => Some(format!("{}.", encode_roman(index, false))),
        ListStyleType::UpperRoman => Some(format!("{}.", encode_roman(index, true))),
        ListStyleType::None => None,
    }
}

pub(crate) fn encode_alpha(mut n: i32, upper: bool) -> String {
    if n <= 0 {
        return n.to_string();
    }
    let mut chars = Vec::new();
    let base = if upper { b'A' } else { b'a' };
    while n > 0 {
        n -= 1;
        chars.push((base + (n % 26) as u8) as char);
        n /= 26;
    }
    chars.into_iter().rev().collect()
}

pub(crate) fn encode_roman(n: i32, upper: bool) -> String {
    if !(1..=3999).contains(&n) {
        return n.to_string();
    }
    let table = [
        (1000, "M"),
        (900, "CM"),
        (500, "D"),
        (400, "CD"),
        (100, "C"),
        (90, "XC"),
        (50, "L"),
        (40, "XL"),
        (10, "X"),
        (9, "IX"),
        (5, "V"),
        (4, "IV"),
        (1, "I"),
    ];
    let mut rem = n;
    let mut out = String::new();
    for (val, sym) in table {
        while rem >= val {
            out.push_str(sym);
            rem -= val;
        }
    }
    if upper { out } else { out.to_ascii_lowercase() }
}

fn attach_outside_marker(items: &mut [RawItem], marker: Option<(String, ComputedStyle)>) {
    let Some(marker) = marker else {
        return;
    };
    if let Some(RawItem::Block { outside_marker, .. }) = items.first_mut() {
        *outside_marker = Some(marker);
    }
}

fn attach_anchor_ids(items: &mut [RawItem], ids: &[String]) {
    if ids.is_empty() {
        return;
    }
    if let Some(first) = items.first_mut() {
        let dest = first.anchor_ids_mut();
        for id in ids {
            if !dest.contains(id) {
                dest.push(id.clone());
            }
        }
    }
}

fn heading_level(tag: &str) -> Option<u8> {
    match tag {
        "h1" => Some(1),
        "h2" => Some(2),
        "h3" => Some(3),
        "h4" => Some(4),
        "h5" => Some(5),
        "h6" => Some(6),
        _ => None,
    }
}

fn extract_heading_text(nodes: &[StyledNode]) -> String {
    let mut raw = String::new();
    collect_heading_raw(nodes, &mut raw);
    raw.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn collect_heading_raw(nodes: &[StyledNode], out: &mut String) {
    for node in nodes {
        match node {
            StyledNode::Text(t) => out.push_str(t),
            StyledNode::LineBreak => out.push(' '),
            StyledNode::Element {
                style, children, ..
            } => {
                if style.display != Display::None {
                    collect_heading_raw(children, out);
                }
            }
        }
    }
}

fn valid_link_href(attrs: &BTreeMap<String, String>) -> Option<&str> {
    let href = attrs.get("href").map(|s| s.trim())?;
    if href.is_empty() || href.chars().any(char::is_control) {
        return None;
    }
    if let Some(frag) = href.strip_prefix('#') {
        return (!frag.is_empty()).then_some(href);
    }
    let low = href.to_ascii_lowercase();
    (low.starts_with("https://") || low.starts_with("http://") || low.starts_with("mailto:"))
        .then_some(href)
}

fn element_has_box_chrome(style: &ComputedStyle) -> bool {
    style.background_color.is_some()
        || style.border_top.effective_width_pt() > 0.0
        || style.border_right.effective_width_pt() > 0.0
        || style.border_bottom.effective_width_pt() > 0.0
        || style.border_left.effective_width_pt() > 0.0
        || !matches!(style.height, Dimension::Auto)
}

#[allow(clippy::too_many_arguments)]
fn collect_blocks(
    nodes: &[StyledNode],
    current_style: &ComputedStyle,
    extra_left: f32,
    extra_right: f32,
    mut list_state: Option<ListCounterState>,
    active_href: Option<&str>,
    out: &mut Vec<RawItem>,
) {
    let mut pending_inlines: Vec<InlinePiece> = Vec::new();
    let mut pending_ids: Vec<String> = Vec::new();

    let flush_pending = |pending: &mut Vec<InlinePiece>,
                         ids: &mut Vec<String>,
                         out: &mut Vec<RawItem>,
                         style: &ComputedStyle| {
        if has_inline_content(pending) || !ids.is_empty() {
            out.push(RawItem::Block {
                style: style.clone(),
                extra_left_margin_pt: extra_left,
                extra_right_margin_pt: extra_right,
                inlines: std::mem::take(pending),
                outside_marker: None,
                anchor_ids: std::mem::take(ids),
                heading: None,
            });
        }
    };

    for node in nodes {
        match node {
            StyledNode::Text(t) => {
                pending_inlines.push(InlinePiece {
                    content: InlineContent::Text(t.clone()),
                    style: current_style.clone(),
                    href: active_href.map(str::to_string),
                });
            }
            StyledNode::LineBreak => {
                pending_inlines.push(InlinePiece {
                    content: InlineContent::HardBreak,
                    style: current_style.clone(),
                    href: active_href.map(str::to_string),
                });
            }
            StyledNode::Element {
                tag,
                id,
                style,
                attrs,
                image,
                svg,
                children,
            } => {
                if style.display == Display::None {
                    continue;
                }
                if tag == "img" || tag == "svg" {
                    if let Some(piece) = replaced_inline_piece(
                        image.as_ref(),
                        svg.as_ref(),
                        attrs,
                        style,
                        active_href,
                    ) {
                        if style.display.is_block_like() {
                            flush_pending(
                                &mut pending_inlines,
                                &mut pending_ids,
                                out,
                                current_style,
                            );
                            let mut aids = Vec::new();
                            if let Some(eid) = id {
                                aids.push(eid.clone());
                            }
                            out.push(RawItem::Block {
                                style: block_replaced_wrapper_style(style),
                                extra_left_margin_pt: extra_left,
                                extra_right_margin_pt: extra_right,
                                inlines: vec![piece],
                                outside_marker: None,
                                anchor_ids: aids,
                                heading: None,
                            });
                        } else {
                            if let Some(eid) = id {
                                pending_ids.push(eid.clone());
                            }
                            pending_inlines.push(piece);
                        }
                    }
                    continue;
                }
                if style.display == Display::InlineBlock {
                    if let Some(eid) = id {
                        pending_ids.push(eid.clone());
                    }
                    pending_inlines.push(InlinePiece {
                        content: InlineContent::InlineBox {
                            children: children.clone(),
                        },
                        style: style.clone(),
                        href: active_href.map(str::to_string),
                    });
                    continue;
                }
                if style.display == Display::Table {
                    flush_pending(&mut pending_inlines, &mut pending_ids, out, current_style);
                    let mut aids = Vec::new();
                    if let Some(eid) = id {
                        aids.push(eid.clone());
                    }
                    out.push(RawItem::Table {
                        style: style.clone(),
                        extra_left_margin_pt: extra_left,
                        extra_right_margin_pt: extra_right,
                        node: collect_raw_table(children),
                        anchor_ids: aids,
                    });
                } else if style.display.is_block_like() {
                    flush_pending(&mut pending_inlines, &mut pending_ids, out, current_style);
                    if style.column_count.is_some() || style.column_width_pt.is_some() {
                        let inner_style = anonymous_wrapper_style(style);
                        let mut col_items = Vec::new();
                        collect_blocks(
                            children,
                            &inner_style,
                            0.0,
                            0.0,
                            None,
                            active_href,
                            &mut col_items,
                        );
                        let mut aids = Vec::new();
                        if let Some(eid) = id {
                            aids.push(eid.clone());
                        }
                        out.push(RawItem::Columns {
                            style: style.clone(),
                            extra_left_margin_pt: extra_left,
                            extra_right_margin_pt: extra_right,
                            items: col_items,
                            anchor_ids: aids,
                        });
                        continue;
                    }

                    let mut outside_marker = None;
                    let mut inner_inlines = Vec::new();
                    let mut inner_ids = Vec::new();
                    if let Some(eid) = id {
                        inner_ids.push(eid.clone());
                    }
                    if style.display == Display::ListItem {
                        let item_num = list_state.as_mut().map_or(1, |st| st.take_item(attrs));
                        if let Some(marker) = format_list_marker(style, item_num) {
                            if style.list_style_position == ListStylePosition::Inside {
                                inner_inlines.push(InlinePiece {
                                    content: InlineContent::Text(format!("{marker} ")),
                                    style: style.clone(),
                                    href: None,
                                });
                            } else {
                                outside_marker = Some((marker, style.clone()));
                            }
                        }
                    }
                    let heading = heading_level(tag).and_then(|lvl| {
                        let title = extract_heading_text(children);
                        (!title.is_empty()).then_some((lvl, title))
                    });

                    let child_list = ListCounterState::from_container(tag, attrs, children);
                    if style.grid
                        || style.flex_row
                        || style.flex_column
                        || element_has_box_chrome(style)
                    {
                        let mut container_items = Vec::new();
                        let inner_style = anonymous_wrapper_style(style);
                        let mut child_ids = Vec::new();
                        collect_inline_or_nested(
                            children,
                            &inner_style,
                            0.0,
                            0.0,
                            child_list,
                            active_href,
                            &mut inner_inlines,
                            &mut child_ids,
                            &mut container_items,
                        );
                        if container_items.is_empty() {
                            if has_inline_content(&inner_inlines)
                                || element_has_box_chrome(style)
                                || outside_marker.is_some()
                            {
                                inner_ids.extend(child_ids);
                                out.push(RawItem::Block {
                                    style: style.clone(),
                                    extra_left_margin_pt: extra_left,
                                    extra_right_margin_pt: extra_right,
                                    inlines: inner_inlines,
                                    outside_marker,
                                    anchor_ids: inner_ids,
                                    heading,
                                });
                            }
                        } else {
                            if has_inline_content(&inner_inlines) || !child_ids.is_empty() {
                                container_items.push(RawItem::Block {
                                    style: inner_style,
                                    extra_left_margin_pt: 0.0,
                                    extra_right_margin_pt: 0.0,
                                    inlines: inner_inlines,
                                    outside_marker: None,
                                    anchor_ids: child_ids,
                                    heading: None,
                                });
                            }
                            out.push(RawItem::Container {
                                style: style.clone(),
                                extra_left_margin_pt: extra_left,
                                extra_right_margin_pt: extra_right,
                                items: container_items,
                                outside_marker,
                                anchor_ids: inner_ids,
                                heading,
                            });
                        }
                    } else {
                        let start = out.len();
                        collect_inline_or_nested(
                            children,
                            style,
                            extra_left,
                            extra_right,
                            child_list,
                            active_href,
                            &mut inner_inlines,
                            &mut inner_ids,
                            out,
                        );
                        let has_box_chrome =
                            element_has_box_chrome(style) || outside_marker.is_some();
                        if has_inline_content(&inner_inlines) || has_box_chrome {
                            let emitted_before = out.len() > start;
                            let block_style = if emitted_before {
                                let mut s = anonymous_wrapper_style(style);
                                s.margin_bottom = style.margin_bottom;
                                s.margin_bottom_pt = style.margin_bottom_pt;
                                s
                            } else {
                                ComputedStyle {
                                    break_before: BreakValue::Auto,
                                    break_after: BreakValue::Auto,
                                    ..style.clone()
                                }
                            };
                            let (l, r) = if emitted_before {
                                (
                                    extra_left
                                        + style.margin_left.as_pt_or_zero()
                                        + style.padding_left.as_pt_or_zero()
                                        + style.border_left.effective_width_pt(),
                                    extra_right
                                        + style.margin_right.as_pt_or_zero()
                                        + style.padding_right.as_pt_or_zero()
                                        + style.border_right.effective_width_pt(),
                                )
                            } else {
                                (extra_left, extra_right)
                            };
                            out.push(RawItem::Block {
                                style: block_style,
                                extra_left_margin_pt: l,
                                extra_right_margin_pt: r,
                                inlines: inner_inlines,
                                outside_marker: if emitted_before {
                                    None
                                } else {
                                    outside_marker.take()
                                },
                                anchor_ids: if emitted_before {
                                    Vec::new()
                                } else {
                                    std::mem::take(&mut inner_ids)
                                },
                                heading: if emitted_before { None } else { heading },
                            });
                        }
                        attach_outside_marker(&mut out[start..], outside_marker);
                        attach_anchor_ids(&mut out[start..], &inner_ids);
                        propagate_container_breaks(&mut out[start..], style);
                    }
                } else {
                    if let Some(eid) = id {
                        pending_ids.push(eid.clone());
                    }
                    let next_href = if tag == "a" {
                        valid_link_href(attrs).or(active_href)
                    } else {
                        active_href
                    };
                    collect_inline_into(
                        children,
                        style,
                        next_href,
                        &mut pending_inlines,
                        &mut pending_ids,
                    );
                }
            }
        }
    }

    flush_pending(&mut pending_inlines, &mut pending_ids, out, current_style);
}

#[allow(clippy::too_many_arguments)]
fn collect_inline_or_nested(
    nodes: &[StyledNode],
    block_style: &ComputedStyle,
    parent_extra_left: f32,
    parent_extra_right: f32,
    mut list_state: Option<ListCounterState>,
    active_href: Option<&str>,
    inlines: &mut Vec<InlinePiece>,
    in_ids: &mut Vec<String>,
    out_items: &mut Vec<RawItem>,
) {
    let child_extra_left = parent_extra_left
        + block_style.margin_left.as_pt_or_zero()
        + block_style.padding_left.as_pt_or_zero()
        + block_style.border_left.effective_width_pt();
    let child_extra_right = parent_extra_right
        + block_style.margin_right.as_pt_or_zero()
        + block_style.padding_right.as_pt_or_zero()
        + block_style.border_right.effective_width_pt();

    for node in nodes {
        match node {
            StyledNode::Text(t) => inlines.push(InlinePiece {
                content: InlineContent::Text(t.clone()),
                style: block_style.clone(),
                href: active_href.map(str::to_string),
            }),
            StyledNode::LineBreak => inlines.push(InlinePiece {
                content: InlineContent::HardBreak,
                style: block_style.clone(),
                href: active_href.map(str::to_string),
            }),
            StyledNode::Element {
                tag,
                id,
                style,
                attrs,
                image,
                svg,
                children,
            } => {
                if style.display == Display::None {
                    continue;
                }
                if tag == "img" || tag == "svg" {
                    if let Some(piece) = replaced_inline_piece(
                        image.as_ref(),
                        svg.as_ref(),
                        attrs,
                        style,
                        active_href,
                    ) {
                        if style.display.is_block_like() {
                            if has_inline_content(inlines) || !in_ids.is_empty() {
                                out_items.push(RawItem::Block {
                                    style: anonymous_wrapper_style(block_style),
                                    extra_left_margin_pt: child_extra_left,
                                    extra_right_margin_pt: child_extra_right,
                                    inlines: std::mem::take(inlines),
                                    outside_marker: None,
                                    anchor_ids: std::mem::take(in_ids),
                                    heading: None,
                                });
                            }
                            let mut aids = Vec::new();
                            if let Some(eid) = id {
                                aids.push(eid.clone());
                            }
                            out_items.push(RawItem::Block {
                                style: block_replaced_wrapper_style(style),
                                extra_left_margin_pt: child_extra_left,
                                extra_right_margin_pt: child_extra_right,
                                inlines: vec![piece],
                                outside_marker: None,
                                anchor_ids: aids,
                                heading: None,
                            });
                        } else {
                            if let Some(eid) = id {
                                in_ids.push(eid.clone());
                            }
                            inlines.push(piece);
                        }
                    }
                    continue;
                }
                if style.display == Display::InlineBlock {
                    if let Some(eid) = id {
                        in_ids.push(eid.clone());
                    }
                    inlines.push(InlinePiece {
                        content: InlineContent::InlineBox {
                            children: children.clone(),
                        },
                        style: style.clone(),
                        href: active_href.map(str::to_string),
                    });
                    continue;
                }
                if style.display == Display::Table {
                    if has_inline_content(inlines) || !in_ids.is_empty() {
                        out_items.push(RawItem::Block {
                            style: anonymous_wrapper_style(block_style),
                            extra_left_margin_pt: child_extra_left,
                            extra_right_margin_pt: child_extra_right,
                            inlines: std::mem::take(inlines),
                            outside_marker: None,
                            anchor_ids: std::mem::take(in_ids),
                            heading: None,
                        });
                    }
                    let mut aids = Vec::new();
                    if let Some(eid) = id {
                        aids.push(eid.clone());
                    }
                    out_items.push(RawItem::Table {
                        style: style.clone(),
                        extra_left_margin_pt: child_extra_left,
                        extra_right_margin_pt: child_extra_right,
                        node: collect_raw_table(children),
                        anchor_ids: aids,
                    });
                } else if style.display.is_block_like() {
                    if has_inline_content(inlines) {
                        out_items.push(RawItem::Block {
                            style: anonymous_wrapper_style(block_style),
                            extra_left_margin_pt: child_extra_left,
                            extra_right_margin_pt: child_extra_right,
                            inlines: std::mem::take(inlines),
                            outside_marker: None,
                            anchor_ids: std::mem::take(in_ids),
                            heading: None,
                        });
                    }
                    if style.column_count.is_some() || style.column_width_pt.is_some() {
                        let inner_style = anonymous_wrapper_style(style);
                        let mut col_items = Vec::new();
                        collect_blocks(
                            children,
                            &inner_style,
                            0.0,
                            0.0,
                            None,
                            active_href,
                            &mut col_items,
                        );
                        let mut aids = std::mem::take(in_ids);
                        if let Some(eid) = id {
                            aids.push(eid.clone());
                        }
                        out_items.push(RawItem::Columns {
                            style: style.clone(),
                            extra_left_margin_pt: child_extra_left,
                            extra_right_margin_pt: child_extra_right,
                            items: col_items,
                            anchor_ids: aids,
                        });
                        continue;
                    }

                    let mut outside_marker = None;
                    let mut child_inlines = Vec::new();
                    let mut child_ids = std::mem::take(in_ids);
                    if let Some(eid) = id {
                        child_ids.push(eid.clone());
                    }
                    if style.display == Display::ListItem {
                        let item_num = list_state.as_mut().map_or(1, |st| st.take_item(attrs));
                        if let Some(marker) = format_list_marker(style, item_num) {
                            if style.list_style_position == ListStylePosition::Inside {
                                child_inlines.push(InlinePiece {
                                    content: InlineContent::Text(format!("{marker} ")),
                                    style: style.clone(),
                                    href: None,
                                });
                            } else {
                                outside_marker = Some((marker, style.clone()));
                            }
                        }
                    }
                    let heading = heading_level(tag).and_then(|lvl| {
                        let title = extract_heading_text(children);
                        (!title.is_empty()).then_some((lvl, title))
                    });

                    let child_list = ListCounterState::from_container(tag, attrs, children);
                    if style.grid
                        || style.flex_row
                        || style.flex_column
                        || element_has_box_chrome(style)
                    {
                        let mut container_items = Vec::new();
                        let inner_style = anonymous_wrapper_style(style);
                        let mut inner_child_ids = Vec::new();
                        collect_inline_or_nested(
                            children,
                            &inner_style,
                            0.0,
                            0.0,
                            child_list,
                            active_href,
                            &mut child_inlines,
                            &mut inner_child_ids,
                            &mut container_items,
                        );
                        if container_items.is_empty() {
                            if has_inline_content(&child_inlines)
                                || element_has_box_chrome(style)
                                || outside_marker.is_some()
                            {
                                child_ids.extend(inner_child_ids);
                                out_items.push(RawItem::Block {
                                    style: style.clone(),
                                    extra_left_margin_pt: child_extra_left,
                                    extra_right_margin_pt: child_extra_right,
                                    inlines: child_inlines,
                                    outside_marker,
                                    anchor_ids: child_ids,
                                    heading,
                                });
                            }
                        } else {
                            if has_inline_content(&child_inlines) || !inner_child_ids.is_empty() {
                                container_items.push(RawItem::Block {
                                    style: inner_style,
                                    extra_left_margin_pt: 0.0,
                                    extra_right_margin_pt: 0.0,
                                    inlines: child_inlines,
                                    outside_marker: None,
                                    anchor_ids: inner_child_ids,
                                    heading: None,
                                });
                            }
                            out_items.push(RawItem::Container {
                                style: style.clone(),
                                extra_left_margin_pt: child_extra_left,
                                extra_right_margin_pt: child_extra_right,
                                items: container_items,
                                outside_marker,
                                anchor_ids: child_ids,
                                heading,
                            });
                        }
                    } else {
                        let start = out_items.len();
                        collect_inline_or_nested(
                            children,
                            style,
                            child_extra_left,
                            child_extra_right,
                            child_list,
                            active_href,
                            &mut child_inlines,
                            &mut child_ids,
                            out_items,
                        );
                        let has_box_chrome =
                            element_has_box_chrome(style) || outside_marker.is_some();
                        if has_inline_content(&child_inlines) || has_box_chrome {
                            let emitted_before = out_items.len() > start;
                            let block_style_eff = if emitted_before {
                                let mut s = anonymous_wrapper_style(style);
                                s.margin_bottom = style.margin_bottom;
                                s.margin_bottom_pt = style.margin_bottom_pt;
                                s
                            } else {
                                ComputedStyle {
                                    break_before: BreakValue::Auto,
                                    break_after: BreakValue::Auto,
                                    ..style.clone()
                                }
                            };
                            let (l, r) = if emitted_before {
                                (
                                    child_extra_left
                                        + style.margin_left.as_pt_or_zero()
                                        + style.padding_left.as_pt_or_zero()
                                        + style.border_left.effective_width_pt(),
                                    child_extra_right
                                        + style.margin_right.as_pt_or_zero()
                                        + style.padding_right.as_pt_or_zero()
                                        + style.border_right.effective_width_pt(),
                                )
                            } else {
                                (child_extra_left, child_extra_right)
                            };
                            out_items.push(RawItem::Block {
                                style: block_style_eff,
                                extra_left_margin_pt: l,
                                extra_right_margin_pt: r,
                                inlines: child_inlines,
                                outside_marker: if emitted_before {
                                    None
                                } else {
                                    outside_marker.take()
                                },
                                anchor_ids: if emitted_before {
                                    Vec::new()
                                } else {
                                    std::mem::take(&mut child_ids)
                                },
                                heading: if emitted_before { None } else { heading },
                            });
                        }
                        attach_outside_marker(&mut out_items[start..], outside_marker);
                        attach_anchor_ids(&mut out_items[start..], &child_ids);
                        propagate_container_breaks(&mut out_items[start..], style);
                    }
                } else {
                    if let Some(eid) = id {
                        in_ids.push(eid.clone());
                    }
                    let next_href = if tag == "a" {
                        valid_link_href(attrs).or(active_href)
                    } else {
                        active_href
                    };
                    collect_inline_into(children, style, next_href, inlines, in_ids);
                }
            }
        }
    }
}

fn collect_inline_into(
    nodes: &[StyledNode],
    style: &ComputedStyle,
    active_href: Option<&str>,
    inlines: &mut Vec<InlinePiece>,
    ids: &mut Vec<String>,
) {
    if style.display == Display::None {
        return;
    }
    for node in nodes {
        match node {
            StyledNode::Text(t) => inlines.push(InlinePiece {
                content: InlineContent::Text(t.clone()),
                style: style.clone(),
                href: active_href.map(str::to_string),
            }),
            StyledNode::LineBreak => inlines.push(InlinePiece {
                content: InlineContent::HardBreak,
                style: style.clone(),
                href: active_href.map(str::to_string),
            }),
            StyledNode::Element {
                tag,
                id,
                style: child_style,
                attrs,
                image,
                svg,
                children,
            } => {
                if child_style.display == Display::None {
                    continue;
                }
                if let Some(eid) = id {
                    ids.push(eid.clone());
                }
                if tag == "img" || tag == "svg" {
                    if let Some(piece) = replaced_inline_piece(
                        image.as_ref(),
                        svg.as_ref(),
                        attrs,
                        child_style,
                        active_href,
                    ) {
                        inlines.push(piece);
                    }
                } else if child_style.display == Display::InlineBlock {
                    inlines.push(InlinePiece {
                        content: InlineContent::InlineBox {
                            children: children.clone(),
                        },
                        style: child_style.clone(),
                        href: active_href.map(str::to_string),
                    });
                } else {
                    let next_href = if tag == "a" {
                        valid_link_href(attrs).or(active_href)
                    } else {
                        active_href
                    };
                    collect_inline_into(children, child_style, next_href, inlines, ids);
                }
            }
        }
    }
}

fn collect_raw_table(nodes: &[StyledNode]) -> RawTable {
    let mut cols = Vec::new();
    let mut captions = Vec::new();
    let mut header_rows = Vec::new();
    let mut body_sections: Vec<Vec<RawTableRow>> = Vec::new();
    let mut footer_rows = Vec::new();
    let mut anon_body = Vec::new();

    for node in nodes {
        let StyledNode::Element {
            style, children, ..
        } = node
        else {
            continue;
        };
        if style.display == Display::None {
            continue;
        }
        match style.display {
            Display::TableCaption => {
                let mut inlines = Vec::new();
                let mut cap_ids = Vec::new();
                collect_inline_into(children, style, None, &mut inlines, &mut cap_ids);
                captions.push(RawCaption {
                    style: style.clone(),
                    inlines,
                });
            }
            Display::TableColumnGroup => {
                for child in children {
                    if let StyledNode::Element {
                        style: col_style, ..
                    } = child
                        && col_style.display == Display::TableColumn
                    {
                        cols.push(col_style.clone());
                    }
                }
            }
            Display::TableColumn => {
                cols.push(style.clone());
            }
            Display::TableHeaderGroup => {
                if !anon_body.is_empty() {
                    body_sections.push(std::mem::take(&mut anon_body));
                }
                collect_table_rows(children, Some(style), 0, true, &mut header_rows);
            }
            Display::TableRowGroup => {
                if !anon_body.is_empty() {
                    body_sections.push(std::mem::take(&mut anon_body));
                }
                let mut grp_rows = Vec::new();
                collect_table_rows(children, Some(style), 0, false, &mut grp_rows);
                if !grp_rows.is_empty() {
                    body_sections.push(grp_rows);
                }
            }
            Display::TableFooterGroup => {
                if !anon_body.is_empty() {
                    body_sections.push(std::mem::take(&mut anon_body));
                }
                collect_table_rows(children, Some(style), 0, false, &mut footer_rows);
            }
            Display::TableRow => {
                anon_body.push(build_raw_row(style, None, 0, false, children));
            }
            _ => {}
        }
    }
    if !anon_body.is_empty() {
        body_sections.push(anon_body);
    }

    let mut rows = Vec::new();
    let mut sec_id = 0usize;
    if !header_rows.is_empty() {
        for r in &mut header_rows {
            r.section_id = sec_id;
        }
        rows.extend(header_rows);
        sec_id += 1;
    }
    for mut sec in body_sections {
        for r in &mut sec {
            r.section_id = sec_id;
        }
        rows.extend(sec);
        sec_id += 1;
    }
    if !footer_rows.is_empty() {
        for r in &mut footer_rows {
            r.section_id = sec_id;
        }
        rows.extend(footer_rows);
    }

    RawTable {
        cols,
        rows,
        captions,
    }
}

fn collect_table_rows(
    nodes: &[StyledNode],
    group_style: Option<&ComputedStyle>,
    section_id: usize,
    is_header: bool,
    out: &mut Vec<RawTableRow>,
) {
    for node in nodes {
        if let StyledNode::Element {
            style, children, ..
        } = node
            && style.display != Display::None
            && style.display == Display::TableRow
        {
            out.push(build_raw_row(
                style,
                group_style.cloned(),
                section_id,
                is_header,
                children,
            ));
        }
    }
}

fn build_raw_row(
    row_style: &ComputedStyle,
    group_style: Option<ComputedStyle>,
    section_id: usize,
    is_header: bool,
    children: &[StyledNode],
) -> RawTableRow {
    let mut cells = Vec::new();
    for child in children {
        if let StyledNode::Element {
            id,
            style,
            attrs,
            children: cell_children,
            ..
        } = child
            && style.display != Display::None
            && style.display == Display::TableCell
        {
            let colspan = attrs
                .get("colspan")
                .and_then(|v| v.trim().parse::<usize>().ok())
                .filter(|&n| (1..=1000).contains(&n))
                .unwrap_or(1);
            let rowspan = attrs
                .get("rowspan")
                .and_then(|v| v.trim().parse::<usize>().ok())
                .filter(|&n| (1..=1000).contains(&n))
                .unwrap_or(1);
            let mut inlines = Vec::new();
            let mut anchor_ids = Vec::new();
            if let Some(eid) = id {
                anchor_ids.push(eid.clone());
            }
            collect_inline_into(cell_children, style, None, &mut inlines, &mut anchor_ids);
            cells.push(RawTableCell {
                style: style.clone(),
                colspan,
                rowspan,
                inlines,
                anchor_ids,
            });
        }
    }
    RawTableRow {
        style: row_style.clone(),
        group_style,
        section_id,
        is_header,
        cells,
    }
}

#[derive(Clone, Copy)]
struct PlacedCell {
    row_idx: usize,
    cell_idx: usize,
    origin_r: usize,
    origin_c: usize,
    colspan: usize,
    rowspan: usize,
}

#[allow(clippy::too_many_arguments)]
fn layout_table(
    raw: &RawTable,
    table_style: &ComputedStyle,
    containing_width_pt: f32,
    mode: CompatibilityMode,
    limits: &RenderLimits,
    diagnostics: &mut Vec<Diagnostic>,
    text: &mut TextWork<'_>,
) -> Result<LayoutTable, RenderError> {
    let num_rows = raw.rows.len();
    if num_rows == 0 {
        return Ok(LayoutTable {
            width_pt: table_style
                .width
                .resolve(containing_width_pt)
                .unwrap_or(0.0),
            col_widths_pt: Vec::new(),
            border_collapse: table_style.border_collapse,
            border_spacing_pt: table_style.border_spacing_pt,
            rows: Vec::new(),
            h_borders: Vec::new(),
            v_borders: Vec::new(),
            cell_borders: Vec::new(),
        });
    }

    // Build HTML5-style cell occupancy grid respecting section boundaries for `rowspan`.
    let mut section_end = vec![num_rows; num_rows];
    let mut sec_start = 0usize;
    while sec_start < num_rows {
        let sec = raw.rows[sec_start].section_id;
        let mut end = sec_start + 1;
        while end < num_rows && raw.rows[end].section_id == sec {
            end += 1;
        }
        for s in &mut section_end[sec_start..end] {
            *s = end;
        }
        sec_start = end;
    }

    let mut col_count = raw.cols.len();
    let initial_cells = num_rows.checked_mul(col_count).ok_or_else(|| {
        RenderError::new(
            ErrorCode::LimitExceeded,
            PipelineStage::Layout,
            format!(
                "table grid cell count overflows max_table_cells ({})",
                limits.max_table_cells
            ),
            diagnostics.clone(),
        )
    })?;
    if initial_cells > limits.max_table_cells {
        return Err(RenderError::new(
            ErrorCode::LimitExceeded,
            PipelineStage::Layout,
            format!(
                "table grid cell count ({initial_cells}) exceeds max_table_cells ({})",
                limits.max_table_cells
            ),
            diagnostics.clone(),
        ));
    }

    let mut owner_grid: Vec<Vec<Option<(usize, usize)>>> = vec![vec![None; col_count]; num_rows];
    let mut placed_cells: Vec<PlacedCell> = Vec::new();
    let mut row_placed: Vec<Vec<usize>> = vec![Vec::new(); num_rows];

    for (r, row) in raw.rows.iter().enumerate() {
        if r % 32 == 0 {
            text.check_cancel(PipelineStage::Layout)?;
        }
        let mut cursor_c = 0usize;
        for (ci, cell) in row.cells.iter().enumerate() {
            while cursor_c < owner_grid[r].len() && owner_grid[r][cursor_c].is_some() {
                cursor_c += 1;
            }
            let c = cursor_c;
            let colspan = cell.colspan.max(1);
            let max_rspan = section_end[r] - r;
            let rowspan = cell.rowspan.max(1).min(max_rspan);
            let needed_cols = c.checked_add(colspan).ok_or_else(|| {
                RenderError::new(
                    ErrorCode::LimitExceeded,
                    PipelineStage::Layout,
                    format!(
                        "table column count overflows max_table_cells ({})",
                        limits.max_table_cells
                    ),
                    diagnostics.clone(),
                )
            })?;
            let cell_count = num_rows.checked_mul(needed_cols).ok_or_else(|| {
                RenderError::new(
                    ErrorCode::LimitExceeded,
                    PipelineStage::Layout,
                    format!(
                        "table grid cell count overflows max_table_cells ({})",
                        limits.max_table_cells
                    ),
                    diagnostics.clone(),
                )
            })?;
            if cell_count > limits.max_table_cells {
                return Err(RenderError::new(
                    ErrorCode::LimitExceeded,
                    PipelineStage::Layout,
                    format!(
                        "table grid cell count ({cell_count}) exceeds max_table_cells ({})",
                        limits.max_table_cells
                    ),
                    diagnostics.clone(),
                ));
            }
            if needed_cols > col_count {
                col_count = needed_cols;
            }
            for grid_row in &mut owner_grid {
                if grid_row.len() < col_count {
                    grid_row.resize(col_count, None);
                }
            }
            for grid_row in owner_grid.iter_mut().skip(r).take(rowspan) {
                for slot in grid_row.iter_mut().skip(c).take(colspan) {
                    if slot.is_none() {
                        *slot = Some((r, c));
                    }
                }
            }
            let pid = placed_cells.len();
            placed_cells.push(PlacedCell {
                row_idx: r,
                cell_idx: ci,
                origin_r: r,
                origin_c: c,
                colspan,
                rowspan,
            });
            row_placed[r].push(pid);
            cursor_c = needed_cols;
        }
    }

    if col_count == 0 {
        return Ok(LayoutTable {
            width_pt: table_style
                .width
                .resolve(containing_width_pt)
                .unwrap_or(0.0),
            col_widths_pt: Vec::new(),
            border_collapse: table_style.border_collapse,
            border_spacing_pt: table_style.border_spacing_pt,
            rows: Vec::new(),
            h_borders: Vec::new(),
            v_borders: Vec::new(),
            cell_borders: Vec::new(),
        });
    }

    let spacing = if table_style.border_collapse == BorderCollapse::Separate {
        table_style.border_spacing_pt.max(0.0)
    } else {
        0.0
    };
    let table_width_pt = table_style
        .width
        .resolve(containing_width_pt)
        .unwrap_or(containing_width_pt)
        .max(1.0);
    let total_h_spacing = spacing * ((col_count + 1) as f32);
    let avail_col_sum = (table_width_pt - total_h_spacing).max(col_count as f32);

    // Resolve column widths: `<col>` widths, then non-spanned cell widths, remaining split equally.
    let mut col_specs: Vec<Dimension> = vec![Dimension::Auto; col_count];
    for (idx, col) in raw.cols.iter().enumerate() {
        if idx < col_count && !matches!(col.width, Dimension::Auto) {
            col_specs[idx] = col.width;
        }
    }
    for placed in &placed_cells {
        if placed.colspan == 1 && matches!(col_specs[placed.origin_c], Dimension::Auto) {
            let cell = &raw.rows[placed.row_idx].cells[placed.cell_idx];
            if !matches!(cell.style.width, Dimension::Auto) {
                col_specs[placed.origin_c] = cell.style.width;
            }
        }
    }

    let mut col_widths_pt = vec![0.0f32; col_count];
    let mut fixed_sum = 0.0f32;
    let mut auto_indices = Vec::new();
    for (idx, spec) in col_specs.iter().enumerate() {
        if let Some(w) = spec.resolve(avail_col_sum) {
            col_widths_pt[idx] = w;
            fixed_sum += w;
        } else {
            auto_indices.push(idx);
        }
    }
    if !auto_indices.is_empty() {
        let rem = (avail_col_sum - fixed_sum).max(auto_indices.len() as f32);
        let share = rem / (auto_indices.len() as f32);
        for idx in auto_indices {
            col_widths_pt[idx] = share;
        }
    } else if table_style.table_layout == TableLayout::Fixed
        && fixed_sum > 0.0
        && (fixed_sum - avail_col_sum).abs() > 0.01
    {
        let scale = avail_col_sum / fixed_sum;
        for w in &mut col_widths_pt {
            *w *= scale;
        }
    }

    let mut h_borders = vec![vec![TableBorderSegment::default(); col_count]; num_rows + 1];
    let mut v_borders = vec![vec![TableBorderSegment::default(); col_count + 1]; num_rows];
    let mut cell_borders = vec![vec![ResolvedBorders::default(); col_count]; num_rows];

    if table_style.border_collapse == BorderCollapse::Collapse {
        resolve_collapsed_borders(
            raw,
            table_style,
            &owner_grid,
            &row_placed,
            &placed_cells,
            col_count,
            &mut h_borders,
            &mut v_borders,
        );
    } else {
        for placed in &placed_cells {
            let cell = &raw.rows[placed.row_idx].cells[placed.cell_idx];
            cell_borders[placed.origin_r][placed.origin_c] = resolve_box_borders(&cell.style);
        }
    }

    let mut row_heights: Vec<f32> = raw
        .rows
        .iter()
        .map(|row| match row.style.height {
            Dimension::Pt(h) => h.max(0.0),
            _ => 0.0,
        })
        .collect();

    struct LaidOutCellTemp {
        placed: PlacedCell,
        col_width_pt: f32,
        content_width_pt: f32,
        pad_t: f32,
        pad_r: f32,
        pad_b: f32,
        pad_l: f32,
        bt: f32,
        br: f32,
        bb: f32,
        bl: f32,
        background_color: Option<Color>,
        vertical_align: VerticalAlign,
        lines: Vec<LayoutLine>,
        min_height_pt: f32,
    }

    let mut laid_cells = Vec::with_capacity(placed_cells.len());
    for placed in &placed_cells {
        let row = &raw.rows[placed.row_idx];
        let cell = &row.cells[placed.cell_idx];
        let c0 = placed.origin_c;
        let c1 = (c0 + placed.colspan).min(col_count);
        let col_w: f32 = col_widths_pt[c0..c1].iter().sum::<f32>()
            + spacing * ((c1 - c0).saturating_sub(1) as f32);
        let pad_t = cell.style.padding_top.resolve(col_w);
        let pad_r = cell.style.padding_right.resolve(col_w);
        let pad_b = cell.style.padding_bottom.resolve(col_w);
        let pad_l = cell.style.padding_left.resolve(col_w);

        let r0 = placed.origin_r;
        let r_end = (r0 + placed.rowspan).min(num_rows);
        let (bt, br, bb, bl) = if table_style.border_collapse == BorderCollapse::Collapse {
            (
                h_borders[r0][c0].width_pt * 0.5,
                v_borders[r0][c1].width_pt * 0.5,
                h_borders[r_end][c0].width_pt * 0.5,
                v_borders[r0][c0].width_pt * 0.5,
            )
        } else {
            let b = cell_borders[r0][c0];
            (
                b.top.width_pt,
                b.right.width_pt,
                b.bottom.width_pt,
                b.left.width_pt,
            )
        };

        let content_w = (col_w - pad_l - pad_r - bl - br).max(1.0);
        let lines = layout_block_inlines(
            &cell.inlines,
            &cell.style,
            content_w,
            mode,
            limits,
            diagnostics,
            text,
        )?;
        let text_h: f32 = lines.iter().map(|l| l.line_height_pt).sum();
        let mut cell_h = pad_t + text_h + pad_b + bt + bb;
        if let Dimension::Pt(explicit_h) = cell.style.height {
            let min_h = match cell.style.box_sizing {
                BoxSizing::ContentBox => explicit_h + pad_t + pad_b + bt + bb,
                BoxSizing::BorderBox => explicit_h,
            };
            cell_h = cell_h.max(min_h);
        }
        if placed.rowspan == 1 {
            row_heights[r0] = row_heights[r0].max(cell_h);
        }
        laid_cells.push(LaidOutCellTemp {
            placed: *placed,
            col_width_pt: col_w,
            content_width_pt: content_w,
            pad_t,
            pad_r,
            pad_b,
            pad_l,
            bt,
            br,
            bb,
            bl,
            background_color: cell.style.background_color,
            vertical_align: cell.style.vertical_align,
            lines,
            min_height_pt: cell_h,
        });
    }

    // Distribute extra height required by multi-row (`rowspan > 1`) cells across spanned rows.
    for lc in &laid_cells {
        if lc.placed.rowspan > 1 {
            let r0 = lc.placed.origin_r;
            let r_end = (r0 + lc.placed.rowspan).min(num_rows);
            let span_spacing = spacing * ((r_end - r0).saturating_sub(1) as f32);
            let cur_sum: f32 = row_heights[r0..r_end].iter().sum::<f32>() + span_spacing;
            if lc.min_height_pt > cur_sum {
                let extra = (lc.min_height_pt - cur_sum) / ((r_end - r0) as f32);
                for h in &mut row_heights[r0..r_end] {
                    *h += extra;
                }
            }
        }
    }

    let mut per_row_cells: Vec<Vec<LayoutTableCell>> = vec![Vec::new(); num_rows];
    for lc in laid_cells {
        let r0 = lc.placed.origin_r;
        let r_end = (r0 + lc.placed.rowspan).min(num_rows);
        let span_spacing = spacing * ((r_end - r0).saturating_sub(1) as f32);
        let spanned_height_pt = row_heights[r0..r_end].iter().sum::<f32>() + span_spacing;
        per_row_cells[r0].push(LayoutTableCell {
            col_index: lc.placed.origin_c,
            colspan: lc.placed.colspan,
            rowspan: lc.placed.rowspan,
            col_width_pt: lc.col_width_pt,
            spanned_height_pt,
            content_width_pt: lc.content_width_pt,
            padding_top_pt: lc.pad_t,
            padding_right_pt: lc.pad_r,
            padding_bottom_pt: lc.pad_b,
            padding_left_pt: lc.pad_l,
            border_top_pt: lc.bt,
            border_right_pt: lc.br,
            border_bottom_pt: lc.bb,
            border_left_pt: lc.bl,
            background_color: lc.background_color,
            vertical_align: lc.vertical_align,
            lines: lc.lines,
            anchor_ids: raw.rows[lc.placed.row_idx].cells[lc.placed.cell_idx]
                .anchor_ids
                .clone(),
        });
    }

    let mut layout_rows = Vec::with_capacity(num_rows);
    for (r, row) in raw.rows.iter().enumerate() {
        layout_rows.push(LayoutTableRow {
            height_pt: row_heights[r],
            is_header: row.is_header,
            break_inside: row.style.break_inside,
            break_before: row.style.break_before,
            break_after: row.style.break_after,
            background_color: row.style.background_color,
            cells: std::mem::take(&mut per_row_cells[r]),
        });
    }

    Ok(LayoutTable {
        width_pt: col_widths_pt.iter().sum::<f32>() + total_h_spacing,
        col_widths_pt,
        border_collapse: table_style.border_collapse,
        border_spacing_pt: spacing,
        rows: layout_rows,
        h_borders,
        v_borders,
        cell_borders,
    })
}

#[derive(Clone, Copy)]
struct BorderCandidate {
    side: BorderSide,
    fallback_color: Color,
    /// CSS 2.1 §17.6.2.1 specificity: cell(4) > row(3) > row-group(2) > col(1) > table(0)
    origin_rank: u8,
    /// Top/left beats bottom/right on tie.
    tie_rank: u8,
}

fn pick_winning_border(candidates: &[BorderCandidate]) -> TableBorderSegment {
    // 1. `hidden` suppresses all borders at this edge.
    if candidates
        .iter()
        .any(|c| c.side.style == BorderStyle::Hidden)
    {
        return TableBorderSegment {
            width_pt: 0.0,
            style: BorderStyle::Hidden,
            color: Color::BLACK,
        };
    }

    let mut best: Option<BorderCandidate> = None;
    for &cand in candidates {
        if cand.side.style == BorderStyle::None || cand.side.width_pt <= 0.0 {
            continue;
        }
        best = Some(match best {
            None => cand,
            Some(cur) => {
                let w_diff = cand.side.width_pt - cur.side.width_pt;
                let wins_tie = w_diff.abs() <= 1e-4
                    && (cand.origin_rank > cur.origin_rank
                        || (cand.origin_rank == cur.origin_rank && cand.tie_rank > cur.tie_rank));
                if w_diff > 1e-4 || wins_tie { cand } else { cur }
            }
        });
    }

    match best {
        Some(win) => TableBorderSegment {
            width_pt: win.side.width_pt,
            style: win.side.style,
            color: win.side.effective_color(win.fallback_color),
        },
        None => TableBorderSegment::default(),
    }
}

#[allow(clippy::too_many_arguments)]
fn resolve_collapsed_borders(
    raw: &RawTable,
    table_style: &ComputedStyle,
    owner_grid: &[Vec<Option<(usize, usize)>>],
    row_placed: &[Vec<usize>],
    placed_cells: &[PlacedCell],
    col_count: usize,
    h_borders: &mut [Vec<TableBorderSegment>],
    v_borders: &mut [Vec<TableBorderSegment>],
) {
    let num_rows = raw.rows.len();
    let find_owner_cell = |origin: (usize, usize)| -> Option<&RawTableCell> {
        row_placed.get(origin.0).and_then(|pids| {
            pids.iter().find_map(|&pid| {
                let p = placed_cells[pid];
                (p.origin_c == origin.1).then(|| &raw.rows[p.row_idx].cells[p.cell_idx])
            })
        })
    };

    // Horizontal edges r in 0..=num_rows
    for (r, h_row) in h_borders.iter_mut().enumerate() {
        for (c, seg) in h_row.iter_mut().enumerate() {
            if r > 0
                && r < num_rows
                && let Some(above_owner) = owner_grid[r - 1].get(c).copied().flatten()
                && owner_grid[r].get(c).copied().flatten() == Some(above_owner)
            {
                *seg = TableBorderSegment::default();
                continue;
            }
            let mut candidates = Vec::new();
            if r > 0 {
                let above = &raw.rows[r - 1];
                if let Some(origin) = owner_grid[r - 1].get(c).copied().flatten()
                    && let Some(cell) = find_owner_cell(origin)
                {
                    candidates.push(BorderCandidate {
                        side: cell.style.border_bottom,
                        fallback_color: cell.style.color,
                        origin_rank: 4,
                        tie_rank: 0,
                    });
                }
                candidates.push(BorderCandidate {
                    side: above.style.border_bottom,
                    fallback_color: above.style.color,
                    origin_rank: 3,
                    tie_rank: 0,
                });
                if let Some(grp) = &above.group_style {
                    candidates.push(BorderCandidate {
                        side: grp.border_bottom,
                        fallback_color: grp.color,
                        origin_rank: 2,
                        tie_rank: 0,
                    });
                }
            } else {
                candidates.push(BorderCandidate {
                    side: table_style.border_top,
                    fallback_color: table_style.color,
                    origin_rank: 0,
                    tie_rank: 1,
                });
            }

            if r < num_rows {
                let below = &raw.rows[r];
                if let Some(origin) = owner_grid[r].get(c).copied().flatten()
                    && let Some(cell) = find_owner_cell(origin)
                {
                    candidates.push(BorderCandidate {
                        side: cell.style.border_top,
                        fallback_color: cell.style.color,
                        origin_rank: 4,
                        tie_rank: 1,
                    });
                }
                candidates.push(BorderCandidate {
                    side: below.style.border_top,
                    fallback_color: below.style.color,
                    origin_rank: 3,
                    tie_rank: 1,
                });
                if let Some(grp) = &below.group_style {
                    candidates.push(BorderCandidate {
                        side: grp.border_top,
                        fallback_color: grp.color,
                        origin_rank: 2,
                        tie_rank: 1,
                    });
                }
            } else {
                candidates.push(BorderCandidate {
                    side: table_style.border_bottom,
                    fallback_color: table_style.color,
                    origin_rank: 0,
                    tie_rank: 0,
                });
            }

            *seg = pick_winning_border(&candidates);
        }
    }

    // Vertical edges c in 0..=col_count
    for (r, _row) in raw.rows.iter().enumerate() {
        for (c, seg) in v_borders[r].iter_mut().enumerate().take(col_count + 1) {
            if c > 0
                && c < col_count
                && let Some(left_owner) = owner_grid[r].get(c - 1).copied().flatten()
                && owner_grid[r].get(c).copied().flatten() == Some(left_owner)
            {
                *seg = TableBorderSegment::default();
                continue;
            }
            let mut candidates = Vec::new();
            if c > 0 {
                if let Some(origin) = owner_grid[r].get(c - 1).copied().flatten()
                    && let Some(left_cell) = find_owner_cell(origin)
                {
                    candidates.push(BorderCandidate {
                        side: left_cell.style.border_right,
                        fallback_color: left_cell.style.color,
                        origin_rank: 4,
                        tie_rank: 0,
                    });
                }
                if let Some(col) = raw.cols.get(c - 1) {
                    candidates.push(BorderCandidate {
                        side: col.border_right,
                        fallback_color: col.color,
                        origin_rank: 1,
                        tie_rank: 0,
                    });
                }
            } else {
                candidates.push(BorderCandidate {
                    side: table_style.border_left,
                    fallback_color: table_style.color,
                    origin_rank: 0,
                    tie_rank: 1,
                });
            }

            if c < col_count {
                if let Some(origin) = owner_grid[r].get(c).copied().flatten()
                    && let Some(right_cell) = find_owner_cell(origin)
                {
                    candidates.push(BorderCandidate {
                        side: right_cell.style.border_left,
                        fallback_color: right_cell.style.color,
                        origin_rank: 4,
                        tie_rank: 1,
                    });
                }
                if let Some(col) = raw.cols.get(c) {
                    candidates.push(BorderCandidate {
                        side: col.border_left,
                        fallback_color: col.color,
                        origin_rank: 1,
                        tie_rank: 1,
                    });
                }
            } else {
                candidates.push(BorderCandidate {
                    side: table_style.border_right,
                    fallback_color: table_style.color,
                    origin_rank: 0,
                    tie_rank: 0,
                });
            }

            *seg = pick_winning_border(&candidates);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn layout_block_inlines(
    inlines: &[InlinePiece],
    block_style: &ComputedStyle,
    avail_width: f32,
    mode: CompatibilityMode,
    limits: &RenderLimits,
    diagnostics: &mut Vec<Diagnostic>,
    text: &mut TextWork<'_>,
) -> Result<Vec<LayoutLine>, RenderError> {
    let start = text.profile.then(Instant::now);
    let result = layout_text(
        inlines,
        block_style,
        avail_width,
        mode,
        limits,
        diagnostics,
        text,
    );
    if let Some(start) = start {
        text.metrics.elapsed += start.elapsed();
    }
    result
}

fn layout_text(
    inlines: &[InlinePiece],
    block_style: &ComputedStyle,
    avail_width: f32,
    mode: CompatibilityMode,
    limits: &RenderLimits,
    diagnostics: &mut Vec<Diagnostic>,
    text: &mut TextWork<'_>,
) -> Result<Vec<LayoutLine>, RenderError> {
    if inlines.is_empty() {
        return Ok(Vec::new());
    }
    let fonts = text.fonts;
    let hard_lines = normalize_inline_whitespace(inlines);
    let mut lines_out = Vec::new();
    let indent_pt = block_style.text_indent.resolve(avail_width);

    for (hard_idx, hard_line) in hard_lines.into_iter().enumerate() {
        let first_indent = if hard_idx == 0 { indent_pt } else { 0.0 };
        if hard_line.is_empty() {
            // Preserve explicit empty line from <br> or <pre> newline.
            if let Some(font_id) = fonts.select_font(
                &block_style.font_family,
                block_style.font_weight,
                block_style.font_style,
            ) && let Some(face) = fonts.get(font_id)
            {
                let ascent = f32::from(face.ascender) * block_style.font_size_pt / 1000.0;
                let descent = f32::from(face.descender) * block_style.font_size_pt / 1000.0;
                lines_out.push(LayoutLine {
                    runs: Vec::new(),
                    images: Vec::new(),
                    svgs: Vec::new(),
                    inline_boxes: Vec::new(),
                    width_pt: 0.0,
                    line_height_pt: block_style.line_height.resolve_pt(block_style.font_size_pt),
                    ascent_pt: ascent,
                    descent_pt: descent,
                    text_align: resolve_text_align(
                        block_style.text_align,
                        block_style.direction == crate::styles::TextDirection::Rtl,
                    ),
                    is_last_line: true,
                    x_indent_pt: first_indent,
                });
            }
            continue;
        }

        let resolved =
            resolve_units_and_fonts(&hard_line, avail_width, mode, limits, diagnostics, text)?;
        if resolved.is_empty() {
            continue;
        }

        let wrapped = wrap_resolved_units(
            &resolved,
            avail_width,
            first_indent,
            block_style,
            limits,
            diagnostics,
            text,
        )?;
        lines_out.extend(wrapped);
    }

    Ok(lines_out)
}

fn normalize_inline_whitespace(inlines: &[InlinePiece]) -> Vec<Vec<InlinePiece>> {
    let mut hard_lines: Vec<Vec<InlinePiece>> = vec![Vec::new()];
    let mut prev_was_space = true; // trims leading spaces in normal/nowrap

    for piece in inlines {
        match &piece.content {
            InlineContent::HardBreak => {
                if matches!(
                    piece.style.white_space,
                    WhiteSpace::Normal | WhiteSpace::NoWrap
                ) {
                    trim_trailing_ascii_space(hard_lines.last_mut().unwrap());
                }
                hard_lines.push(Vec::new());
                prev_was_space = true;
            }
            InlineContent::Image { .. }
            | InlineContent::Svg { .. }
            | InlineContent::InlineBox { .. } => {
                hard_lines.last_mut().unwrap().push(piece.clone());
                prev_was_space = false;
            }
            InlineContent::Text(text) => match piece.style.white_space {
                WhiteSpace::Normal | WhiteSpace::NoWrap => {
                    let mut buf = String::new();
                    for ch in text.chars() {
                        if is_collapsible_ws(ch) {
                            if !prev_was_space {
                                buf.push(' ');
                                prev_was_space = true;
                            }
                        } else {
                            buf.push(ch);
                            prev_was_space = false;
                        }
                    }
                    if !buf.is_empty() {
                        hard_lines.last_mut().unwrap().push(InlinePiece {
                            content: InlineContent::Text(buf),
                            style: piece.style.clone(),
                            href: piece.href.clone(),
                        });
                    }
                }
                WhiteSpace::Pre | WhiteSpace::PreWrap => {
                    let mut cur = String::new();
                    for ch in text.chars() {
                        if ch == '\r' {
                            continue;
                        }
                        if ch == '\n' {
                            if !cur.is_empty() {
                                hard_lines.last_mut().unwrap().push(InlinePiece {
                                    content: InlineContent::Text(std::mem::take(&mut cur)),
                                    style: piece.style.clone(),
                                    href: piece.href.clone(),
                                });
                            }
                            hard_lines.push(Vec::new());
                        } else if ch == '\t' {
                            cur.push_str("    ");
                        } else {
                            cur.push(ch);
                        }
                    }
                    if !cur.is_empty() {
                        hard_lines.last_mut().unwrap().push(InlinePiece {
                            content: InlineContent::Text(cur),
                            style: piece.style.clone(),
                            href: piece.href.clone(),
                        });
                    }
                    prev_was_space = false;
                }
            },
        }
    }

    if let Some(last) = hard_lines.last_mut()
        && inlines
            .last()
            .is_some_and(|p| matches!(p.style.white_space, WhiteSpace::Normal | WhiteSpace::NoWrap))
    {
        trim_trailing_ascii_space(last);
    }

    // Drop completely empty wrapper lines when the block only had collapsible whitespace.
    if hard_lines.len() == 1 && hard_lines[0].is_empty() {
        return Vec::new();
    }
    hard_lines
}

fn trim_trailing_ascii_space(pieces: &mut Vec<InlinePiece>) {
    while let Some(last) = pieces.last_mut() {
        let InlineContent::Text(text) = &mut last.content else {
            break;
        };
        while text.ends_with(' ') {
            text.pop();
        }
        if text.is_empty() {
            pieces.pop();
        } else {
            break;
        }
    }
}

fn is_collapsible_ws(ch: char) -> bool {
    matches!(ch, ' ' | '\t' | '\n' | '\r' | '\u{000c}')
}

fn parse_html_dimension_attr(raw: &str, containing_pt: f32) -> Option<f32> {
    let trimmed = raw.trim().to_ascii_lowercase();
    if trimmed.is_empty() {
        return None;
    }
    if let Some(pct) = trimmed
        .strip_suffix('%')
        .and_then(|s| s.trim().parse::<f32>().ok())
    {
        return (pct.is_finite() && pct >= 0.0).then_some(containing_pt * pct / 100.0);
    }
    let num_str = trimmed.strip_suffix("px").unwrap_or(&trimmed).trim();
    num_str
        .parse::<f32>()
        .ok()
        .filter(|v| v.is_finite() && *v >= 0.0)
        .map(|px| px * 0.75)
}

fn resolve_replaced_box(
    content: ReplacedContent,
    intr_w_pt: f32,
    intr_h_pt: f32,
    style: &ComputedStyle,
    attrs: &BTreeMap<String, String>,
    containing_w: f32,
) -> ResolvedReplacedBox {
    let margin_top_pt = style.margin_top.resolve(containing_w);
    let margin_right_pt = style.margin_right.resolve(containing_w);
    let margin_bottom_pt = style.margin_bottom.resolve(containing_w);
    let margin_left_pt = style.margin_left.resolve(containing_w);
    let pad_top_pt = style.padding_top.resolve(containing_w);
    let pad_right_pt = style.padding_right.resolve(containing_w);
    let pad_bottom_pt = style.padding_bottom.resolve(containing_w);
    let pad_left_pt = style.padding_left.resolve(containing_w);
    let borders = resolve_box_borders(style);

    let horiz_extra = pad_left_pt + pad_right_pt + borders.left.width_pt + borders.right.width_pt;
    let vert_extra = pad_top_pt + pad_bottom_pt + borders.top.width_pt + borders.bottom.width_pt;

    let css_dim_content = |dim: Dimension, extra: f32, base: f32| -> Option<f32> {
        dim.resolve(base).map(|v| match style.box_sizing {
            BoxSizing::ContentBox => v.max(0.0),
            BoxSizing::BorderBox => (v - extra).max(0.0),
        })
    };

    let spec_w = css_dim_content(style.width, horiz_extra, containing_w).or_else(|| {
        attrs
            .get("width")
            .and_then(|v| parse_html_dimension_attr(v, containing_w))
    });
    let spec_h = match style.height {
        Dimension::Pt(h) => Some(match style.box_sizing {
            BoxSizing::ContentBox => h.max(0.0),
            BoxSizing::BorderBox => (h - vert_extra).max(0.0),
        }),
        Dimension::Auto | Dimension::Percent(_) => attrs
            .get("height")
            .and_then(|v| parse_html_dimension_attr(v, 0.0)),
    };

    let intr_w = intr_w_pt.max(1.0);
    let intr_h = intr_h_pt.max(1.0);
    let ratio = intr_w / intr_h;

    let (mut w, mut h) = match (spec_w, spec_h) {
        (Some(w), Some(h)) => (w, h),
        (Some(w), None) => (w, w / ratio),
        (None, Some(h)) => (h * ratio, h),
        (None, None) => (intr_w, intr_h),
    };

    let min_w = css_dim_content(style.min_width, horiz_extra, containing_w).unwrap_or(0.0);
    let max_w =
        css_dim_content(style.max_width, horiz_extra, containing_w).unwrap_or(f32::INFINITY);
    let min_h = match style.min_height {
        Dimension::Pt(v) => match style.box_sizing {
            BoxSizing::ContentBox => v.max(0.0),
            BoxSizing::BorderBox => (v - vert_extra).max(0.0),
        },
        _ => 0.0,
    };
    let max_h = match style.max_height {
        Dimension::Pt(v) => match style.box_sizing {
            BoxSizing::ContentBox => v.max(0.0),
            BoxSizing::BorderBox => (v - vert_extra).max(0.0),
        },
        _ => f32::INFINITY,
    };

    if spec_w.is_none() || spec_h.is_none() {
        // Preserve aspect ratio when clamping unconstrained axis (CSS 2.1 §10.4).
        if w > max_w {
            w = max_w;
            if spec_h.is_none() {
                h = w / ratio;
            }
        }
        if h > max_h {
            h = max_h;
            if spec_w.is_none() {
                w = h * ratio;
            }
        }
        if w < min_w {
            w = min_w.min(max_w);
            if spec_h.is_none() {
                h = (w / ratio).min(max_h);
            }
        }
        if h < min_h {
            h = min_h.min(max_h);
            if spec_w.is_none() {
                w = (h * ratio).min(max_w);
            }
        }
    } else {
        w = w.clamp(min_w, max_w.max(min_w));
        h = h.clamp(min_h, max_h.max(min_h));
    }

    ResolvedReplacedBox {
        content,
        content_width_pt: w.max(0.0),
        content_height_pt: h.max(0.0),
        margin_top_pt,
        margin_right_pt,
        margin_bottom_pt,
        margin_left_pt,
        pad_top_pt,
        pad_right_pt,
        pad_bottom_pt,
        pad_left_pt,
        borders,
        background_color: style.background_color,
        border_radius_pt: style.border_radius_pt,
        opacity: style.opacity,
        is_block: style.display.is_block_like(),
        vertical_align: style.vertical_align,
    }
}

fn apply_text_transform(text: &str, tf: TextTransform) -> String {
    match tf {
        TextTransform::None => text.to_string(),
        TextTransform::Uppercase => text.to_uppercase(),
        TextTransform::Lowercase => text.to_lowercase(),
        TextTransform::Capitalize => {
            let mut out = String::with_capacity(text.len());
            let mut at_word_start = true;
            for ch in text.chars() {
                if ch.is_whitespace() {
                    at_word_start = true;
                    out.push(ch);
                } else if at_word_start {
                    for uc in ch.to_uppercase() {
                        out.push(uc);
                    }
                    at_word_start = false;
                } else {
                    out.push(ch);
                }
            }
            out
        }
    }
}

fn resolve_inline_box(
    children: &[StyledNode],
    style: &ComputedStyle,
    avail_width: f32,
    mode: CompatibilityMode,
    limits: &RenderLimits,
    diagnostics: &mut Vec<Diagnostic>,
    text: &mut TextWork<'_>,
) -> Result<LayoutInlineBox, RenderError> {
    let margin_top_pt = style.margin_top.resolve(avail_width);
    let margin_right_pt = style.margin_right.resolve(avail_width);
    let margin_bottom_pt = style.margin_bottom.resolve(avail_width);
    let margin_left_pt = style.margin_left.resolve(avail_width);
    let pad_top = style.padding_top.resolve(avail_width);
    let pad_right = style.padding_right.resolve(avail_width);
    let pad_bottom = style.padding_bottom.resolve(avail_width);
    let pad_left = style.padding_left.resolve(avail_width);
    let borders = resolve_box_borders(style);
    let horiz_extra = pad_left + pad_right + borders.left.width_pt + borders.right.width_pt;
    let vert_extra = pad_top + pad_bottom + borders.top.width_pt + borders.bottom.width_pt;

    let mut raw_items = Vec::new();
    let inner_style = anonymous_wrapper_style(style);
    collect_blocks(children, &inner_style, 0.0, 0.0, None, None, &mut raw_items);

    let max_content_w = (avail_width - margin_left_pt - margin_right_pt - horiz_extra).max(1.0);
    let explicit_w = style
        .width
        .resolve(avail_width)
        .map(|w| match style.box_sizing {
            BoxSizing::ContentBox => w.max(0.0),
            BoxSizing::BorderBox => (w - horiz_extra).max(0.0),
        });
    let layout_w = explicit_w.unwrap_or(max_content_w).max(1.0);
    let blocks = layout_raw_items(raw_items, layout_w, mode, limits, diagnostics, text)?;

    let content_width_pt = if let Some(w) = explicit_w {
        w
    } else {
        blocks
            .iter()
            .flat_map(|b| b.lines.iter().map(|l| l.width_pt))
            .fold(0.0f32, f32::max)
    };

    let mut natural_content_h = 0.0f32;
    for (idx, b) in blocks.iter().enumerate() {
        let lines_h: f32 = b.lines.iter().map(|l| l.line_height_pt).sum();
        let bh = b.box_height_pt.unwrap_or(0.0).max(
            b.borders.top.width_pt
                + b.padding_top_pt
                + lines_h
                + b.padding_bottom_pt
                + b.borders.bottom.width_pt,
        );
        if idx > 0 {
            let prev = &blocks[idx - 1];
            natural_content_h += prev.margin_bottom_pt.max(b.margin_top_pt).max(0.0);
        } else {
            natural_content_h += b.margin_top_pt;
        }
        natural_content_h += bh;
        if idx + 1 == blocks.len() {
            natural_content_h += b.margin_bottom_pt;
        }
    }

    let explicit_h = match style.height {
        Dimension::Pt(h) => Some(match style.box_sizing {
            BoxSizing::ContentBox => h + vert_extra,
            BoxSizing::BorderBox => h.max(vert_extra),
        }),
        _ => None,
    };
    let border_box_width_pt = content_width_pt + horiz_extra;
    let border_box_height_pt = explicit_h
        .unwrap_or(natural_content_h + vert_extra)
        .max(0.0);

    Ok(LayoutInlineBox {
        outer_width_pt: margin_left_pt + border_box_width_pt + margin_right_pt,
        outer_height_pt: margin_top_pt + border_box_height_pt + margin_bottom_pt,
        border_box_width_pt,
        border_box_height_pt,
        margin_top_pt,
        margin_left_pt,
        padding_top_pt: pad_top,
        padding_left_pt: pad_left,
        content_width_pt,
        vertical_align: style.vertical_align,
        background_color: style.background_color,
        borders,
        border_radius_pt: style.border_radius_pt,
        opacity: style.opacity,
        blocks,
    })
}

fn resolve_units_and_fonts(
    pieces: &[InlinePiece],
    avail_width: f32,
    mode: CompatibilityMode,
    limits: &RenderLimits,
    diagnostics: &mut Vec<Diagnostic>,
    work: &mut TextWork<'_>,
) -> Result<Vec<ResolvedUnit>, RenderError> {
    let fonts = work.fonts;
    let mut units = Vec::new();
    let mut missing_reported = BTreeSet::new();

    for piece in pieces {
        let shared_style = Arc::new(piece.style.clone());
        let shared_href: Option<Arc<str>> = piece.href.as_deref().map(Arc::from);
        match &piece.content {
            InlineContent::HardBreak => {}
            InlineContent::Image { image, attrs } => {
                let resolved_box = resolve_replaced_box(
                    ReplacedContent::Image(image.clone()),
                    image.intrinsic_width_pt(),
                    image.intrinsic_height_pt(),
                    &shared_style,
                    attrs,
                    avail_width,
                );
                units.push(ResolvedUnit {
                    kind: ResolvedUnitKind::Replaced(resolved_box),
                    style: Arc::clone(&shared_style),
                    href: shared_href,
                });
            }
            InlineContent::Svg { svg, attrs } => {
                let picture =
                    Arc::new(svg.lower_with_limit(&shared_style, fonts, limits.max_svg_nodes)?);
                let (intr_w, intr_h) = svg.intrinsic_size_pt();
                let resolved_box = resolve_replaced_box(
                    ReplacedContent::Svg(picture),
                    intr_w,
                    intr_h,
                    &shared_style,
                    attrs,
                    avail_width,
                );
                units.push(ResolvedUnit {
                    kind: ResolvedUnitKind::Replaced(resolved_box),
                    style: Arc::clone(&shared_style),
                    href: shared_href,
                });
            }
            InlineContent::InlineBox { children } => {
                let inline_box = resolve_inline_box(
                    children,
                    &shared_style,
                    avail_width,
                    mode,
                    limits,
                    diagnostics,
                    work,
                )?;
                units.push(ResolvedUnit {
                    kind: ResolvedUnitKind::InlineBox(inline_box),
                    style: Arc::clone(&shared_style),
                    href: shared_href,
                });
            }
            InlineContent::Text(raw_text) => {
                let text = apply_text_transform(raw_text, shared_style.text_transform);
                let chain = fonts.fallback_chain(
                    &shared_style.font_family,
                    shared_style.font_weight,
                    shared_style.font_style,
                );
                if chain.is_empty() {
                    return Err(RenderError::new(
                        ErrorCode::MissingGlyph,
                        PipelineStage::Layout,
                        "font catalog is empty; cannot shape text",
                        diagnostics.clone(),
                    ));
                }

                for cluster in text.graphemes(true) {
                    let nfc_cluster: String = cluster.nfc().collect();
                    let chosen = select_cluster_font(&nfc_cluster, cluster, fonts, &chain);
                    let (chosen_text, font_id) = match chosen {
                        Some((text, id)) => (text, id),
                        None => {
                            for ch in nfc_cluster.chars() {
                                if fonts.find_glyph_font(ch, &chain).is_none()
                                    && missing_reported.insert(ch as u32)
                                {
                                    diagnostics.push(
                                        Diagnostic::new(
                                            DiagnosticKind::Error,
                                            "missing-glyph",
                                            PipelineStage::Layout,
                                            "font-glyph-coverage",
                                            format!(
                                                "no font in catalog contains a glyph for U+{:04X} ('{}')",
                                                ch as u32,
                                                ch.escape_default()
                                            ),
                                        )
                                        .with_affects_layout(true),
                                    );
                                }
                            }
                            if mode == CompatibilityMode::Strict {
                                return Err(RenderError::new(
                                    ErrorCode::MissingGlyph,
                                    PipelineStage::Layout,
                                    format!(
                                        "missing glyph for cluster '{}' in pinned font catalog",
                                        nfc_cluster.escape_default()
                                    ),
                                    diagnostics.clone(),
                                ));
                            }
                            (nfc_cluster, chain[0])
                        }
                    };

                    units.push(ResolvedUnit {
                        kind: ResolvedUnitKind::Cluster {
                            text: chosen_text,
                            font_id,
                        },
                        style: Arc::clone(&shared_style),
                        href: shared_href.clone(),
                    });
                }
            }
        }
    }

    Ok(units)
}

fn select_cluster_font(
    nfc: &str,
    original: &str,
    fonts: &FontCatalog,
    chain: &[FontId],
) -> Option<(String, FontId)> {
    for &id in chain {
        if let Some(face) = fonts.get(id)
            && nfc.chars().all(|c| face.has_glyph(c))
        {
            return Some((nfc.to_string(), id));
        }
    }
    if original != nfc {
        for &id in chain {
            if let Some(face) = fonts.get(id)
                && original.chars().all(|c| face.has_glyph(c))
            {
                return Some((original.to_string(), id));
            }
        }
    }
    None
}

fn wrap_resolved_units(
    units: &[ResolvedUnit],
    avail_width: f32,
    first_indent_pt: f32,
    block_style: &ComputedStyle,
    limits: &RenderLimits,
    diagnostics: &[Diagnostic],
    text: &mut TextWork<'_>,
) -> Result<Vec<LayoutLine>, RenderError> {
    let fonts = text.fonts;
    if units.is_empty() {
        return Ok(Vec::new());
    }

    let white_space = block_style.white_space;
    let strut = fonts
        .select_font(
            &block_style.font_family,
            block_style.font_weight,
            block_style.font_style,
        )
        .and_then(|font_id| fonts.get(font_id))
        .map(|face| LineStrut {
            ascent_pt: f32::from(face.ascender) * block_style.font_size_pt / 1000.0,
            descent_pt: f32::from(face.descender) * block_style.font_size_pt / 1000.0,
            line_height_pt: block_style.line_height.resolve_pt(block_style.font_size_pt),
        });
    let bidi = ParagraphLayout::new(units, block_style);
    let mut full_text = String::new();
    let mut unit_end_bytes = Vec::with_capacity(units.len());
    for u in units {
        match &u.kind {
            ResolvedUnitKind::Cluster { text, .. } => full_text.push_str(text),
            ResolvedUnitKind::Replaced(_) | ResolvedUnitKind::InlineBox(_) => {
                full_text.push('\u{FFFC}')
            }
        }
        unit_end_bytes.push(full_text.len());
    }

    let allow_soft_wrap = !matches!(white_space, WhiteSpace::NoWrap | WhiteSpace::Pre);
    let preserve_trailing_ws = matches!(white_space, WhiteSpace::Pre | WhiteSpace::PreWrap);

    let break_unit_indices: Vec<usize> = if allow_soft_wrap {
        let mut indices = Vec::new();
        for (byte_pos, opp) in linebreaks(&full_text) {
            if byte_pos == 0 {
                continue;
            }
            if matches!(opp, BreakOpportunity::Allowed | BreakOpportunity::Mandatory) {
                let idx = unit_end_bytes.partition_point(|&end| end < byte_pos);
                let boundary_idx = (idx + 1).min(units.len());
                if indices.last().copied() != Some(boundary_idx) {
                    indices.push(boundary_idx);
                }
            }
        }
        if indices.last().copied() != Some(units.len()) {
            indices.push(units.len());
        }
        indices
    } else {
        vec![units.len()]
    };

    let mut lines: Vec<LayoutLine> = Vec::new();
    let mut line_start = 0usize;
    let mut prev_end = 0usize;
    let cur_indent = |lines: &[LayoutLine]| -> f32 {
        if lines.is_empty() {
            first_indent_pt
        } else {
            0.0
        }
    };
    let line_avail = |lines: &[LayoutLine]| -> f32 {
        if lines.is_empty() {
            (avail_width - first_indent_pt).max(1.0)
        } else {
            avail_width
        }
    };

    for next_end in break_unit_indices {
        if next_end <= prev_end {
            continue;
        }
        if !allow_soft_wrap {
            let line = build_shaped_line(
                &units[line_start..next_end],
                fonts,
                true,
                cur_indent(&lines),
                &bidi,
                line_start,
                strut,
            );
            text.glyphs += line_glyph_count(&line);
            check_glyph_limit(text.glyphs, limits, diagnostics)?;
            lines.push(line);
            line_start = next_end;
            prev_end = next_end;
            continue;
        }

        let candidate_slice = trim_slice_end(&units[line_start..next_end], preserve_trailing_ws);
        let candidate_width = measure_units_width(candidate_slice, text);
        let max_w = line_avail(&lines);

        if line_start == prev_end {
            if candidate_width <= max_w + 1e-4 {
                prev_end = next_end;
            } else {
                let mut pos = line_start;
                while pos < next_end {
                    let cur_max_w = line_avail(&lines);
                    let mut fit_end = pos + 1;
                    while fit_end < next_end {
                        let w = measure_units_width(&units[pos..fit_end + 1], text);
                        if w <= cur_max_w + 1e-4 {
                            fit_end += 1;
                        } else {
                            break;
                        }
                    }
                    let slice = trim_slice_end(&units[pos..fit_end], preserve_trailing_ws);
                    let line = build_shaped_line(
                        slice,
                        fonts,
                        false,
                        cur_indent(&lines),
                        &bidi,
                        pos,
                        strut,
                    );
                    text.glyphs += line_glyph_count(&line);
                    check_glyph_limit(text.glyphs, limits, diagnostics)?;
                    lines.push(line);
                    pos = fit_end;
                    if !preserve_trailing_ws {
                        while pos < next_end && units[pos].is_space() {
                            pos += 1;
                        }
                    }
                }
                line_start = next_end;
                prev_end = next_end;
            }
        } else if candidate_width <= max_w + 1e-4 {
            prev_end = next_end;
        } else {
            let emit_slice = trim_slice_end(&units[line_start..prev_end], preserve_trailing_ws);
            let line = build_shaped_line(
                emit_slice,
                fonts,
                false,
                cur_indent(&lines),
                &bidi,
                line_start,
                strut,
            );
            text.glyphs += line_glyph_count(&line);
            check_glyph_limit(text.glyphs, limits, diagnostics)?;
            lines.push(line);

            line_start = prev_end;
            if !preserve_trailing_ws {
                while line_start < next_end && units[line_start].is_space() {
                    line_start += 1;
                }
            }
            if line_start >= next_end {
                prev_end = next_end;
                line_start = next_end;
                continue;
            }

            let single_slice = trim_slice_end(&units[line_start..next_end], preserve_trailing_ws);
            let next_max_w = line_avail(&lines);
            if measure_units_width(single_slice, text) > next_max_w + 1e-4 {
                let mut pos = line_start;
                while pos < next_end {
                    let cur_max_w = line_avail(&lines);
                    let mut fit_end = pos + 1;
                    while fit_end < next_end {
                        let w = measure_units_width(&units[pos..fit_end + 1], text);
                        if w <= cur_max_w + 1e-4 {
                            fit_end += 1;
                        } else {
                            break;
                        }
                    }
                    let slice = trim_slice_end(&units[pos..fit_end], preserve_trailing_ws);
                    let line = build_shaped_line(
                        slice,
                        fonts,
                        false,
                        cur_indent(&lines),
                        &bidi,
                        pos,
                        strut,
                    );
                    text.glyphs += line_glyph_count(&line);
                    check_glyph_limit(text.glyphs, limits, diagnostics)?;
                    lines.push(line);
                    pos = fit_end;
                    if !preserve_trailing_ws {
                        while pos < next_end && units[pos].is_space() {
                            pos += 1;
                        }
                    }
                }
                line_start = next_end;
                prev_end = next_end;
            } else {
                prev_end = next_end;
            }
        }
    }

    if line_start < units.len() {
        let slice = trim_slice_end(&units[line_start..], preserve_trailing_ws);
        if !slice.is_empty() {
            let line = build_shaped_line(
                slice,
                fonts,
                true,
                cur_indent(&lines),
                &bidi,
                line_start,
                strut,
            );
            text.glyphs += line_glyph_count(&line);
            check_glyph_limit(text.glyphs, limits, diagnostics)?;
            lines.push(line);
        }
    }
    if let Some(last) = lines.last_mut() {
        last.is_last_line = true;
    }

    Ok(lines)
}

fn line_glyph_count(line: &LayoutLine) -> usize {
    let run_g: usize = line.runs.iter().map(|r| r.glyphs.len()).sum();
    let svg_g: usize = line.svgs.iter().map(|s| s.picture.glyph_count()).sum();
    let box_g: usize = line
        .inline_boxes
        .iter()
        .flat_map(|b| &b.inline_box.blocks)
        .flat_map(|blk| &blk.lines)
        .map(line_glyph_count)
        .sum();
    run_g + svg_g + box_g
}

fn check_glyph_limit(
    total_glyphs: usize,
    limits: &RenderLimits,
    diagnostics: &[Diagnostic],
) -> Result<(), RenderError> {
    if total_glyphs > limits.max_glyphs {
        return Err(RenderError::new(
            ErrorCode::LimitExceeded,
            PipelineStage::Layout,
            format!(
                "shaped glyph count ({total_glyphs}) exceeds max_glyphs ({})",
                limits.max_glyphs
            ),
            diagnostics.to_vec(),
        ));
    }
    Ok(())
}

fn trim_slice_end(units: &[ResolvedUnit], preserve_ws: bool) -> &[ResolvedUnit] {
    if preserve_ws {
        return units;
    }
    let mut end = units.len();
    while end > 0 && units[end - 1].is_space() {
        end -= 1;
    }
    &units[..end]
}

#[allow(clippy::large_enum_variant)]
enum GroupedSegment {
    Text {
        font_id: FontId,
        style: Arc<ComputedStyle>,
        text: String,
        href: Option<Arc<str>>,
    },
    Replaced(ResolvedReplacedBox),
    InlineBox(LayoutInlineBox),
}

fn measure_units_width(units: &[ResolvedUnit], work: &mut TextWork<'_>) -> f32 {
    group_segments(units)
        .into_iter()
        .map(|seg| match seg {
            GroupedSegment::Text {
                font_id,
                style,
                text,
                ..
            } => work.width(font_id, style.font_size_pt, style.letter_spacing_pt, text),
            GroupedSegment::Replaced(rep) => rep.outer_width_pt(),
            GroupedSegment::InlineBox(ib) => ib.outer_width_pt,
        })
        .sum()
}

struct ParagraphLayout {
    base: unicode_bidi::Level,
    levels: Vec<unicode_bidi::Level>,
    unit_indices: Vec<usize>,
    align: TextAlign,
}

fn resolve_text_align(align: TextAlign, rtl: bool) -> TextAlign {
    match (align, rtl) {
        (TextAlign::Start, false) | (TextAlign::End, true) => TextAlign::Left,
        (TextAlign::Start, true) | (TextAlign::End, false) => TextAlign::Right,
        (other, _) => other,
    }
}

impl ParagraphLayout {
    fn new(units: &[ResolvedUnit], style: &ComputedStyle) -> Self {
        use crate::styles::TextDirection;
        use unicode_bidi::{Level, ParagraphBidiInfo};
        let needs_bidi = style.direction != TextDirection::Ltr
            || units.iter().any(|u| {
                !u.style.bidi_isolates.is_empty()
                    || match &u.kind {
                        ResolvedUnitKind::Cluster { text, .. } => crate::bidi::contains_rtl(text),
                        _ => false,
                    }
            });
        if !needs_bidi {
            return Self {
                base: Level::ltr(),
                levels: Vec::new(),
                unit_indices: Vec::new(),
                align: style.text_align,
            };
        }

        // Synthetic isolates participate only in bidi analysis, never in
        // line breaking, glyph selection or PDF text extraction.
        let mut logical = String::new();
        let mut offsets = Vec::with_capacity(units.len());
        let mut unit_indices = Vec::with_capacity(units.len());
        let mut active: &[Arc<TextDirection>] = &[];
        for unit in units {
            let path = &unit.style.bidi_isolates;
            let common = active
                .iter()
                .zip(path)
                .take_while(|(a, b)| Arc::ptr_eq(a, b))
                .count();
            for _ in common..active.len() {
                offsets.push(logical.len());
                logical.push('\u{2069}');
            }
            for dir in &path[common..] {
                offsets.push(logical.len());
                logical.push(match **dir {
                    TextDirection::Ltr => '\u{2066}',
                    TextDirection::Rtl => '\u{2067}',
                    TextDirection::Auto => '\u{2068}',
                });
            }
            active = path;
            unit_indices.push(offsets.len());
            offsets.push(logical.len());
            match &unit.kind {
                ResolvedUnitKind::Cluster { text, .. } => logical.push_str(text),
                _ => logical.push('\u{fffc}'),
            }
        }
        for _ in active {
            logical.push('\u{2069}');
        }
        let info = ParagraphBidiInfo::new(
            &logical,
            crate::bidi::base_level_from_direction(style.direction),
        );
        let base = info.paragraph_level;
        let levels = offsets.into_iter().map(|i| info.levels[i]).collect();
        let align = if base.is_rtl() && !style.text_align_explicit {
            TextAlign::Right
        } else {
            resolve_text_align(style.text_align, base.is_rtl())
        };
        Self {
            base,
            levels,
            unit_indices,
            align,
        }
    }

    fn segments(&self, units: &[ResolvedUnit], start: usize) -> Vec<(GroupedSegment, bool)> {
        if self.levels.is_empty() {
            return group_segments(units)
                .into_iter()
                .map(|s| (s, false))
                .collect();
        }
        if units.is_empty() {
            return Vec::new();
        }
        // Keep the isolate controls through L2 so adjacent isolates with
        // equal levels cannot merge into a single reversed run.
        let indices = &self.unit_indices[start..start + units.len()];
        let origin = indices[0];
        let mut levels = self.levels[origin..=indices[units.len() - 1]].to_vec();
        // UAX #9 L1 resets trailing whitespace after wrapping.
        for (unit, index) in units.iter().zip(indices).rev() {
            if !matches!(&unit.kind, ResolvedUnitKind::Cluster{text,..} if text.chars().all(char::is_whitespace))
            {
                break;
            }
            levels[index - origin] = self.base;
        }
        let mut result = Vec::new();
        let order = unicode_bidi::BidiInfo::reorder_visual(&levels);
        let mut i = 0;
        while i < order.len() {
            let first = order[i];
            let rtl = levels[first].is_rtl();
            let mut last = first;
            i += 1;
            while i < order.len()
                && levels[order[i]] == levels[first]
                && last.abs_diff(order[i]) == 1
            {
                last = order[i];
                i += 1;
            }
            // Shape logical text, reversing only the order of styled segments.
            let lo = indices.partition_point(|&idx| idx < origin + first.min(last));
            let hi = indices.partition_point(|&idx| idx <= origin + first.max(last));
            let mut grouped = group_segments(&units[lo..hi]);
            if rtl {
                grouped.reverse();
            }
            result.extend(grouped.into_iter().map(|s| (s, rtl)));
        }
        result
    }
}

#[derive(Clone, Copy)]
struct LineStrut {
    ascent_pt: f32,
    descent_pt: f32,
    line_height_pt: f32,
}

fn build_shaped_line(
    units: &[ResolvedUnit],
    fonts: &FontCatalog,
    is_last_line: bool,
    x_indent_pt: f32,
    bidi: &ParagraphLayout,
    start: usize,
    strut: Option<LineStrut>,
) -> LayoutLine {
    let mut runs = Vec::new();
    let mut raw_replaced: Vec<(f32, ResolvedReplacedBox)> = Vec::new();
    let mut raw_boxes: Vec<(f32, LayoutInlineBox)> = Vec::new();
    let mut width_pt = x_indent_pt;
    let mut text_line_height_pt = 0.0f32;
    let mut ascent_pt = 0.0f32;
    let mut descent_pt = 0.0f32;
    let mut max_rep_outer_h = 0.0f32;
    let mut has_replaced = false;
    let mut max_baseline_replaced_h = 0.0f32;
    let text_align = bidi.align;
    for (seg, is_rtl) in bidi.segments(units, start) {
        match seg {
            GroupedSegment::Text {
                font_id,
                style,
                text,
                href,
            } => {
                let lh = style.line_height.resolve_pt(style.font_size_pt);
                text_line_height_pt = text_line_height_pt.max(lh);
                if let Some(face) = fonts.get(font_id) {
                    let asc = f32::from(face.ascender) * style.font_size_pt / 1000.0;
                    let desc = f32::from(face.descender) * style.font_size_pt / 1000.0;
                    ascent_pt = ascent_pt.max(asc);
                    descent_pt = descent_pt.min(desc);
                }
                let mut run = shape_run(
                    font_id,
                    &style,
                    text,
                    href.as_deref().map(str::to_owned),
                    is_rtl,
                    fonts,
                );
                run.x_offset_pt = width_pt;
                width_pt += run.width_pt;
                runs.push(run);
            }
            GroupedSegment::Replaced(rep) => {
                if !rep.is_block
                    && !matches!(
                        rep.vertical_align,
                        VerticalAlign::Top | VerticalAlign::Bottom
                    )
                {
                    has_replaced = true;
                    max_baseline_replaced_h = max_baseline_replaced_h.max(rep.outer_height_pt());
                }
                let outer_h = rep.outer_height_pt();
                max_rep_outer_h = max_rep_outer_h.max(outer_h);
                if rep.is_block
                    || !matches!(
                        rep.vertical_align,
                        VerticalAlign::Top | VerticalAlign::Bottom
                    )
                {
                    ascent_pt = ascent_pt.max(outer_h);
                }
                let start_x = width_pt;
                width_pt += rep.outer_width_pt();
                raw_replaced.push((start_x, rep));
            }
            GroupedSegment::InlineBox(ib) => {
                let outer_h = ib.outer_height_pt;
                max_rep_outer_h = max_rep_outer_h.max(outer_h);
                if !matches!(
                    ib.vertical_align,
                    VerticalAlign::Top | VerticalAlign::Bottom
                ) {
                    ascent_pt = ascent_pt.max(outer_h);
                }
                let start_x = width_pt;
                width_pt += ib.outer_width_pt;
                raw_boxes.push((start_x, ib));
            }
        }
    }

    let content_height = (ascent_pt - descent_pt).max(1.0);
    let has_non_text = !raw_replaced.is_empty() || !raw_boxes.is_empty();
    let (line_height_pt, baseline_from_top) = if runs.is_empty() && has_replaced {
        // CSS 2.1 §10.8.1: inline replaced elements sit on the baseline above the
        // containing block's zero-width strut (descender + half-leading).
        if let Some(s) = strut {
            let strut_content_h = (s.ascent_pt - s.descent_pt).max(1.0);
            let strut_half_leading = (s.line_height_pt - strut_content_h) * 0.5;
            let strut_above = s.ascent_pt + strut_half_leading;
            let strut_below = (-s.descent_pt + strut_half_leading).max(0.0);
            let max_above = strut_above.max(max_baseline_replaced_h);
            ascent_pt = ascent_pt.max(s.ascent_pt);
            descent_pt = descent_pt.min(s.descent_pt);
            (
                (max_above + strut_below)
                    .max(s.line_height_pt)
                    .max(max_rep_outer_h)
                    .max(1.0),
                max_above,
            )
        } else {
            let lh = max_rep_outer_h.max(1.0);
            let leading_top = ((lh - content_height) * 0.5).max(0.0);
            (lh, leading_top + ascent_pt)
        }
    } else if runs.is_empty() && has_non_text {
        let lh = max_rep_outer_h.max(1.0);
        let leading_top = ((lh - content_height) * 0.5).max(0.0);
        (lh, leading_top + ascent_pt)
    } else if !has_non_text {
        let lh = if text_line_height_pt == 0.0 {
            14.0
        } else {
            text_line_height_pt
        };
        let leading_top = ((lh - content_height) * 0.5).max(0.0);
        (lh, leading_top + ascent_pt)
    } else {
        let lh = text_line_height_pt
            .max(content_height)
            .max(max_rep_outer_h)
            .max(14.0);
        let leading_top = ((lh - content_height) * 0.5).max(0.0);
        (lh, leading_top + ascent_pt)
    };

    let mut images = Vec::new();
    let mut svgs = Vec::new();
    for (outer_x, rep) in raw_replaced {
        let outer_h = rep.outer_height_pt();
        let outer_top = match rep.vertical_align {
            VerticalAlign::Top => 0.0,
            VerticalAlign::Bottom => (line_height_pt - outer_h).max(0.0),
            _ => (baseline_from_top - outer_h).max(0.0),
        };
        let border_box_x_offset_pt = outer_x + rep.margin_left_pt;
        let border_box_y_offset_pt = outer_top + rep.margin_top_pt;
        let x_offset_pt = border_box_x_offset_pt + rep.borders.left.width_pt + rep.pad_left_pt;
        let y_offset_pt = border_box_y_offset_pt + rep.borders.top.width_pt + rep.pad_top_pt;
        let border_box_width_pt = rep.border_box_width_pt();
        let border_box_height_pt = rep.border_box_height_pt();
        match rep.content {
            ReplacedContent::Image(image) => images.push(InlineImagePlacement {
                x_offset_pt,
                y_offset_pt,
                width_pt: rep.content_width_pt,
                height_pt: rep.content_height_pt,
                border_box_x_offset_pt,
                border_box_y_offset_pt,
                border_box_width_pt,
                border_box_height_pt,
                background_color: rep.background_color,
                borders: rep.borders,
                border_radius_pt: rep.border_radius_pt,
                opacity: rep.opacity,
                image,
            }),
            ReplacedContent::Svg(picture) => svgs.push(InlineSvgPlacement {
                x_offset_pt,
                y_offset_pt,
                width_pt: rep.content_width_pt,
                height_pt: rep.content_height_pt,
                border_box_x_offset_pt,
                border_box_y_offset_pt,
                border_box_width_pt,
                border_box_height_pt,
                background_color: rep.background_color,
                borders: rep.borders,
                border_radius_pt: rep.border_radius_pt,
                opacity: rep.opacity,
                picture,
            }),
        }
    }

    let mut inline_boxes = Vec::new();
    for (outer_x, ib) in raw_boxes {
        let outer_h = ib.outer_height_pt;
        let y_offset_pt = match ib.vertical_align {
            VerticalAlign::Top => 0.0,
            VerticalAlign::Middle => ((line_height_pt - outer_h) * 0.5).max(0.0),
            VerticalAlign::Bottom => (line_height_pt - outer_h).max(0.0),
            VerticalAlign::Baseline => (baseline_from_top - outer_h).max(0.0),
        };
        inline_boxes.push(InlineBoxPlacement {
            x_offset_pt: outer_x,
            y_offset_pt,
            inline_box: ib,
        });
    }

    LayoutLine {
        runs,
        images,
        svgs,
        inline_boxes,
        width_pt,
        line_height_pt,
        ascent_pt,
        descent_pt,
        text_align,
        is_last_line,
        x_indent_pt,
    }
}

fn group_segments(units: &[ResolvedUnit]) -> Vec<GroupedSegment> {
    let mut segments: Vec<GroupedSegment> = Vec::new();
    for u in units {
        match &u.kind {
            ResolvedUnitKind::Cluster { text, font_id } => {
                if let Some(GroupedSegment::Text {
                    font_id: prev_fid,
                    style: prev_style,
                    text: prev_text,
                    href: prev_href,
                }) = segments.last_mut()
                    && *prev_fid == *font_id
                    && (Arc::ptr_eq(prev_style, &u.style)
                        || ((prev_style.font_size_pt - u.style.font_size_pt).abs() < 1e-4
                            && prev_style.color == u.style.color
                            && prev_style.line_height == u.style.line_height
                            && prev_style.font_style == u.style.font_style
                            && prev_style.text_decoration == u.style.text_decoration
                            && prev_style.vertical_shift == u.style.vertical_shift
                            && (prev_style.letter_spacing_pt - u.style.letter_spacing_pt).abs()
                                < 1e-4
                            && (prev_style.opacity - u.style.opacity).abs() < 1e-4))
                    && *prev_href == u.href
                {
                    prev_text.push_str(text);
                } else {
                    segments.push(GroupedSegment::Text {
                        font_id: *font_id,
                        style: Arc::clone(&u.style),
                        text: text.clone(),
                        href: u.href.clone(),
                    });
                }
            }
            ResolvedUnitKind::Replaced(rep) => {
                segments.push(GroupedSegment::Replaced(rep.clone()));
            }
            ResolvedUnitKind::InlineBox(ib) => {
                segments.push(GroupedSegment::InlineBox(ib.clone()));
            }
        }
    }
    segments
}

fn shape_buffer(face: &FontFaceData, text: &str, is_rtl: bool) -> Option<harfrust::Buffer> {
    let shaper = harfrust::ShaperFont::new(face.skrifa_font());
    let mut buffer = harfrust::Buffer::new();
    buffer.push_str(text);
    buffer.set_direction(if is_rtl {
        harfrust::Direction::RightToLeft
    } else {
        harfrust::Direction::LeftToRight
    });
    buffer.guess_segment_properties();
    harfrust::shape(&shaper, &mut buffer, harfrust::ShapeOptions::default()).ok()?;
    Some(buffer)
}

fn shape_run(
    font_id: FontId,
    style: &ComputedStyle,
    text: String,
    href: Option<String>,
    is_rtl: bool,
    fonts: &FontCatalog,
) -> ShapedRun {
    let synthetic_oblique = fonts.needs_synthetic_oblique(font_id, style.font_style);
    let Some(face_data) = fonts.get(font_id) else {
        return ShapedRun {
            font_id,
            font_size_pt: style.font_size_pt,
            color: style.color,
            x_offset_pt: 0.0,
            width_pt: 0.0,
            glyphs: Vec::new(),
            text,
            text_decoration: style.text_decoration,
            vertical_shift: style.vertical_shift,
            opacity: style.opacity,
            href,
            synthetic_oblique,
        };
    };

    let Some(buffer) = shape_buffer(face_data, &text, is_rtl) else {
        return ShapedRun {
            font_id,
            font_size_pt: style.font_size_pt,
            color: style.color,
            x_offset_pt: 0.0,
            width_pt: 0.0,
            glyphs: Vec::new(),
            text,
            text_decoration: style.text_decoration,
            vertical_shift: style.vertical_shift,
            opacity: style.opacity,
            href,
            synthetic_oblique,
        };
    };

    let infos = buffer.glyph_infos();
    let positions = buffer.glyph_positions();
    let scale = style.font_size_pt / f32::from(face_data.units_per_em);
    let letter_spacing = style.letter_spacing_pt;

    // Build sorted unique cluster byte offsets so RTL runs (whose shaped glyph
    // infos have descending cluster indices) slice logical text accurately.
    let mut cluster_offsets: Vec<usize> = infos
        .iter()
        .map(|info| (info.cluster as usize).min(text.len()))
        .collect();
    cluster_offsets.sort_unstable();
    cluster_offsets.dedup();

    let mut glyphs = Vec::with_capacity(infos.len());
    let mut width_pt = 0.0f32;
    let mut i = 0usize;
    while i < infos.len() {
        let cluster_start = (infos[i].cluster as usize).min(text.len());
        let mut group_end = i + 1;
        while group_end < infos.len()
            && (infos[group_end].cluster as usize).min(text.len()) == cluster_start
        {
            group_end += 1;
        }
        let cluster_end = match cluster_offsets.binary_search(&cluster_start) {
            Ok(pos) if pos + 1 < cluster_offsets.len() => cluster_offsets[pos + 1],
            _ => text.len(),
        };
        let cluster_str = text.get(cluster_start..cluster_end).unwrap_or("");
        let glyph_count = group_end - i;
        let cluster_chars: Vec<char> = cluster_str.chars().collect();

        for offset in 0..glyph_count {
            let idx = i + offset;
            let mut x_adv = positions[idx].x_advance as f32 * scale;
            if offset + 1 == glyph_count {
                x_adv += letter_spacing;
            }
            let y_adv = positions[idx].y_advance as f32 * scale;
            let x_off = positions[idx].x_offset as f32 * scale;
            let y_off = positions[idx].y_offset as f32 * scale;
            width_pt += x_adv;

            let unicode = if glyph_count == cluster_chars.len() {
                cluster_chars[offset].to_string()
            } else if offset == 0 {
                cluster_str.to_string()
            } else {
                String::new()
            };

            glyphs.push(ShapedGlyph {
                glyph_id: infos[idx].glyph_id as u16,
                x_advance_pt: x_adv,
                y_advance_pt: y_adv,
                x_offset_pt: x_off,
                y_offset_pt: y_off,
                unicode,
            });
        }
        i = group_end;
    }

    ShapedRun {
        font_id,
        font_size_pt: style.font_size_pt,
        color: style.color,
        x_offset_pt: 0.0,
        width_pt,
        glyphs,
        text,
        text_decoration: style.text_decoration,
        vertical_shift: style.vertical_shift,
        opacity: style.opacity,
        href,
        synthetic_oblique,
    }
}
