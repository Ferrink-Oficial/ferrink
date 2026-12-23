//! Stage 5: Pagination, box/table geometry placement, vertical fragmentation, and `@page` margin counters.

use std::collections::BTreeSet;
use std::sync::Arc;

use crate::assets::DecodedImage;
use crate::diagnostics::{
    CompatibilityMode, Diagnostic, DiagnosticKind, ErrorCode, PipelineStage, RenderError,
};
use crate::fonts::FontCatalog;
use crate::layout::{
    LayoutBlock, LayoutColumns, LayoutDocument, LayoutLine, LayoutTable, LayoutTableCell,
    LayoutTableRow, ResolvedBorderEdge, ResolvedBorders, shape_margin_box_line,
};
use crate::options::RenderLimits;
use crate::styles::{
    BorderCollapse, BorderStyle, BreakValue, Color, PageMarginBoxStyle, PageMarginContentPart,
    TextAlign, VerticalAlign,
};
use crate::svg::SvgPicture;

/// A filled rectangle on a page (coordinates relative to page top-left).
#[derive(Debug, Clone, PartialEq)]
pub struct PositionedRect {
    pub x_pt: f32,
    pub y_top_pt: f32,
    pub width_pt: f32,
    pub height_pt: f32,
    pub color: Color,
    pub border_radius_pt: f32,
    pub opacity: f32,
}

/// A stroked border segment on a page (coordinates relative to page top-left).
#[derive(Debug, Clone, PartialEq)]
pub struct PositionedStroke {
    pub x1_pt: f32,
    pub y1_top_pt: f32,
    pub x2_pt: f32,
    pub y2_top_pt: f32,
    pub width_pt: f32,
    pub style: BorderStyle,
    pub color: Color,
    pub opacity: f32,
}

/// A uniform rounded border rectangle on a page (coordinates relative to page top-left).
#[derive(Debug, Clone, PartialEq)]
pub struct PositionedRoundedBorder {
    pub x_pt: f32,
    pub y_top_pt: f32,
    pub width_pt: f32,
    pub height_pt: f32,
    pub border_radius_pt: f32,
    pub width: f32,
    pub style: BorderStyle,
    pub color: Color,
    pub opacity: f32,
}

/// Provenance of repeated page-margin text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MarginArtifact {
    Header,
    Footer,
}

/// A single positioned line fragment on a page (coordinates relative to page top-left).
#[derive(Debug, Clone, PartialEq)]
pub struct PositionedLine {
    pub x_pt: f32,
    pub y_top_pt: f32,
    pub available_width_pt: f32,
    pub line: LayoutLine,
    pub margin_artifact: Option<MarginArtifact>,
}

/// A positioned raster image fragment on a page (coordinates relative to page top-left).
#[derive(Debug, Clone, PartialEq)]
pub struct PositionedImage {
    pub x_pt: f32,
    pub y_top_pt: f32,
    pub width_pt: f32,
    pub height_pt: f32,
    pub image: Arc<DecodedImage>,
}

/// A positioned vector SVG fragment on a page (coordinates relative to page top-left).
#[derive(Debug, Clone, PartialEq)]
pub struct PositionedSvg {
    pub x_pt: f32,
    pub y_top_pt: f32,
    pub width_pt: f32,
    pub height_pt: f32,
    pub picture: Arc<SvgPicture>,
}

/// Target of a clickable PDF hyperlink annotation.
#[derive(Debug, Clone, Eq, PartialEq)]
pub enum LinkTarget {
    Uri(String),
    Internal(String),
}

/// A positioned clickable link region on a page (coordinates relative to page top-left).
#[derive(Debug, Clone, PartialEq)]
pub struct PositionedLink {
    pub x_pt: f32,
    pub y_top_pt: f32,
    pub width_pt: f32,
    pub height_pt: f32,
    pub target: LinkTarget,
}

/// Named internal destination resolving `#id` links.
#[derive(Debug, Clone, PartialEq)]
pub struct NamedDestination {
    pub id: String,
    pub page_index: usize,
    pub y_top_pt: f32,
}

/// Outline bookmark generated from an HTML heading (`<h1>`–`<h6>`).
#[derive(Debug, Clone, PartialEq)]
pub struct BookmarkEntry {
    pub level: u8,
    pub title: String,
    pub page_index: usize,
    pub y_top_pt: f32,
}

/// A single page fragment.
#[derive(Debug, Clone, PartialEq)]
pub struct PageFragment {
    pub page_index: usize,
    pub width_pt: f32,
    pub height_pt: f32,
    pub fills: Vec<PositionedRect>,
    pub strokes: Vec<PositionedStroke>,
    pub rounded_borders: Vec<PositionedRoundedBorder>,
    pub lines: Vec<PositionedLine>,
    pub images: Vec<PositionedImage>,
    pub svgs: Vec<PositionedSvg>,
    pub links: Vec<PositionedLink>,
}

/// Stage 5 intermediate representation snapshot.
#[derive(Debug, Clone, PartialEq)]
pub struct PaginatedDocument {
    pub title: Option<String>,
    pub author: Option<String>,
    pub subject: Option<String>,
    pub keywords: Vec<String>,
    pub lang: Option<String>,
    pub pages: Vec<PageFragment>,
    /// Explicit PDF page labels, when all printed page counters agree.
    pub page_labels: Option<Vec<String>>,
    pub destinations: Vec<NamedDestination>,
    pub bookmarks: Vec<BookmarkEntry>,
}

#[derive(Default)]
struct NavRecorder {
    seen_dests: BTreeSet<String>,
    destinations: Vec<NamedDestination>,
    bookmarks: Vec<BookmarkEntry>,
}

impl NavRecorder {
    fn record_id(&mut self, id: &str, page_index: usize, y_top_pt: f32) {
        if self.seen_dests.insert(id.to_string()) {
            self.destinations.push(NamedDestination {
                id: id.to_string(),
                page_index,
                y_top_pt,
            });
        }
    }

    fn record_block(&mut self, block: &LayoutBlock, page_index: usize, y_top_pt: f32) {
        let y_top_pt = y_top_pt + block.relative_offset_pt.1;
        for id in &block.anchor_ids {
            self.record_id(id, page_index, y_top_pt);
        }
        if let Some((level, title)) = &block.heading {
            self.bookmarks.push(BookmarkEntry {
                level: *level,
                title: title.clone(),
                page_index,
                y_top_pt,
            });
        }
    }

    fn record_table_row(&mut self, row: &LayoutTableRow, page_index: usize, y_top_pt: f32) {
        for cell in &row.cells {
            for id in &cell.anchor_ids {
                self.record_id(id, page_index, y_top_pt);
            }
        }
    }
}

/// Fragments a [`LayoutDocument`] into bounded pages, places boxes and tables, and renders
/// `@page` margin boxes with `counter(page)` and `counter(pages)`.
pub fn paginate_document(
    layout: &LayoutDocument,
    fonts: &FontCatalog,
    mode: CompatibilityMode,
    limits: &RenderLimits,
    diagnostics: &mut Vec<Diagnostic>,
) -> Result<PaginatedDocument, RenderError> {
    paginate_document_with_cancel(layout, fonts, mode, limits, None, diagnostics)
}

/// Same as [`paginate_document`], checking `cancel` cooperatively during pagination.
pub(crate) fn paginate_document_with_cancel(
    layout: &LayoutDocument,
    fonts: &FontCatalog,
    mode: CompatibilityMode,
    limits: &RenderLimits,
    cancel: Option<&crate::options::CancelToken>,
    diagnostics: &mut Vec<Diagnostic>,
) -> Result<PaginatedDocument, RenderError> {
    let content_top = layout.content_top_pt;
    let content_bottom_limit = layout.page_height_pt - layout.content_bottom_pt;
    let content_right_limit = layout.page_width_pt - layout.content_right_pt;
    let valid_page = [
        layout.page_width_pt,
        layout.page_height_pt,
        content_top,
        layout.content_bottom_pt,
        layout.content_left_pt,
        layout.content_right_pt,
    ]
    .into_iter()
    .all(|value| value.is_finite() && value >= 0.0);
    if !valid_page
        || content_bottom_limit <= content_top
        || content_right_limit <= layout.content_left_pt
    {
        return Err(RenderError::new(
            ErrorCode::InvalidInput,
            PipelineStage::Fragmentation,
            "the page size and margins must define a nonempty content area",
            diagnostics.to_vec(),
        ));
    }
    if limits.max_pages == 0 {
        return Err(RenderError::new(
            ErrorCode::LimitExceeded,
            PipelineStage::Fragmentation,
            "page count exceeds max_pages (0)",
            diagnostics.to_vec(),
        ));
    }

    let mut pages = vec![PageFragment {
        page_index: 0,
        width_pt: layout.page_width_pt,
        height_pt: layout.page_height_pt,
        fills: Vec::new(),
        strokes: Vec::new(),
        rounded_borders: Vec::new(),
        lines: Vec::new(),
        images: Vec::new(),
        svgs: Vec::new(),
        links: Vec::new(),
    }];
    let mut nav = NavRecorder::default();

    let mut cur_y = content_top;
    let mut glyphs_remaining = limits.max_glyphs.saturating_sub(layout.total_glyphs);
    let heights: Vec<_> = layout.blocks.iter().map(block_height).collect();
    let mut keep_heights = heights.clone();
    for index in (1..layout.blocks.len()).rev() {
        let current = &layout.blocks[index - 1];
        let next = &layout.blocks[index];
        if avoided_boundary(current.break_after, next.break_before) {
            keep_heights[index - 1] +=
                adjoining_margin(current.margin_bottom_pt, next.margin_top_pt)
                    + keep_heights[index];
        }
    }
    let capacity = content_bottom_limit - content_top;

    for (index, block) in layout.blocks.iter().enumerate() {
        if let Some(token) = cancel
            && index % 16 == 0
        {
            token.check(PipelineStage::Fragmentation)?;
        }
        let previous = index.checked_sub(1).map(|i| &layout.blocks[i]);
        let after = previous.map_or(BreakValue::Auto, |block| block.break_after);
        let occupied = cur_y > content_top || page_has_content(pages.last().unwrap());
        let forced = occupied && forced_boundary(after, block.break_before);
        let gap = previous
            .filter(|_| occupied)
            .map_or(block.margin_top_pt, |prev| {
                adjoining_margin(prev.margin_bottom_pt, block.margin_top_pt)
            });
        let mut keep_height = if block.break_inside == BreakValue::Avoid {
            heights[index]
        } else {
            0.0
        };
        if let Some(next) = layout.blocks.get(index + 1)
            && avoided_boundary(block.break_after, next.break_before)
        {
            let next_breakable_text = !next.lines.is_empty()
                && next.break_inside != BreakValue::Avoid
                && next.break_after != BreakValue::Avoid
                && next.table.is_none()
                && next.columns.is_none();
            if next_breakable_text {
                let leading_height = minimum_block_start(next, heights[index + 1], capacity);
                let pair = heights[index]
                    + adjoining_margin(block.margin_bottom_pt, next.margin_top_pt)
                    + leading_height;
                if pair <= capacity + 1e-4 {
                    keep_height = keep_height.max(pair);
                }
            } else if keep_heights[index] <= capacity + 1e-4 {
                // Preserve the remaining suffix even if the full group did not fit
                // after a retained top margin or another forced boundary.
                keep_height = keep_heights[index];
            } else if heights[index + 1] > capacity + 1e-4 {
                // A short successor can move with its own suffix. Moving this
                // block first would only create an extra break before that suffix.
                let leading_height = minimum_block_start(next, heights[index + 1], capacity);
                let pair = heights[index]
                    + adjoining_margin(block.margin_bottom_pt, next.margin_top_pt)
                    + leading_height;
                if pair <= capacity + 1e-4 {
                    keep_height = keep_height.max(pair);
                }
            }
        }
        let move_group = keep_height > 0.0
            && keep_height <= capacity + 1e-4
            && cur_y + gap + keep_height > content_bottom_limit + 1e-4;
        if forced || (occupied && move_group) {
            push_new_page(&mut pages, layout, limits, diagnostics)?;
            cur_y = content_top;
            // The following box keeps its own margin at a forced break.
            if forced {
                cur_y += block.margin_top_pt;
            }
        } else {
            cur_y += gap;
        }
        let x_left = layout.content_left_pt + block.margin_left_pt;
        let nav_snap = begin_nav_block(&mut nav, &pages);
        nav.record_block(block, pages.len() - 1, cur_y);

        if let Some(table) = &block.table {
            paginate_table(
                table,
                x_left,
                content_top,
                content_bottom_limit,
                layout,
                limits,
                diagnostics,
                &mut pages,
                &mut cur_y,
                &mut glyphs_remaining,
                &mut nav,
            )?;
        } else if let Some(cols) = &block.columns {
            paginate_columns(
                block,
                cols,
                x_left,
                content_top,
                content_bottom_limit,
                layout,
                limits,
                diagnostics,
                &mut pages,
                &mut cur_y,
                &mut nav,
            )?;
        } else {
            paginate_block(
                block,
                heights[index],
                x_left,
                content_top,
                content_bottom_limit,
                layout,
                limits,
                diagnostics,
                &mut pages,
                &mut cur_y,
                &mut glyphs_remaining,
                &mut nav,
            )?;
        }
        finish_nav_block(
            &mut nav,
            &pages,
            nav_snap,
            content_top + block.relative_offset_pt.1,
        );
    }

    render_page_margin_boxes(
        layout,
        fonts,
        mode,
        limits,
        diagnostics,
        &mut pages,
        &mut glyphs_remaining,
    )?;

    // All fragments, including the margin boxes and annotations, share one
    // coordinate system. Side rules preserve width, so line breaks stay valid.
    for (index, page) in pages.iter_mut().enumerate() {
        let side = if index % 2 == 0 {
            layout.page_style.right_page
        } else {
            layout.page_style.left_page
        };
        if let Some((left, _)) = side {
            page.translate_x(left - layout.content_left_pt);
        }
        // Place stamps at the translated content origin without affecting flow.
        let left_margin = side.map_or(layout.content_left_pt, |(left, _)| left);
        for (fixed_index, block) in layout.fixed_blocks.iter().enumerate() {
            if let Some(token) = cancel
                && fixed_index % 16 == 0
            {
                token.check(PipelineStage::Fragmentation)?;
            }
            let Some((left, top)) = block
                .fixed_position_pt
                .filter(|(x, y)| x.is_finite() && y.is_finite() && *x >= 0. && *y >= 0.)
            else {
                return Err(RenderError::new(
                    ErrorCode::InvalidInput,
                    PipelineStage::Fragmentation,
                    "invalid fixed block coordinates",
                    diagnostics.to_vec(),
                ));
            };
            let Some(line) = block.lines.first().filter(|_| block.lines.len() == 1) else {
                return Err(RenderError::new(
                    ErrorCode::InvalidInput,
                    PipelineStage::Fragmentation,
                    "fixed block must contain exactly one line",
                    diagnostics.to_vec(),
                ));
            };
            if index > 0 {
                reserve_fragment_glyphs(
                    &mut glyphs_remaining,
                    line.runs.iter().map(|run| run.glyphs.len()).sum(),
                    diagnostics,
                )?;
            }
            emit_line_to_page(
                page,
                left_margin + left,
                content_top + top,
                line.width_pt,
                line,
            );
        }
    }

    let mut broken_first: Option<String> = None;
    for page in &mut pages {
        let mut keep = Vec::with_capacity(page.links.len());
        for link in std::mem::take(&mut page.links) {
            if let LinkTarget::Internal(id) = &link.target
                && !nav.seen_dests.contains(id)
            {
                diagnostics.push(
                    Diagnostic::new(
                        DiagnosticKind::Error,
                        "broken-internal-link",
                        PipelineStage::Fragmentation,
                        format!("#{id}"),
                        format!("internal link target '#{id}' does not match any element id"),
                    )
                    .with_affects_layout(false),
                );
                if broken_first.is_none() {
                    broken_first = Some(id.clone());
                }
                continue;
            }
            keep.push(link);
        }
        page.links = keep;
    }
    if mode == CompatibilityMode::Strict
        && let Some(id) = broken_first
    {
        return Err(RenderError::new(
            ErrorCode::UnsupportedFeature,
            PipelineStage::Fragmentation,
            format!("internal link target '#{id}' does not match any element id"),
            diagnostics.clone(),
        ));
    }

    Ok(PaginatedDocument {
        title: layout.title.clone(),
        author: layout.author.clone(),
        subject: layout.subject.clone(),
        keywords: layout.keywords.clone(),
        lang: layout.lang.clone(),
        page_labels: infer_page_labels(&layout.page_style, pages.len()),
        pages,
        destinations: nav.destinations,
        bookmarks: nav.bookmarks,
    })
}

fn forced_boundary(after: BreakValue, before: BreakValue) -> bool {
    after == BreakValue::Page || before == BreakValue::Page
}

fn avoided_boundary(after: BreakValue, before: BreakValue) -> bool {
    !forced_boundary(after, before) && (after == BreakValue::Avoid || before == BreakValue::Avoid)
}

fn adjoining_margin(after: f32, before: f32) -> f32 {
    after.max(before).max(0.0) + after.min(before).min(0.0)
}

// Adjacent flex item margins never collapse. The gutter only exists
// between items that share a page.
fn item_gap(parent: &LayoutBlock, before: &LayoutBlock, after: &LayoutBlock) -> f32 {
    if let Some(gap) = parent.flex_gap_pt {
        before.margin_bottom_pt + gap + after.margin_top_pt
    } else {
        adjoining_margin(before.margin_bottom_pt, after.margin_top_pt)
    }
}

fn collapsed_edge_half_width(table: &LayoutTable, edge_index: usize) -> f32 {
    if table.border_collapse != BorderCollapse::Collapse {
        return 0.0;
    }
    table
        .h_borders
        .get(edge_index)
        .map(|row| row.iter().map(|seg| seg.width_pt * 0.5).fold(0.0, f32::max))
        .unwrap_or(0.0)
}

fn block_height(block: &LayoutBlock) -> f32 {
    if block.grid_row {
        return block
            .children
            .iter()
            .map(|c| c.margin_top_pt + block_height(c) + c.margin_bottom_pt)
            .fold(0., f32::max);
    }
    if let Some(table) = &block.table {
        let rows_h: f32 = table.rows.iter().map(|row| row.height_pt).sum();
        let v_spacing = if table.border_collapse == BorderCollapse::Separate {
            table.border_spacing_pt * ((table.rows.len() + 1) as f32)
        } else {
            0.0
        };
        let collapse_outer = collapsed_edge_half_width(table, 0)
            + collapsed_edge_half_width(table, table.rows.len());
        return rows_h + v_spacing + collapse_outer;
    }
    if let Some(cols) = &block.columns {
        let total_inner: f32 = cols.blocks.iter().map(block_height).sum();
        let approx_h = if cols.column_count > 1 {
            total_inner / (cols.column_count as f32)
        } else {
            total_inner
        };
        return block.borders.top.width_pt
            + block.padding_top_pt
            + approx_h
            + block.padding_bottom_pt
            + block.borders.bottom.width_pt;
    }
    if !block.children.is_empty() {
        let pad_top = block.borders.top.width_pt + block.padding_top_pt;
        let pad_bottom = block.borders.bottom.width_pt + block.padding_bottom_pt;
        let mut inner_h = 0.0f32;
        for (i, ch) in block.children.iter().enumerate() {
            let gap = if i == 0 {
                if pad_top > 0.0 || block.flex_gap_pt.is_some() {
                    ch.margin_top_pt
                } else {
                    0.0
                }
            } else {
                item_gap(block, &block.children[i - 1], ch)
            };
            inner_h += gap + block_height(ch);
        }
        if (pad_bottom > 0.0 || block.flex_gap_pt.is_some())
            && let Some(last) = block.children.last()
        {
            inner_h += last.margin_bottom_pt;
        }
        return block
            .box_height_pt
            .unwrap_or(0.0)
            .max(pad_top + inner_h + pad_bottom);
    }
    let lines: f32 = block.lines.iter().map(|line| line.line_height_pt).sum();
    block.box_height_pt.unwrap_or(0.0).max(
        block.borders.top.width_pt
            + block.padding_top_pt
            + lines
            + block.padding_bottom_pt
            + block.borders.bottom.width_pt,
    )
}

fn minimum_block_start(block: &LayoutBlock, full_height: f32, capacity: f32) -> f32 {
    if block.table.is_some()
        || block.columns.is_some()
        || (block.break_inside == BreakValue::Avoid && full_height <= capacity + 1e-4)
    {
        return full_height;
    }
    if !block.children.is_empty() {
        let pad_top = block.borders.top.width_pt + block.padding_top_pt;
        let first = &block.children[0];
        let first_h = block_height(first);
        let first_min = minimum_block_start(first, first_h, capacity);
        let lead = pad_top
            + if pad_top > 0.0 || block.flex_gap_pt.is_some() {
                first.margin_top_pt
            } else {
                0.0
            }
            + first_min;
        return if lead <= capacity + 1e-4 {
            lead
        } else {
            full_height
        };
    }
    if block.lines.is_empty() {
        return full_height;
    }
    let min_lines = block.orphans.max(1).min(block.lines.len());
    let orphan_h: f32 = block.lines[..min_lines]
        .iter()
        .map(|line| line.line_height_pt)
        .sum();
    let start_h = block.borders.top.width_pt + block.padding_top_pt + orphan_h;
    if start_h <= capacity + 1e-4 {
        start_h
    } else {
        block.borders.top.width_pt + block.padding_top_pt + block.lines[0].line_height_pt
    }
}

#[allow(clippy::too_many_arguments)]
fn paginate_block(
    block: &LayoutBlock,
    box_height: f32,
    x: f32,
    top: f32,
    bottom: f32,
    layout: &LayoutDocument,
    limits: &RenderLimits,
    diagnostics: &[Diagnostic],
    pages: &mut Vec<PageFragment>,
    y: &mut f32,
    glyphs_remaining: &mut usize,
    nav: &mut NavRecorder,
) -> Result<(), RenderError> {
    if block.grid_row {
        let page = pages.len() - 1;
        if *y + box_height > bottom + 1e-4 {
            return Err(indivisible_error(
                diagnostics,
                "Horizontal row cannot fit on one page",
            ));
        }
        for child in &block.children {
            let mut cy = *y + child.margin_top_pt;
            nav.record_block(child, page, cy);
            paginate_block(
                child,
                block_height(child),
                x + child.margin_left_pt,
                top,
                bottom,
                layout,
                limits,
                diagnostics,
                pages,
                &mut cy,
                glyphs_remaining,
                nav,
            )?;
            if pages.len() != page + 1 {
                return Err(indivisible_error(
                    diagnostics,
                    "Horizontal items cannot cross a page boundary",
                ));
            }
        }
        *y += box_height;
        return Ok(());
    }
    if !block.children.is_empty() {
        return paginate_container_block(
            block,
            x,
            top,
            bottom,
            layout,
            limits,
            diagnostics,
            pages,
            y,
            glyphs_remaining,
            nav,
        );
    }
    let (dx, dy) = block.relative_offset_pt;
    let x = x + dx;
    let mut next = 0;
    let mut prefix = block.borders.top.width_pt + block.padding_top_pt;
    let mut suffix = (box_height
        - prefix
        - block
            .lines
            .iter()
            .map(|line| line.line_height_pt)
            .sum::<f32>())
    .max(0.0);
    let mut first = true;
    let mut marker_emitted = false;
    let text_x = x + block.borders.left.width_pt + block.padding_left_pt;
    let capacity = bottom - top;

    if block
        .lines
        .iter()
        .any(|line| line.line_height_pt > capacity + 1e-4)
    {
        return Err(RenderError::new(
            ErrorCode::UnsupportedFeature,
            PipelineStage::Fragmentation,
            "block contains an indivisible line taller than the page area",
            diagnostics.to_vec(),
        ));
    }

    loop {
        let page_occupied = *y > top + 1e-4 || page_has_content(pages.last().unwrap());
        // Apply CSS `orphans` / `widows` when splitting text lines across pages.
        if !block.lines.is_empty() && next < block.lines.len() && prefix <= capacity + 1e-4 {
            let remaining_lines = block.lines.len() - next;
            let avail_for_lines = (bottom - *y - prefix).max(0.0);
            let mut fit_count = 0usize;
            let mut acc_h = 0.0f32;
            while fit_count < remaining_lines {
                let lh = block.lines[next + fit_count].line_height_pt;
                if acc_h + lh <= avail_for_lines + 1e-4 {
                    acc_h += lh;
                    fit_count += 1;
                } else {
                    break;
                }
            }

            if next == 0 && page_occupied {
                let req_orphans = block.orphans.max(1).min(block.lines.len());
                if fit_count < req_orphans {
                    let orphan_h: f32 = block.lines[..req_orphans]
                        .iter()
                        .map(|l| l.line_height_pt)
                        .sum();
                    if prefix + orphan_h <= capacity + 1e-4 {
                        push_new_page(pages, layout, limits, diagnostics)?;
                        *y = top;
                        continue;
                    }
                }
            }
            if fit_count < remaining_lines {
                let req_widows = block.widows.max(1);
                let after = remaining_lines - fit_count;
                if after < req_widows && fit_count > 0 {
                    let reduced = remaining_lines.saturating_sub(req_widows);
                    let min_here = if next == 0 {
                        block.orphans.max(1).min(block.lines.len())
                    } else {
                        1
                    };
                    if reduced < min_here && page_occupied {
                        // Whole remaining paragraph/head doesn't fit with orphans+widows: push to next page.
                        let rem_h: f32 = block.lines[next..].iter().map(|l| l.line_height_pt).sum();
                        if prefix + rem_h <= capacity + 1e-4 {
                            push_new_page(pages, layout, limits, diagnostics)?;
                            *y = top;
                            continue;
                        }
                    }
                }
            }
        }

        let start = *y;
        let prefix_here = prefix.min((bottom - *y).max(0.0));
        *y += prefix_here;
        prefix -= prefix_here;

        // Compute how many lines we are allowed to emit on this fragment considering widows.
        let allowed_end = if prefix > 0.0 || next >= block.lines.len() {
            next
        } else {
            let remaining_lines = block.lines.len() - next;
            let mut fit_count = 0usize;
            let mut acc_h = 0.0f32;
            while fit_count < remaining_lines {
                let lh = block.lines[next + fit_count].line_height_pt;
                if *y + acc_h + lh <= bottom + 1e-4 {
                    acc_h += lh;
                    fit_count += 1;
                } else {
                    break;
                }
            }
            let req_widows = block.widows.max(1);
            if fit_count < remaining_lines && (remaining_lines - fit_count) < req_widows {
                let reduced = remaining_lines.saturating_sub(req_widows);
                let min_here = if next == 0 {
                    block.orphans.max(1).min(block.lines.len())
                } else {
                    1
                };
                if reduced >= min_here {
                    next + reduced
                } else {
                    next + fit_count
                }
            } else {
                next + fit_count
            }
        };

        let page = pages.last_mut().unwrap();
        while next < allowed_end {
            let line = &block.lines[next];
            if !marker_emitted && let Some(marker) = &block.list_marker {
                let marker_x = (text_x - marker.width_pt - 5.0).max(0.0);
                emit_line_to_page(page, marker_x, *y + dy, marker.width_pt, marker);
                marker_emitted = true;
            }
            emit_line_to_page(page, text_x, *y + dy, block.available_width_pt, line);
            *y += line.line_height_pt;
            next += 1;
        }
        if !marker_emitted
            && block.lines.is_empty()
            && prefix <= 0.0
            && let Some(marker) = &block.list_marker
        {
            let marker_x = (text_x - marker.width_pt - 5.0).max(0.0);
            emit_line_to_page(page, marker_x, *y + dy, marker.width_pt, marker);
            marker_emitted = true;
        }
        if next == block.lines.len() && prefix <= 0.0 {
            let suffix_here = suffix.min((bottom - *y).max(0.0));
            *y += suffix_here;
            suffix -= suffix_here;
        }

        let last = prefix <= 0.0 && next == block.lines.len() && suffix <= 0.0;
        let height = *y - start;
        if height > 0.0 {
            if let Some(color) = block.background_color {
                page.fills.push(PositionedRect {
                    x_pt: x,
                    y_top_pt: start + dy,
                    width_pt: block.box_width_pt,
                    height_pt: height,
                    color,
                    border_radius_pt: block.border_radius_pt,
                    opacity: block.opacity,
                });
            }
            emit_box_border_for_page(
                page,
                x,
                start + dy,
                block.box_width_pt,
                height,
                borders_for_slice(block.borders, first, last, height),
                block.border_radius_pt,
                block.opacity,
            );
            first = false;
        }
        if last {
            return Ok(());
        }
        push_new_page(pages, layout, limits, diagnostics)?;
        *y = top;
    }
}

fn borders_for_slice(
    mut borders: ResolvedBorders,
    first: bool,
    last: bool,
    height: f32,
) -> ResolvedBorders {
    borders.top.width_pt = if first {
        borders.top.width_pt.min(height)
    } else {
        0.0
    };
    borders.bottom.width_pt = if last {
        borders.bottom.width_pt.min(height)
    } else {
        0.0
    };
    borders
}

#[allow(clippy::too_many_arguments)]
fn flush_container_slice_chrome(
    page: &mut PageFragment,
    block: &LayoutBlock,
    x: f32,
    y_start: f32,
    y_end: f32,
    fill_idx: usize,
    is_first: bool,
    is_last: bool,
) {
    let h = y_end - y_start;
    if h <= 0.0 {
        return;
    }
    if let Some(color) = block.background_color {
        let idx = fill_idx.min(page.fills.len());
        page.fills.insert(
            idx,
            PositionedRect {
                x_pt: x,
                y_top_pt: y_start,
                width_pt: block.box_width_pt,
                height_pt: h,
                color,
                border_radius_pt: block.border_radius_pt,
                opacity: block.opacity,
            },
        );
    }
    let borders = borders_for_slice(block.borders, is_first, is_last, h);
    emit_box_border_for_page(
        page,
        x,
        y_start,
        block.box_width_pt,
        h,
        borders,
        block.border_radius_pt,
        block.opacity,
    );
}

impl PageFragment {
    fn translate_x(&mut self, dx: f32) {
        for line in &mut self.lines {
            line.x_pt += dx;
        }
        for rect in &mut self.fills {
            rect.x_pt += dx;
        }
        for stroke in &mut self.strokes {
            stroke.x1_pt += dx;
            stroke.x2_pt += dx;
        }
        for border in &mut self.rounded_borders {
            border.x_pt += dx;
        }
        for image in &mut self.images {
            image.x_pt += dx;
        }
        for svg in &mut self.svgs {
            svg.x_pt += dx;
        }
        for link in &mut self.links {
            link.x_pt += dx;
        }
    }
}

struct NavBlockSnapshot {
    start_page: usize,
    counts: (usize, usize, usize, usize, usize, usize),
    dest_len: usize,
    bm_len: usize,
}

fn page_content_counts(page: &PageFragment) -> (usize, usize, usize, usize, usize, usize) {
    (
        page.lines.len(),
        page.fills.len(),
        page.strokes.len(),
        page.rounded_borders.len(),
        page.images.len(),
        page.svgs.len(),
    )
}

fn begin_nav_block(nav: &mut NavRecorder, pages: &[PageFragment]) -> NavBlockSnapshot {
    let start_page = pages.len() - 1;
    NavBlockSnapshot {
        start_page,
        counts: page_content_counts(&pages[start_page]),
        dest_len: nav.destinations.len(),
        bm_len: nav.bookmarks.len(),
    }
}

fn finish_nav_block(
    nav: &mut NavRecorder,
    pages: &[PageFragment],
    snap: NavBlockSnapshot,
    top: f32,
) {
    if pages.len() - 1 > snap.start_page
        && page_content_counts(&pages[snap.start_page]) == snap.counts
    {
        let target_page = snap.start_page + 1;
        for d in &mut nav.destinations[snap.dest_len..] {
            if d.page_index == snap.start_page {
                d.page_index = target_page;
                d.y_top_pt = top;
            }
        }
        for b in &mut nav.bookmarks[snap.bm_len..] {
            if b.page_index == snap.start_page {
                b.page_index = target_page;
                b.y_top_pt = top;
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn paginate_container_block(
    block: &LayoutBlock,
    x: f32,
    top: f32,
    bottom: f32,
    layout: &LayoutDocument,
    limits: &RenderLimits,
    diagnostics: &[Diagnostic],
    pages: &mut Vec<PageFragment>,
    y: &mut f32,
    glyphs_remaining: &mut usize,
    nav: &mut NavRecorder,
) -> Result<(), RenderError> {
    let start_page_idx = pages.len() - 1;
    let mut slice_page = start_page_idx;
    let mut slice_y_start = *y;
    let mut slice_fill_idx = pages[slice_page].fills.len();

    let pad_top = block.borders.top.width_pt + block.padding_top_pt;
    let pad_bottom = block.borders.bottom.width_pt + block.padding_bottom_pt;
    let prefix_here = pad_top.min((bottom - *y).max(0.0));
    *y += prefix_here;
    let child_x_base = x + block.borders.left.width_pt + block.padding_left_pt;

    if let Some(marker) = &block.list_marker {
        let marker_x = (child_x_base - marker.width_pt - 5.0).max(0.0);
        emit_line_to_page(
            &mut pages[slice_page],
            marker_x,
            *y,
            marker.width_pt,
            marker,
        );
    }

    let capacity = bottom - top;
    let heights: Vec<_> = block.children.iter().map(block_height).collect();
    for (ci, child) in block.children.iter().enumerate() {
        let prev = ci.checked_sub(1).map(|i| &block.children[i]);
        let after = prev.map_or(BreakValue::Auto, |b| b.break_after);
        let occupied = *y > top + 1e-4 || page_has_content(pages.last().unwrap());
        let forced = occupied && forced_boundary(after, child.break_before);
        let gap = match prev {
            None => {
                if pad_top > 0.0 || block.flex_gap_pt.is_some() {
                    child.margin_top_pt
                } else {
                    0.0
                }
            }
            Some(p) => {
                if occupied {
                    item_gap(block, p, child)
                } else {
                    child.margin_top_pt
                }
            }
        };
        let mut keep_h = if child.break_inside == BreakValue::Avoid {
            heights[ci]
        } else if block.flex_gap_pt.is_some() {
            minimum_block_start(child, heights[ci], capacity)
        } else {
            0.0
        };
        if let Some(next_ch) = block.children.get(ci + 1)
            && avoided_boundary(child.break_after, next_ch.break_before)
        {
            let next_start = minimum_block_start(next_ch, heights[ci + 1], capacity);
            let pair = heights[ci] + item_gap(block, child, next_ch) + next_start;
            if pair <= capacity + 1e-4 {
                keep_h = keep_h.max(pair);
            }
        }
        let move_group =
            keep_h > 0.0 && keep_h <= capacity + 1e-4 && *y + gap + keep_h > bottom + 1e-4;
        if forced || (occupied && move_group) {
            flush_container_slice_chrome(
                &mut pages[slice_page],
                block,
                x,
                slice_y_start,
                (*y).max(slice_y_start),
                slice_fill_idx,
                slice_page == start_page_idx,
                false,
            );
            push_new_page(pages, layout, limits, diagnostics)?;
            slice_page = pages.len() - 1;
            slice_y_start = top;
            slice_fill_idx = 0;
            *y = top + if forced { child.margin_top_pt } else { 0.0 };
        } else {
            *y += gap;
        }

        let child_x = child_x_base + child.margin_left_pt;
        let child_nav_snap = begin_nav_block(nav, pages);
        nav.record_block(child, pages.len() - 1, *y);
        if let Some(table) = &child.table {
            paginate_table(
                table,
                child_x,
                top,
                bottom,
                layout,
                limits,
                diagnostics,
                pages,
                y,
                glyphs_remaining,
                nav,
            )?;
        } else if let Some(cols) = &child.columns {
            paginate_columns(
                child,
                cols,
                child_x,
                top,
                bottom,
                layout,
                limits,
                diagnostics,
                pages,
                y,
                nav,
            )?;
        } else {
            paginate_block(
                child,
                heights[ci],
                child_x,
                top,
                bottom,
                layout,
                limits,
                diagnostics,
                pages,
                y,
                glyphs_remaining,
                nav,
            )?;
        }
        finish_nav_block(nav, pages, child_nav_snap, top + child.relative_offset_pt.1);

        if pages.len() - 1 > slice_page {
            flush_container_slice_chrome(
                &mut pages[slice_page],
                block,
                x,
                slice_y_start,
                bottom,
                slice_fill_idx,
                slice_page == start_page_idx,
                false,
            );
            for mid in (slice_page + 1)..(pages.len() - 1) {
                flush_container_slice_chrome(
                    &mut pages[mid],
                    block,
                    x,
                    top,
                    bottom,
                    0,
                    false,
                    false,
                );
            }
            slice_page = pages.len() - 1;
            slice_y_start = top;
            slice_fill_idx = 0;
        }
    }

    let last_mb = if pad_bottom > 0.0 || block.flex_gap_pt.is_some() {
        block.children.last().map_or(0.0, |c| c.margin_bottom_pt)
    } else {
        0.0
    };
    *y += (last_mb + pad_bottom).min((bottom - *y).max(0.0));
    if slice_page == start_page_idx
        && let Some(min_h) = block.box_height_pt
    {
        *y = (*y).max(slice_y_start + min_h.min((bottom - slice_y_start).max(0.0)));
    }
    flush_container_slice_chrome(
        &mut pages[slice_page],
        block,
        x,
        slice_y_start,
        *y,
        slice_fill_idx,
        slice_page == start_page_idx,
        true,
    );
    Ok(())
}

fn page_has_content(page: &PageFragment) -> bool {
    !page.lines.is_empty()
        || !page.fills.is_empty()
        || !page.strokes.is_empty()
        || !page.rounded_borders.is_empty()
        || !page.images.is_empty()
        || !page.svgs.is_empty()
}

fn uniform_rounded_edge(borders: ResolvedBorders) -> Option<ResolvedBorderEdge> {
    let top = borders.top;
    if top.width_pt <= 0.0 || matches!(top.style, BorderStyle::None | BorderStyle::Hidden) {
        return None;
    }
    let edges = [borders.right, borders.bottom, borders.left];
    if edges.iter().all(|e| {
        (e.width_pt - top.width_pt).abs() < 1e-3 && e.style == top.style && e.color == top.color
    }) {
        Some(top)
    } else {
        None
    }
}

#[allow(clippy::too_many_arguments)]
fn emit_box_border_for_page(
    page: &mut PageFragment,
    x: f32,
    y_top: f32,
    width: f32,
    height: f32,
    borders: ResolvedBorders,
    border_radius_pt: f32,
    opacity: f32,
) {
    if border_radius_pt > 0.0
        && let Some(edge) = uniform_rounded_edge(borders)
        && width > edge.width_pt
        && height > edge.width_pt
    {
        page.rounded_borders.push(PositionedRoundedBorder {
            x_pt: x,
            y_top_pt: y_top,
            width_pt: width,
            height_pt: height,
            border_radius_pt,
            width: edge.width_pt,
            style: edge.style,
            color: edge.color,
            opacity,
        });
        return;
    }
    emit_box_border_strokes(&mut page.strokes, x, y_top, width, height, borders, opacity);
}

#[allow(clippy::too_many_arguments)]
fn emit_replaced_chrome(
    page: &mut PageFragment,
    x_pt: f32,
    y_top_pt: f32,
    align_offset: f32,
    border_box_x_offset_pt: f32,
    border_box_y_offset_pt: f32,
    border_box_width_pt: f32,
    border_box_height_pt: f32,
    background_color: Option<Color>,
    borders: ResolvedBorders,
    border_radius_pt: f32,
    opacity: f32,
) {
    let border_x = x_pt + align_offset + border_box_x_offset_pt;
    let border_y = y_top_pt + border_box_y_offset_pt;
    if let Some(bg) = background_color
        && border_box_width_pt > 0.0
        && border_box_height_pt > 0.0
    {
        page.fills.push(PositionedRect {
            x_pt: border_x,
            y_top_pt: border_y,
            width_pt: border_box_width_pt,
            height_pt: border_box_height_pt,
            color: bg,
            border_radius_pt,
            opacity,
        });
    }
    emit_box_border_for_page(
        page,
        border_x,
        border_y,
        border_box_width_pt,
        border_box_height_pt,
        borders,
        border_radius_pt,
        opacity,
    );
}

fn emit_block_non_paginating(
    page: &mut PageFragment,
    block: &LayoutBlock,
    x: f32,
    y_top: f32,
    page_idx: usize,
    nav: Option<&mut NavRecorder>,
) -> f32 {
    if let Some(table) = &block.table {
        let mut cy = y_top;
        let _ = emit_table_non_paginating(table, x, &mut cy, page);
        return cy - y_top;
    }
    let bh = block_height(block);
    if bh > 0.0 {
        if let Some(color) = block.background_color {
            page.fills.push(PositionedRect {
                x_pt: x,
                y_top_pt: y_top,
                width_pt: block.box_width_pt,
                height_pt: bh,
                color,
                border_radius_pt: block.border_radius_pt,
                opacity: block.opacity,
            });
        }
        emit_box_border_for_page(
            page,
            x,
            y_top,
            block.box_width_pt,
            bh,
            block.borders,
            block.border_radius_pt,
            block.opacity,
        );
    }
    let text_x = x + block.borders.left.width_pt + block.padding_left_pt;
    let mut ly = y_top + block.borders.top.width_pt + block.padding_top_pt;
    if !block.children.is_empty() {
        if let Some(marker) = &block.list_marker {
            let marker_x = (text_x - marker.width_pt - 5.0).max(0.0);
            emit_line_to_page(page, marker_x, ly, marker.width_pt, marker);
        }
        let pad_top = block.borders.top.width_pt + block.padding_top_pt;
        let mut nav = nav;
        for (idx, sub) in block.children.iter().enumerate() {
            let gap = if idx == 0 {
                if pad_top > 0.0 || block.flex_gap_pt.is_some() {
                    sub.margin_top_pt
                } else {
                    0.0
                }
            } else {
                adjoining_margin(block.children[idx - 1].margin_bottom_pt, sub.margin_top_pt)
            };
            ly += gap;
            if let Some(ref mut n) = nav {
                n.record_block(sub, page_idx, ly);
            }
            let h = emit_block_non_paginating(
                page,
                sub,
                text_x + sub.margin_left_pt,
                ly,
                page_idx,
                nav.as_deref_mut(),
            );
            ly += h;
        }
        return bh;
    }
    for (idx, line) in block.lines.iter().enumerate() {
        if idx == 0
            && let Some(marker) = &block.list_marker
        {
            let marker_x = (text_x - marker.width_pt - 5.0).max(0.0);
            emit_line_to_page(page, marker_x, ly, marker.width_pt, marker);
        }
        emit_line_to_page(page, text_x, ly, block.available_width_pt, line);
        ly += line.line_height_pt;
    }
    bh
}

fn emit_table_non_paginating(
    table: &LayoutTable,
    x_left: f32,
    cur_y: &mut f32,
    page: &mut PageFragment,
) -> f32 {
    let start_y = *cur_y;
    let (col_left, col_right) = compute_table_col_bounds(table, x_left);
    let mut previous = None;
    if table.border_collapse == BorderCollapse::Separate && table.border_spacing_pt > 0.0 {
        *cur_y += table.border_spacing_pt;
    } else {
        *cur_y += collapsed_edge_half_width(table, 0);
    }
    for (index, row) in table.rows.iter().enumerate() {
        emit_whole_row(table, index, &col_left, &col_right, *cur_y, previous, page);
        *cur_y += row.height_pt;
        if table.border_collapse == BorderCollapse::Separate && table.border_spacing_pt > 0.0 {
            *cur_y += table.border_spacing_pt;
        }
        previous = Some(index);
    }
    if let Some(last) = previous {
        emit_horizontal_edge(
            table,
            &col_left,
            &col_right,
            last + 1,
            *cur_y,
            &mut page.strokes,
        );
        *cur_y += collapsed_edge_half_width(table, last + 1);
    }
    *cur_y - start_y
}

fn emit_line_to_page(
    page: &mut PageFragment,
    x_pt: f32,
    y_top_pt: f32,
    available_width_pt: f32,
    line: &LayoutLine,
) {
    let align_offset = match line.text_align {
        TextAlign::Left | TextAlign::Justify | TextAlign::Start => 0.0,
        TextAlign::Center => ((available_width_pt - line.width_pt) * 0.5).max(0.0),
        TextAlign::Right | TextAlign::End => (available_width_pt - line.width_pt).max(0.0),
    };
    for img in &line.images {
        emit_replaced_chrome(
            page,
            x_pt,
            y_top_pt,
            align_offset,
            img.border_box_x_offset_pt,
            img.border_box_y_offset_pt,
            img.border_box_width_pt,
            img.border_box_height_pt,
            img.background_color,
            img.borders,
            img.border_radius_pt,
            img.opacity,
        );
        page.images.push(PositionedImage {
            x_pt: x_pt + align_offset + img.x_offset_pt,
            y_top_pt: y_top_pt + img.y_offset_pt,
            width_pt: img.width_pt,
            height_pt: img.height_pt,
            image: img.image.clone(),
        });
    }
    for svg in &line.svgs {
        emit_replaced_chrome(
            page,
            x_pt,
            y_top_pt,
            align_offset,
            svg.border_box_x_offset_pt,
            svg.border_box_y_offset_pt,
            svg.border_box_width_pt,
            svg.border_box_height_pt,
            svg.background_color,
            svg.borders,
            svg.border_radius_pt,
            svg.opacity,
        );
        page.svgs.push(PositionedSvg {
            x_pt: x_pt + align_offset + svg.x_offset_pt,
            y_top_pt: y_top_pt + svg.y_offset_pt,
            width_pt: svg.width_pt,
            height_pt: svg.height_pt,
            picture: svg.picture.clone(),
        });
    }
    for ibp in &line.inline_boxes {
        let ib = &ibp.inline_box;
        let bx = x_pt + align_offset + ibp.x_offset_pt + ib.margin_left_pt;
        let by = y_top_pt + ibp.y_offset_pt + ib.margin_top_pt;
        if let Some(bg) = ib.background_color
            && ib.border_box_width_pt > 0.0
            && ib.border_box_height_pt > 0.0
        {
            page.fills.push(PositionedRect {
                x_pt: bx,
                y_top_pt: by,
                width_pt: ib.border_box_width_pt,
                height_pt: ib.border_box_height_pt,
                color: bg,
                border_radius_pt: ib.border_radius_pt,
                opacity: ib.opacity,
            });
        }
        emit_box_border_for_page(
            page,
            bx,
            by,
            ib.border_box_width_pt,
            ib.border_box_height_pt,
            ib.borders,
            ib.border_radius_pt,
            ib.opacity,
        );
        let inner_x = bx + ib.borders.left.width_pt + ib.padding_left_pt;
        let mut inner_y = by + ib.borders.top.width_pt + ib.padding_top_pt;
        for (idx, sub) in ib.blocks.iter().enumerate() {
            if idx > 0 {
                let prev = &ib.blocks[idx - 1];
                inner_y += adjoining_margin(prev.margin_bottom_pt, sub.margin_top_pt);
            } else {
                inner_y += sub.margin_top_pt;
            }
            let h = emit_block_non_paginating(
                page,
                sub,
                inner_x + sub.margin_left_pt,
                inner_y,
                0,
                None,
            );
            inner_y += h;
        }
    }
    for run in &line.runs {
        if !run.glyphs.is_empty()
            && run.width_pt > 0.0
            && let Some(href) = &run.href
        {
            let target = if let Some(frag) = href.strip_prefix('#') {
                LinkTarget::Internal(frag.to_string())
            } else {
                LinkTarget::Uri(href.clone())
            };
            page.links.push(PositionedLink {
                x_pt: x_pt + align_offset + run.x_offset_pt,
                y_top_pt,
                width_pt: run.width_pt,
                height_pt: line.line_height_pt,
                target,
            });
        }
    }
    page.lines.push(PositionedLine {
        x_pt,
        y_top_pt,
        available_width_pt,
        line: line.clone(),
        margin_artifact: None,
    });
}

fn push_new_page(
    pages: &mut Vec<PageFragment>,
    layout: &LayoutDocument,
    limits: &RenderLimits,
    diagnostics: &[Diagnostic],
) -> Result<(), RenderError> {
    if pages.len() >= limits.max_pages {
        return Err(RenderError::new(
            ErrorCode::LimitExceeded,
            PipelineStage::Fragmentation,
            format!("page count exceeds max_pages ({})", limits.max_pages),
            diagnostics.to_vec(),
        ));
    }
    pages.push(PageFragment {
        page_index: pages.len(),
        width_pt: layout.page_width_pt,
        height_pt: layout.page_height_pt,
        fills: Vec::new(),
        strokes: Vec::new(),
        rounded_borders: Vec::new(),
        lines: Vec::new(),
        images: Vec::new(),
        svgs: Vec::new(),
        links: Vec::new(),
    });
    Ok(())
}

fn emit_box_border_strokes(
    strokes: &mut Vec<PositionedStroke>,
    x: f32,
    y_top: f32,
    width: f32,
    height: f32,
    borders: ResolvedBorders,
    opacity: f32,
) {
    if borders.top.width_pt > 0.0 {
        let half = borders.top.width_pt * 0.5;
        strokes.push(PositionedStroke {
            x1_pt: x,
            y1_top_pt: y_top + half,
            x2_pt: x + width,
            y2_top_pt: y_top + half,
            width_pt: borders.top.width_pt,
            style: borders.top.style,
            color: borders.top.color,
            opacity,
        });
    }
    if borders.bottom.width_pt > 0.0 {
        let half = borders.bottom.width_pt * 0.5;
        strokes.push(PositionedStroke {
            x1_pt: x,
            y1_top_pt: y_top + height - half,
            x2_pt: x + width,
            y2_top_pt: y_top + height - half,
            width_pt: borders.bottom.width_pt,
            style: borders.bottom.style,
            color: borders.bottom.color,
            opacity,
        });
    }
    if borders.left.width_pt > 0.0 {
        let half = borders.left.width_pt * 0.5;
        strokes.push(PositionedStroke {
            x1_pt: x + half,
            y1_top_pt: y_top,
            x2_pt: x + half,
            y2_top_pt: y_top + height,
            width_pt: borders.left.width_pt,
            style: borders.left.style,
            color: borders.left.color,
            opacity,
        });
    }
    if borders.right.width_pt > 0.0 {
        let half = borders.right.width_pt * 0.5;
        strokes.push(PositionedStroke {
            x1_pt: x + width - half,
            y1_top_pt: y_top,
            x2_pt: x + width - half,
            y2_top_pt: y_top + height,
            width_pt: borders.right.width_pt,
            style: borders.right.style,
            color: borders.right.color,
            opacity,
        });
    }
}

#[allow(clippy::too_many_arguments)]
fn paginate_columns(
    block: &LayoutBlock,
    cols: &LayoutColumns,
    x_left: f32,
    content_top: f32,
    content_bottom_limit: f32,
    layout: &LayoutDocument,
    limits: &RenderLimits,
    diagnostics: &[Diagnostic],
    pages: &mut Vec<PageFragment>,
    cur_y: &mut f32,
    nav: &mut NavRecorder,
) -> Result<(), RenderError> {
    if cols.blocks.is_empty() {
        let bh = block.borders.top.width_pt
            + block.padding_top_pt
            + block.padding_bottom_pt
            + block.borders.bottom.width_pt;
        if bh > 0.0 {
            let page = pages.last_mut().unwrap();
            if let Some(color) = block.background_color {
                page.fills.push(PositionedRect {
                    x_pt: x_left,
                    y_top_pt: *cur_y,
                    width_pt: block.box_width_pt,
                    height_pt: bh,
                    color,
                    border_radius_pt: block.border_radius_pt,
                    opacity: block.opacity,
                });
            }
            emit_box_border_for_page(
                page,
                x_left,
                *cur_y,
                block.box_width_pt,
                bh,
                block.borders,
                block.border_radius_pt,
                block.opacity,
            );
            *cur_y += bh;
        }
        return Ok(());
    }

    let inner_x = x_left + block.borders.left.width_pt + block.padding_left_pt;
    let mut prefix = block.borders.top.width_pt + block.padding_top_pt;
    let suffix = block.padding_bottom_pt + block.borders.bottom.width_pt;
    let mut cursor = (0usize, 0usize);
    let mut first_fragment = true;

    loop {
        let start_y = *cur_y;
        let prefix_here = if prefix > 0.0 {
            let p = prefix.min((content_bottom_limit - *cur_y).max(0.0));
            *cur_y += p;
            prefix -= p;
            p
        } else {
            0.0
        };
        let avail_h = (content_bottom_limit - *cur_y).max(1.0);

        // Check whether all remaining column items fit on this page; if so, balance columns.
        let (dry_end, _, full_max_h) = pack_columns_step(
            cols,
            cursor,
            avail_h,
            inner_x,
            *cur_y,
            pages.len() - 1,
            None,
        );
        let target_h = if dry_end.0 >= cols.blocks.len() {
            let mut lo = 1.0f32;
            let mut hi = full_max_h.max(1.0);
            for _ in 0..18 {
                let mid = (lo + hi) * 0.5;
                let (test_end, _, _) =
                    pack_columns_step(cols, cursor, mid, inner_x, *cur_y, pages.len() - 1, None);
                if test_end.0 >= cols.blocks.len() {
                    hi = mid;
                } else {
                    lo = mid;
                }
            }
            hi
        } else {
            avail_h
        };

        let page_idx = pages.len() - 1;
        let page = pages.last_mut().unwrap();
        let (next_cursor, cols_used, actual_h) = pack_columns_step(
            cols,
            cursor,
            target_h,
            inner_x,
            *cur_y,
            page_idx,
            Some((page, nav)),
        );
        cursor = next_cursor;
        *cur_y += actual_h;

        if cols_used > 1 && cols.column_rule.width_pt > 0.0 && actual_h > 0.0 {
            for c in 0..(cols_used - 1) {
                let rx = inner_x
                    + ((c + 1) as f32) * cols.column_width_pt
                    + (c as f32) * cols.column_gap_pt
                    + cols.column_gap_pt * 0.5;
                page.strokes.push(PositionedStroke {
                    x1_pt: rx,
                    y1_top_pt: start_y + prefix_here,
                    x2_pt: rx,
                    y2_top_pt: start_y + prefix_here + actual_h,
                    width_pt: cols.column_rule.width_pt,
                    style: cols.column_rule.style,
                    color: cols.column_rule.color,
                    opacity: block.opacity,
                });
            }
        }

        let finished = cursor.0 >= cols.blocks.len() && prefix <= 0.0;
        let suffix_here = if finished {
            let s = suffix.min((content_bottom_limit - *cur_y).max(0.0));
            *cur_y += s;
            s
        } else {
            0.0
        };
        let frag_h = *cur_y - start_y;
        if frag_h > 0.0 {
            if let Some(color) = block.background_color {
                page.fills.push(PositionedRect {
                    x_pt: x_left,
                    y_top_pt: start_y,
                    width_pt: block.box_width_pt,
                    height_pt: frag_h,
                    color,
                    border_radius_pt: block.border_radius_pt,
                    opacity: block.opacity,
                });
            }
            let mut borders = block.borders;
            borders.top.width_pt = if first_fragment {
                borders.top.width_pt.min(frag_h)
            } else {
                0.0
            };
            borders.bottom.width_pt = if finished && suffix_here >= suffix - 1e-4 {
                borders.bottom.width_pt.min(frag_h)
            } else {
                0.0
            };
            emit_box_border_for_page(
                page,
                x_left,
                start_y,
                block.box_width_pt,
                frag_h,
                borders,
                block.border_radius_pt,
                block.opacity,
            );
            first_fragment = false;
        }

        if finished {
            return Ok(());
        }
        push_new_page(pages, layout, limits, diagnostics)?;
        *cur_y = content_top;
    }
}

fn pack_columns_step(
    cols: &LayoutColumns,
    mut cursor: (usize, usize),
    col_height_limit: f32,
    inner_x: f32,
    y_top: f32,
    page_idx: usize,
    mut out: Option<(&mut PageFragment, &mut NavRecorder)>,
) -> ((usize, usize), usize, f32) {
    let mut max_col_h = 0.0f32;
    let mut cols_used = 0usize;

    for col_idx in 0..cols.column_count {
        if cursor.0 >= cols.blocks.len() {
            break;
        }
        cols_used = col_idx + 1;
        let col_x = inner_x + (col_idx as f32) * (cols.column_width_pt + cols.column_gap_pt);
        let mut cy = 0.0f32;
        let mut prev_mb = 0.0f32;
        let mut first_in_col = true;

        while cursor.0 < cols.blocks.len() {
            let (b_idx, l_idx) = cursor;
            let b = &cols.blocks[b_idx];
            if l_idx == 0 && !first_in_col && b.break_before == BreakValue::Page {
                break;
            }
            if b.lines.is_empty() || b.table.is_some() {
                let bh = block_height(b);
                let gap = if first_in_col {
                    if b_idx == 0 { b.margin_top_pt } else { 0.0 }
                } else {
                    adjoining_margin(prev_mb, b.margin_top_pt)
                };
                if !first_in_col && cy + gap + bh > col_height_limit + 1e-4 {
                    break;
                }
                if let Some((ref mut page, ref mut nav)) = out {
                    nav.record_block(b, page_idx, y_top + cy + gap);
                    emit_block_non_paginating(
                        page,
                        b,
                        col_x + b.margin_left_pt,
                        y_top + cy + gap,
                        page_idx,
                        Some(*nav),
                    );
                }
                cy += gap + bh;
                prev_mb = b.margin_bottom_pt;
                first_in_col = false;
                cursor = (b_idx + 1, 0);
                if b.break_after == BreakValue::Page {
                    break;
                }
                continue;
            }

            let gap = if l_idx == 0 && !first_in_col {
                adjoining_margin(prev_mb, b.margin_top_pt)
            } else if b_idx == 0 && l_idx == 0 {
                b.margin_top_pt
            } else {
                0.0
            };
            let top_pad = if l_idx == 0 {
                b.borders.top.width_pt + b.padding_top_pt
            } else {
                0.0
            };

            if l_idx == 0
                && !first_in_col
                && b.break_inside == BreakValue::Avoid
                && cy + gap + block_height(b) > col_height_limit + 1e-4
            {
                break;
            }
            if l_idx == 0
                && !first_in_col
                && b.break_after == BreakValue::Avoid
                && let Some(next_b) = cols.blocks.get(b_idx + 1)
            {
                let next_start =
                    minimum_block_start(next_b, block_height(next_b), col_height_limit);
                let pair_h = block_height(b)
                    + adjoining_margin(b.margin_bottom_pt, next_b.margin_top_pt)
                    + next_start;
                if pair_h <= col_height_limit + 1e-4 && cy + gap + pair_h > col_height_limit + 1e-4
                {
                    break;
                }
            }

            let rem_lines = b.lines.len() - l_idx;
            let avail_for_lines = (col_height_limit - cy - gap - top_pad).max(0.0);
            let mut fit = 0usize;
            let mut acc_h = 0.0f32;
            while fit < rem_lines {
                let lh = b.lines[l_idx + fit].line_height_pt;
                if acc_h + lh <= avail_for_lines + 1e-4 {
                    acc_h += lh;
                    fit += 1;
                } else {
                    break;
                }
            }
            if fit == 0 {
                if first_in_col {
                    fit = 1;
                    acc_h = b.lines[l_idx].line_height_pt;
                } else {
                    break;
                }
            } else if l_idx == 0 && !first_in_col && fit < b.orphans.min(b.lines.len()) {
                let orphan_h: f32 = b.lines[..b.orphans.min(b.lines.len())]
                    .iter()
                    .map(|l| l.line_height_pt)
                    .sum();
                if top_pad + orphan_h <= col_height_limit + 1e-4 {
                    break;
                }
            } else if fit < rem_lines && (rem_lines - fit) < b.widows.max(1) {
                let reduced = rem_lines.saturating_sub(b.widows.max(1));
                let min_here = if l_idx == 0 {
                    b.orphans.max(1).min(b.lines.len())
                } else {
                    1
                };
                if reduced >= min_here {
                    fit = reduced;
                    acc_h = b.lines[l_idx..(l_idx + fit)]
                        .iter()
                        .map(|l| l.line_height_pt)
                        .sum();
                } else if !first_in_col {
                    let full_rem: f32 = b.lines[l_idx..].iter().map(|l| l.line_height_pt).sum();
                    if top_pad + full_rem <= col_height_limit + 1e-4 {
                        break;
                    }
                }
            }

            let finished_block = l_idx + fit >= b.lines.len();
            let bottom_pad = if finished_block {
                b.padding_bottom_pt + b.borders.bottom.width_pt
            } else {
                0.0
            };
            let frag_h = top_pad + acc_h + bottom_pad;
            if let Some((ref mut page, ref mut nav)) = out {
                let fx = col_x + b.margin_left_pt;
                let fy = y_top + cy + gap;
                if l_idx == 0 {
                    nav.record_block(b, page_idx, fy);
                }
                if let Some(bg) = b.background_color {
                    page.fills.push(PositionedRect {
                        x_pt: fx,
                        y_top_pt: fy,
                        width_pt: b.box_width_pt,
                        height_pt: frag_h,
                        color: bg,
                        border_radius_pt: b.border_radius_pt,
                        opacity: b.opacity,
                    });
                }
                let mut borders = b.borders;
                if l_idx > 0 {
                    borders.top.width_pt = 0.0;
                }
                if !finished_block {
                    borders.bottom.width_pt = 0.0;
                }
                emit_box_border_for_page(
                    page,
                    fx,
                    fy,
                    b.box_width_pt,
                    frag_h,
                    borders,
                    b.border_radius_pt,
                    b.opacity,
                );
                let text_x = fx + b.borders.left.width_pt + b.padding_left_pt;
                let mut ly = fy + top_pad;
                for li in l_idx..(l_idx + fit) {
                    if li == 0
                        && let Some(marker) = &b.list_marker
                    {
                        let mx = (text_x - marker.width_pt - 5.0).max(0.0);
                        emit_line_to_page(page, mx, ly, marker.width_pt, marker);
                    }
                    emit_line_to_page(page, text_x, ly, b.available_width_pt, &b.lines[li]);
                    ly += b.lines[li].line_height_pt;
                }
            }

            cy += gap + frag_h;
            first_in_col = false;
            if finished_block {
                prev_mb = b.margin_bottom_pt;
                cursor = (b_idx + 1, 0);
                if b.break_after == BreakValue::Page {
                    break;
                }
            } else {
                cursor = (b_idx, l_idx + fit);
                break;
            }
        }
        max_col_h = max_col_h.max(cy);
    }

    (cursor, cols_used, max_col_h)
}

fn compute_table_col_bounds(table: &LayoutTable, x_left: f32) -> (Vec<f32>, Vec<f32>) {
    let spacing = if table.border_collapse == BorderCollapse::Separate {
        table.border_spacing_pt.max(0.0)
    } else {
        0.0
    };
    let mut left = Vec::with_capacity(table.col_widths_pt.len());
    let mut right = Vec::with_capacity(table.col_widths_pt.len());
    let mut cx = x_left + spacing;
    for w in &table.col_widths_pt {
        left.push(cx);
        cx += *w;
        right.push(cx);
        cx += spacing;
    }
    (left, right)
}

#[allow(clippy::too_many_arguments)]
fn paginate_table(
    table: &LayoutTable,
    x_left: f32,
    content_top: f32,
    content_bottom_limit: f32,
    layout: &LayoutDocument,
    limits: &RenderLimits,
    diagnostics: &[Diagnostic],
    pages: &mut Vec<PageFragment>,
    cur_y: &mut f32,
    glyphs_remaining: &mut usize,
    nav: &mut NavRecorder,
) -> Result<(), RenderError> {
    if table.rows.is_empty() || table.col_widths_pt.is_empty() {
        return Ok(());
    }

    let (col_left, col_right) = compute_table_col_bounds(table, x_left);
    let spacing = if table.border_collapse == BorderCollapse::Separate {
        table.border_spacing_pt.max(0.0)
    } else {
        0.0
    };

    let header_count = table.rows.iter().take_while(|row| row.is_header).count();
    let header_height: f32 = table.rows[..header_count]
        .iter()
        .map(|row| row.height_pt)
        .sum::<f32>()
        + spacing * (header_count as f32);
    let header_glyphs = table.rows[..header_count]
        .iter()
        .flat_map(|row| &row.cells)
        .flat_map(|cell| &cell.lines)
        .flat_map(|line| &line.runs)
        .map(|run| run.glyphs.len())
        .sum();
    let page_height = content_bottom_limit - content_top;
    let mut previous = None;
    let (first_group_end, first_group_height) = row_keep_group(table, header_count);
    let first_body_capacity = (page_height - header_height).max(0.0);
    let first_body_height = if first_group_height <= first_body_capacity + 1e-4 {
        first_group_height
    } else {
        table
            .rows
            .get(header_count)
            .map_or(0.0, |row| row.height_pt.min(first_body_capacity))
    };
    let mut keep_until = if header_count == 0 {
        0
    } else {
        first_group_end
    };

    let top_half = collapsed_edge_half_width(table, 0);
    if spacing > 0.0 {
        *cur_y += spacing;
    } else {
        *cur_y += top_half;
    }

    let mut index = 0usize;
    while index < table.rows.len() {
        let row = &table.rows[index];
        let band_end = row_span_band_end(table, index);
        let is_multi_row_band = band_end > index + 1;
        let band_height: f32 = table.rows[index..band_end]
            .iter()
            .map(|r| r.height_pt)
            .sum::<f32>()
            + spacing * ((band_end - index - 1) as f32);

        let repeated_height = if index >= header_count {
            header_height
        } else {
            0.0
        };
        let capacity = page_height - repeated_height;
        let oversized = !is_multi_row_band && row.height_pt > capacity + 1e-4;
        let forced = index > header_count
            && forced_boundary(table.rows[index - 1].break_after, row.break_before);
        let mut required = band_height;
        if index >= keep_until {
            let (end, group_height) = row_keep_group(table, index);
            keep_until = end;
            if group_height <= capacity + 1e-4 {
                required = required.max(group_height);
            }
        }
        // Keep the initial header group and the first body row together.
        if index == 0 && header_count > 0 {
            required = header_height + first_body_height;
        }
        if header_height > page_height + 1e-4 || (capacity <= 1e-4 && band_height > 0.0) {
            return Err(indivisible_error(
                diagnostics,
                "table header leaves no room for body content",
            ));
        }
        if forced
            || (!oversized
                && *cur_y + required > content_bottom_limit + 1e-4
                && *cur_y > content_top)
        {
            if let Some(last) = previous {
                emit_horizontal_edge(
                    table,
                    &col_left,
                    &col_right,
                    last + 1,
                    *cur_y,
                    &mut pages.last_mut().unwrap().strokes,
                );
            }
            if *cur_y > content_top
                && (previous.is_some() || page_has_content(pages.last().unwrap()))
            {
                push_new_page(pages, layout, limits, diagnostics)?;
            }
            let break_top_half = if index == 0 || header_count > 0 {
                top_half
            } else {
                0.0
            };
            *cur_y = content_top + spacing + break_top_half;
            previous = None;
            if index >= header_count {
                reserve_fragment_glyphs(glyphs_remaining, header_glyphs, diagnostics)?;
                previous = emit_repeated_header(
                    table,
                    header_count,
                    &col_left,
                    &col_right,
                    spacing,
                    cur_y,
                    pages.last_mut().unwrap(),
                );
            }
        }

        if is_multi_row_band {
            let page_idx = pages.len() - 1;
            let mut ry = *cur_y;
            for r in &table.rows[index..band_end] {
                nav.record_table_row(r, page_idx, ry);
                ry += r.height_pt + spacing;
            }
            emit_whole_band(
                table,
                index,
                band_end,
                &col_left,
                &col_right,
                spacing,
                cur_y,
                previous,
                pages.last_mut().unwrap(),
            );
            previous = Some(band_end - 1);
            index = band_end;
            continue;
        }

        if !oversized {
            let page_idx = pages.len() - 1;
            nav.record_table_row(row, page_idx, *cur_y);
            emit_whole_row(
                table,
                index,
                &col_left,
                &col_right,
                *cur_y,
                previous,
                pages.last_mut().unwrap(),
            );
            *cur_y += row.height_pt + spacing;
            previous = Some(index);
            index += 1;
            continue;
        }
        let ov_page_idx = pages.len() - 1;
        nav.record_table_row(row, ov_page_idx, *cur_y);

        let mut cells: Vec<_> = row
            .cells
            .iter()
            .map(|cell| CellFragment {
                cell,
                next_line: 0,
                next_y: cell_text_top(cell, row.height_pt),
                remaining_text: cell.lines.iter().map(|line| line.line_height_pt).sum(),
            })
            .collect();
        if cells.iter().any(|state| {
            state
                .cell
                .lines
                .iter()
                .any(|line| line.line_height_pt > capacity + 1e-4)
        }) {
            return Err(indivisible_error(
                diagnostics,
                "table cell line exceeds the page area below its header",
            ));
        }
        let mut consumed = 0.0;
        let mut remaining = row.height_pt;
        loop {
            let height = remaining.min((content_bottom_limit - *cur_y).max(0.0));
            if height > 1e-4 {
                let page = pages.last_mut().unwrap();
                let first = consumed == 0.0;
                for state in &mut cells {
                    while let Some(line) = state.cell.lines.get(state.next_line) {
                        if state.next_y + line.line_height_pt > height + 1e-4 {
                            state.next_y = (state.next_y - height).max(0.0);
                            remaining = remaining.max(
                                height
                                    + state.next_y
                                    + state.remaining_text
                                    + state.cell.padding_bottom_pt
                                    + state.cell.border_bottom_pt,
                            );
                            break;
                        }
                        emit_cell_line(
                            state.cell,
                            line,
                            col_left[state.cell.col_index],
                            *cur_y + state.next_y,
                            page,
                        );
                        state.next_y += line.line_height_pt;
                        state.next_line += 1;
                        state.remaining_text -= line.line_height_pt;
                    }
                }
                let last = remaining <= height + 1e-4;
                emit_row_chrome(
                    table, index, &col_left, &col_right, *cur_y, height, first, last, page,
                );
                if first {
                    emit_horizontal_edge(
                        table,
                        &col_left,
                        &col_right,
                        shared_edge(previous, index),
                        *cur_y,
                        &mut page.strokes,
                    );
                } else if let Some(header) = previous {
                    emit_horizontal_edge(
                        table,
                        &col_left,
                        &col_right,
                        header + 1,
                        *cur_y,
                        &mut page.strokes,
                    );
                }
                *cur_y += height;
                consumed += height;
                remaining -= height;
                if last {
                    *cur_y += spacing;
                    previous = Some(index);
                    break;
                }
            } else if let Some(last) = previous {
                emit_horizontal_edge(
                    table,
                    &col_left,
                    &col_right,
                    last + 1,
                    *cur_y,
                    &mut pages.last_mut().unwrap().strokes,
                );
            }
            push_new_page(pages, layout, limits, diagnostics)?;
            *cur_y = content_top + spacing + if header_count > 0 { top_half } else { 0.0 };
            reserve_fragment_glyphs(glyphs_remaining, header_glyphs, diagnostics)?;
            previous = emit_repeated_header(
                table,
                header_count,
                &col_left,
                &col_right,
                spacing,
                cur_y,
                pages.last_mut().unwrap(),
            );
        }
        index += 1;
    }

    if let Some(last) = previous {
        emit_horizontal_edge(
            table,
            &col_left,
            &col_right,
            last + 1,
            *cur_y - spacing,
            &mut pages.last_mut().unwrap().strokes,
        );
        *cur_y += collapsed_edge_half_width(table, last + 1);
    }
    Ok(())
}

fn row_span_band_end(table: &LayoutTable, start: usize) -> usize {
    let mut end = start + 1;
    let mut i = start;
    while i < end {
        for cell in &table.rows[i].cells {
            if cell.rowspan > 1 {
                end = end.max((i + cell.rowspan).min(table.rows.len()));
            }
        }
        i += 1;
    }
    end
}

fn row_keep_group(table: &LayoutTable, start: usize) -> (usize, f32) {
    let Some(_) = table.rows.get(start) else {
        return (start, 0.0);
    };
    let mut end = row_span_band_end(table, start);
    let spacing = if table.border_collapse == BorderCollapse::Separate {
        table.border_spacing_pt.max(0.0)
    } else {
        0.0
    };
    let mut height: f32 = table.rows[start..end]
        .iter()
        .map(|r| r.height_pt + spacing)
        .sum();
    while end < table.rows.len() {
        if !avoided_boundary(
            table.rows[end - 1].break_after,
            table.rows[end].break_before,
        ) {
            break;
        }
        let next_end = row_span_band_end(table, end);
        for r in &table.rows[end..next_end] {
            height += r.height_pt + spacing;
        }
        end = next_end;
    }
    (end, height)
}

struct CellFragment<'a> {
    cell: &'a LayoutTableCell,
    next_line: usize,
    next_y: f32,
    remaining_text: f32,
}

fn indivisible_error(diagnostics: &[Diagnostic], message: &str) -> RenderError {
    RenderError::new(
        ErrorCode::UnsupportedFeature,
        PipelineStage::Fragmentation,
        message,
        diagnostics.to_vec(),
    )
}

fn cell_text_top(cell: &LayoutTableCell, row_height: f32) -> f32 {
    let top = cell.border_top_pt + cell.padding_top_pt;
    let text_height: f32 = cell.lines.iter().map(|line| line.line_height_pt).sum();
    let spare =
        (row_height - top - cell.border_bottom_pt - cell.padding_bottom_pt - text_height).max(0.0);
    top + match cell.vertical_align {
        VerticalAlign::Top | VerticalAlign::Baseline => 0.0,
        VerticalAlign::Middle => spare * 0.5,
        VerticalAlign::Bottom => spare,
    }
}

fn emit_cell_line(
    cell: &LayoutTableCell,
    line: &LayoutLine,
    x: f32,
    y: f32,
    page: &mut PageFragment,
) {
    emit_line_to_page(
        page,
        x + cell.border_left_pt + cell.padding_left_pt,
        y,
        cell.content_width_pt,
        line,
    );
}

fn shared_edge(previous: Option<usize>, current: usize) -> usize {
    previous.map_or(current, |row| row + 1)
}

fn emit_repeated_header(
    table: &LayoutTable,
    count: usize,
    col_left: &[f32],
    col_right: &[f32],
    spacing: f32,
    cur_y: &mut f32,
    page: &mut PageFragment,
) -> Option<usize> {
    let mut previous = None;
    for index in 0..count {
        emit_whole_row(table, index, col_left, col_right, *cur_y, previous, page);
        *cur_y += table.rows[index].height_pt + spacing;
        previous = Some(index);
    }
    previous
}

#[allow(clippy::too_many_arguments)]
fn emit_whole_band(
    table: &LayoutTable,
    band_start: usize,
    band_end: usize,
    col_left: &[f32],
    col_right: &[f32],
    spacing: f32,
    cur_y: &mut f32,
    previous: Option<usize>,
    page: &mut PageFragment,
) {
    // 1. Emit row backgrounds for the whole band first so spanned cell backgrounds aren't occluded.
    let mut ry = *cur_y;
    for r in band_start..band_end {
        let row = &table.rows[r];
        if let Some(color) = row.background_color
            && row.height_pt > 0.0
        {
            page.fills.push(PositionedRect {
                x_pt: col_left[0] - spacing,
                y_top_pt: ry,
                width_pt: table.width_pt,
                height_pt: row.height_pt,
                color,
                border_radius_pt: 0.0,
                opacity: 1.0,
            });
        }
        ry += row.height_pt + spacing;
    }

    // 2. Emit cell chrome, edges, and text for each row in the band.
    let mut prev = previous;
    for r in band_start..band_end {
        let row = &table.rows[r];
        emit_row_chrome_inner(
            table,
            r,
            col_left,
            col_right,
            *cur_y,
            row.height_pt,
            true,
            true,
            false,
            page,
        );
        emit_horizontal_edge(
            table,
            col_left,
            col_right,
            shared_edge(prev, r),
            *cur_y,
            &mut page.strokes,
        );
        for cell in &row.cells {
            let cell_h = if cell.rowspan > 1 {
                cell.spanned_height_pt
            } else {
                row.height_pt
            };
            let mut line_y = *cur_y + cell_text_top(cell, cell_h);
            for line in &cell.lines {
                emit_cell_line(cell, line, col_left[cell.col_index], line_y, page);
                line_y += line.line_height_pt;
            }
        }
        *cur_y += row.height_pt + spacing;
        prev = Some(r);
    }
}

fn emit_whole_row(
    table: &LayoutTable,
    index: usize,
    col_left: &[f32],
    col_right: &[f32],
    y: f32,
    previous: Option<usize>,
    page: &mut PageFragment,
) {
    let row = &table.rows[index];
    emit_row_chrome(
        table,
        index,
        col_left,
        col_right,
        y,
        row.height_pt,
        true,
        true,
        page,
    );
    emit_horizontal_edge(
        table,
        col_left,
        col_right,
        shared_edge(previous, index),
        y,
        &mut page.strokes,
    );
    for cell in &row.cells {
        let cell_h = if cell.rowspan > 1 {
            cell.spanned_height_pt
        } else {
            row.height_pt
        };
        let mut line_y = y + cell_text_top(cell, cell_h);
        for line in &cell.lines {
            emit_cell_line(cell, line, col_left[cell.col_index], line_y, page);
            line_y += line.line_height_pt;
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn emit_row_chrome(
    table: &LayoutTable,
    index: usize,
    col_left: &[f32],
    col_right: &[f32],
    y: f32,
    height: f32,
    first: bool,
    last: bool,
    page: &mut PageFragment,
) {
    emit_row_chrome_inner(
        table, index, col_left, col_right, y, height, first, last, true, page,
    );
}

#[allow(clippy::too_many_arguments)]
fn emit_row_chrome_inner(
    table: &LayoutTable,
    index: usize,
    col_left: &[f32],
    col_right: &[f32],
    y: f32,
    height: f32,
    first: bool,
    last: bool,
    emit_row_bg: bool,
    page: &mut PageFragment,
) {
    if height <= 0.0 {
        return;
    }
    let row = &table.rows[index];
    let spacing = if table.border_collapse == BorderCollapse::Separate {
        table.border_spacing_pt.max(0.0)
    } else {
        0.0
    };
    if emit_row_bg && let Some(color) = row.background_color {
        page.fills.push(PositionedRect {
            x_pt: col_left[0] - spacing,
            y_top_pt: y,
            width_pt: table.width_pt,
            height_pt: height,
            color,
            border_radius_pt: 0.0,
            opacity: 1.0,
        });
    }
    for cell in &row.cells {
        let col = cell.col_index;
        let end_col = (col + cell.colspan - 1).min(col_right.len() - 1);
        let cell_w = (col_right[end_col] - col_left[col]).max(0.0);
        let cell_h = if cell.rowspan > 1 && first && last {
            cell.spanned_height_pt
        } else {
            height
        };
        if let Some(color) = cell.background_color {
            page.fills.push(PositionedRect {
                x_pt: col_left[col],
                y_top_pt: y,
                width_pt: cell_w,
                height_pt: cell_h,
                color,
                border_radius_pt: 0.0,
                opacity: 1.0,
            });
        }
        if table.border_collapse == BorderCollapse::Separate {
            let mut borders = table.cell_borders[index][col];
            if !first {
                borders.top.width_pt = 0.0;
            }
            if !last {
                borders.bottom.width_pt = 0.0;
            }
            emit_box_border_strokes(
                &mut page.strokes,
                col_left[col],
                y,
                cell_w,
                cell_h,
                borders,
                1.0,
            );
        }
    }
    if table.border_collapse == BorderCollapse::Collapse {
        for (c, seg) in table.v_borders[index].iter().enumerate() {
            if seg.width_pt > 0.0 {
                let vx = if c < col_left.len() {
                    col_left[c]
                } else {
                    *col_right.last().unwrap()
                };
                page.strokes.push(PositionedStroke {
                    x1_pt: vx,
                    y1_top_pt: y,
                    x2_pt: vx,
                    y2_top_pt: y + height,
                    width_pt: seg.width_pt,
                    style: seg.style,
                    color: seg.color,
                    opacity: 1.0,
                });
            }
        }
    }
}

fn emit_horizontal_edge(
    table: &LayoutTable,
    col_left: &[f32],
    col_right: &[f32],
    index: usize,
    y: f32,
    strokes: &mut Vec<PositionedStroke>,
) {
    if table.border_collapse == BorderCollapse::Collapse {
        for (col, seg) in table.h_borders[index].iter().enumerate() {
            if seg.width_pt > 0.0 {
                strokes.push(PositionedStroke {
                    x1_pt: col_left[col],
                    y1_top_pt: y,
                    x2_pt: col_right[col],
                    y2_top_pt: y,
                    width_pt: seg.width_pt,
                    style: seg.style,
                    color: seg.color,
                    opacity: 1.0,
                });
            }
        }
    }
}

fn reserve_fragment_glyphs(
    remaining: &mut usize,
    needed: usize,
    diagnostics: &[Diagnostic],
) -> Result<(), RenderError> {
    *remaining = remaining.checked_sub(needed).ok_or_else(|| {
        RenderError::new(
            ErrorCode::LimitExceeded,
            PipelineStage::Fragmentation,
            "repeated page content exceeds max_glyphs",
            diagnostics.to_vec(),
        )
    })?;
    Ok(())
}

fn render_page_margin_boxes(
    layout: &LayoutDocument,
    fonts: &FontCatalog,
    mode: CompatibilityMode,
    limits: &RenderLimits,
    diagnostics: &mut Vec<Diagnostic>,
    pages: &mut [PageFragment],
    glyphs_remaining: &mut usize,
) -> Result<(), RenderError> {
    let total_pages = pages.len();
    let content_w = layout.page_width_pt - layout.content_left_pt - layout.content_right_pt;
    let ps = &layout.page_style;

    for (idx, page) in pages.iter_mut().enumerate() {
        let page_num = idx + 1;
        let boxes: [(Option<&PageMarginBoxStyle>, bool); 6] = [
            (ps.top_left.as_ref(), true),
            (ps.top_center.as_ref(), true),
            (ps.top_right.as_ref(), true),
            (ps.bottom_left.as_ref(), false),
            (ps.bottom_center.as_ref(), false),
            (ps.bottom_right.as_ref(), false),
        ];

        let mut occupied = [Vec::<(f32, f32)>::new(), Vec::new()];
        for (slot, (box_opt, is_top)) in boxes.into_iter().enumerate() {
            let Some(box_style) = box_opt else {
                continue;
            };
            let content = ps
                .overrides
                .content(page_num, slot)
                .unwrap_or(&box_style.content);
            if content.is_empty() {
                continue;
            }
            // Selectors and destinations use the physical page, even when folios start at zero.
            let folio = ps
                .overrides
                .first_number()
                .checked_add(idx)
                .ok_or_else(|| {
                    RenderError::new(
                        ErrorCode::LimitExceeded,
                        PipelineStage::Fragmentation,
                        "Page counter overflow",
                        diagnostics.clone(),
                    )
                })?;
            let text = evaluate_margin_content(content, folio, total_pages);
            if text.is_empty() {
                continue;
            }
            let line =
                shape_margin_box_line(&text, &box_style.style, fonts, mode, limits, diagnostics)?;
            reserve_fragment_glyphs(
                glyphs_remaining,
                line.runs.iter().map(|run| run.glyphs.len()).sum(),
                diagnostics,
            )?;
            let band_top = if is_top {
                0.0
            } else {
                layout.page_height_pt - layout.content_bottom_pt
            };
            let band_height = if is_top {
                layout.content_top_pt
            } else {
                layout.content_bottom_pt
            };
            let height = line.line_height_pt.max(line.ascent_pt - line.descent_pt);
            let horizontal_space = content_w - line.width_pt;
            if height > band_height + 1e-4 || horizontal_space < -1e-4 {
                return Err(RenderError::new(
                    ErrorCode::UnsupportedFeature,
                    PipelineStage::Fragmentation,
                    format!("page margin text does not fit on page {page_num}"),
                    diagnostics.to_vec(),
                ));
            }
            let x = match line.text_align {
                TextAlign::Left | TextAlign::Justify | TextAlign::Start => 0.0,
                TextAlign::Center => horizontal_space * 0.5,
                TextAlign::Right | TextAlign::End => horizontal_space,
            }
            .max(0.0);
            let right = x + line.width_pt;
            let intervals = &mut occupied[usize::from(!is_top)];
            if intervals
                .iter()
                .any(|&(left, end)| x < end - 1e-4 && right > left + 1e-4)
            {
                return Err(RenderError::new(
                    ErrorCode::UnsupportedFeature,
                    PipelineStage::Fragmentation,
                    format!("page margin text overlaps on page {page_num}"),
                    diagnostics.to_vec(),
                ));
            }
            intervals.push((x, right));
            let y_top_pt = band_top + ((band_height - height) * 0.5).max(0.0);
            page.lines.push(PositionedLine {
                x_pt: layout.content_left_pt,
                y_top_pt,
                available_width_pt: content_w,
                line,
                margin_artifact: Some(if is_top {
                    MarginArtifact::Header
                } else {
                    MarginArtifact::Footer
                }),
            });
        }
    }

    Ok(())
}

// Infer only from page counters, not surrounding prose or total-page counters.
// Each page must expose at least one counter and all counters must agree.
fn infer_page_labels(ps: &crate::styles::PageStyle, count: usize) -> Option<Vec<String>> {
    let boxes = [
        ps.top_left.as_ref(),
        ps.top_center.as_ref(),
        ps.top_right.as_ref(),
        ps.bottom_left.as_ref(),
        ps.bottom_center.as_ref(),
        ps.bottom_right.as_ref(),
    ];
    let mut labels = Vec::with_capacity(count);
    for idx in 0..count {
        let folio = ps.overrides.first_number().checked_add(idx)?;
        let mut label: Option<String> = None;
        for (slot, b) in boxes.iter().enumerate() {
            let Some(b) = b else { continue };
            let content = ps.overrides.content(idx + 1, slot).unwrap_or(&b.content);
            for part in content {
                let is_page = matches!(
                    part,
                    PageMarginContentPart::CounterPage
                        | PageMarginContentPart::StyledCounter { total: false, .. }
                );
                if !is_page {
                    continue;
                }
                let current = evaluate_margin_content(std::slice::from_ref(part), folio, count);
                if label.as_ref().is_some_and(|previous| previous != &current) {
                    return None;
                }
                label = Some(current);
            }
        }
        labels.push(label?);
    }
    if labels
        .iter()
        .enumerate()
        .all(|(i, label)| *label == (i + 1).to_string())
    {
        None
    } else {
        Some(labels)
    }
}

fn evaluate_margin_content(
    parts: &[PageMarginContentPart],
    page_num: usize,
    total_pages: usize,
) -> String {
    let mut out = String::new();
    for part in parts {
        match part {
            PageMarginContentPart::StyledCounter { total, format } => {
                use crate::styles::PageNumberFormat;
                let n = if *total { total_pages } else { page_num };
                let label = match (format, i32::try_from(n)) {
                    (PageNumberFormat::LeadingZero, _) => format!("{n:02}"),
                    (PageNumberFormat::Roman { upper }, Ok(value)) => {
                        crate::layout::encode_roman(value, *upper)
                    }
                    (PageNumberFormat::Alpha { upper }, Ok(value)) => {
                        crate::layout::encode_alpha(value, *upper)
                    }
                    (_, Err(_)) => n.to_string(),
                };
                out.push_str(&label);
            }
            PageMarginContentPart::Text(t) => out.push_str(t),
            PageMarginContentPart::CounterPage => out.push_str(&page_num.to_string()),
            PageMarginContentPart::CounterPages => out.push_str(&total_pages.to_string()),
        }
    }
    out
}

#[cfg(test)]
mod page_label_tests {
    use super::*;
    use crate::styles::{ComputedStyle, PageNumberFormat, PageStyle};

    fn with_content(content: Vec<PageMarginContentPart>) -> PageStyle {
        PageStyle {
            bottom_center: Some(PageMarginBoxStyle {
                content,
                style: ComputedStyle::root_default(&crate::options::PageOptions::default()),
            }),
            ..PageStyle::default()
        }
    }

    #[test]
    fn labels_require_unambiguous_counters_and_omit_default() {
        assert_eq!(infer_page_labels(&PageStyle::default(), 3), None);
        assert_eq!(
            infer_page_labels(&with_content(vec![PageMarginContentPart::CounterPage]), 3),
            None
        );
        let mut conflicting = with_content(vec![PageMarginContentPart::CounterPage]);
        conflicting.top_left = Some(PageMarginBoxStyle {
            content: vec![PageMarginContentPart::StyledCounter {
                total: false,
                format: PageNumberFormat::LeadingZero,
            }],
            style: ComputedStyle::root_default(&crate::options::PageOptions::default()),
        });
        assert_eq!(infer_page_labels(&conflicting, 3), None);
    }

    #[test]
    fn labels_match_css_alphabetic_and_leading_zero() {
        let alpha = with_content(vec![PageMarginContentPart::StyledCounter {
            total: false,
            format: PageNumberFormat::Alpha { upper: true },
        }]);
        let labels = infer_page_labels(&alpha, 28).unwrap();
        assert_eq!(&labels[25..], &["Z", "AA", "AB"]);
        let zero = with_content(vec![PageMarginContentPart::StyledCounter {
            total: false,
            format: PageNumberFormat::LeadingZero,
        }]);
        assert_eq!(infer_page_labels(&zero, 2).unwrap(), ["01", "02"]);
        let roman = with_content(vec![PageMarginContentPart::StyledCounter {
            total: false,
            format: PageNumberFormat::Roman { upper: false },
        }]);
        assert_eq!(infer_page_labels(&roman, 3).unwrap(), ["i", "ii", "iii"]);
    }
}
