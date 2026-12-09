//! Stage 5: Pagination, box/table geometry placement, vertical fragmentation, and `@page` margin counters.

use std::sync::Arc;

use crate::assets::DecodedImage;
use crate::diagnostics::{CompatibilityMode, Diagnostic, ErrorCode, PipelineStage, RenderError};
use crate::fonts::FontCatalog;
use crate::layout::{
    LayoutBlock, LayoutDocument, LayoutLine, LayoutTable, LayoutTableCell, LayoutTableRow,
    shape_margin_box_line,
};
use crate::options::RenderLimits;
use crate::styles::{
    BorderCollapse, BreakValue, Color, PageMarginBoxStyle, PageMarginContentPart, TextAlign,
    VerticalAlign,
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
}

/// A stroked border segment on a page (coordinates relative to page top-left).
#[derive(Debug, Clone, PartialEq)]
pub struct PositionedStroke {
    pub x1_pt: f32,
    pub y1_top_pt: f32,
    pub x2_pt: f32,
    pub y2_top_pt: f32,
    pub width_pt: f32,
    pub color: Color,
}

/// A single positioned line fragment on a page (coordinates relative to page top-left).
#[derive(Debug, Clone, PartialEq)]
pub struct PositionedLine {
    pub x_pt: f32,
    pub y_top_pt: f32,
    pub available_width_pt: f32,
    pub line: LayoutLine,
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

/// A single page fragment.
#[derive(Debug, Clone, PartialEq)]
pub struct PageFragment {
    pub page_index: usize,
    pub width_pt: f32,
    pub height_pt: f32,
    pub fills: Vec<PositionedRect>,
    pub strokes: Vec<PositionedStroke>,
    pub lines: Vec<PositionedLine>,
    pub images: Vec<PositionedImage>,
    pub svgs: Vec<PositionedSvg>,
}

/// Stage 5 intermediate representation snapshot.
#[derive(Debug, Clone, PartialEq)]
pub struct PaginatedDocument {
    pub title: Option<String>,
    pub lang: Option<String>,
    pub pages: Vec<PageFragment>,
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
        lines: Vec::new(),
        images: Vec::new(),
        svgs: Vec::new(),
    }];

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
            // Preserve the remaining suffix even if the full group did not fit
            // after a retained top margin or another forced boundary.
            if keep_heights[index] <= capacity + 1e-4 {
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
            )?;
        }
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

    Ok(PaginatedDocument {
        title: layout.title.clone(),
        lang: layout.lang.clone(),
        pages,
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

fn block_height(block: &LayoutBlock) -> f32 {
    if let Some(table) = &block.table {
        return table.rows.iter().map(|row| row.height_pt).sum();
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
        || (block.break_inside == BreakValue::Avoid && full_height <= capacity + 1e-4)
    {
        return full_height;
    }
    block.lines.first().map_or(full_height, |line| {
        block.borders.top.width_pt + block.padding_top_pt + line.line_height_pt
    })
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
) -> Result<(), RenderError> {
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
    let text_x = x + block.borders.left.width_pt + block.padding_left_pt;

    if block
        .lines
        .iter()
        .any(|line| line.line_height_pt > bottom - top + 1e-4)
    {
        return Err(RenderError::new(
            ErrorCode::UnsupportedFeature,
            PipelineStage::Fragmentation,
            "block contains an indivisible line taller than the page area",
            diagnostics.to_vec(),
        ));
    }

    loop {
        let start = *y;
        let prefix_here = prefix.min((bottom - *y).max(0.0));
        *y += prefix_here;
        prefix -= prefix_here;
        let page = pages.last_mut().unwrap();

        while let Some(line) = block.lines.get(next) {
            if prefix > 0.0 || *y + line.line_height_pt > bottom + 1e-4 {
                break;
            }
            emit_line_to_page(page, text_x, *y, block.available_width_pt, line);
            *y += line.line_height_pt;
            next += 1;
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
                    y_top_pt: start,
                    width_pt: block.box_width_pt,
                    height_pt: height,
                    color,
                });
            }
            let mut borders = block.borders;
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
            emit_box_border_strokes(
                &mut page.strokes,
                x,
                start,
                block.box_width_pt,
                height,
                borders,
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

fn page_has_content(page: &PageFragment) -> bool {
    !page.lines.is_empty()
        || !page.fills.is_empty()
        || !page.strokes.is_empty()
        || !page.images.is_empty()
        || !page.svgs.is_empty()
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
    borders: crate::layout::ResolvedBorders,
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
        });
    }
    emit_box_border_strokes(
        &mut page.strokes,
        border_x,
        border_y,
        border_box_width_pt,
        border_box_height_pt,
        borders,
    );
}

fn emit_line_to_page(
    page: &mut PageFragment,
    x_pt: f32,
    y_top_pt: f32,
    available_width_pt: f32,
    line: &LayoutLine,
) {
    let align_offset = match line.text_align {
        TextAlign::Left => 0.0,
        TextAlign::Center => ((available_width_pt - line.width_pt) * 0.5).max(0.0),
        TextAlign::Right => (available_width_pt - line.width_pt).max(0.0),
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
        );
        page.svgs.push(PositionedSvg {
            x_pt: x_pt + align_offset + svg.x_offset_pt,
            y_top_pt: y_top_pt + svg.y_offset_pt,
            width_pt: svg.width_pt,
            height_pt: svg.height_pt,
            picture: svg.picture.clone(),
        });
    }
    page.lines.push(PositionedLine {
        x_pt,
        y_top_pt,
        available_width_pt,
        line: line.clone(),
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
        lines: Vec::new(),
        images: Vec::new(),
        svgs: Vec::new(),
    });
    Ok(())
}

fn emit_box_border_strokes(
    strokes: &mut Vec<PositionedStroke>,
    x: f32,
    y_top: f32,
    width: f32,
    height: f32,
    borders: crate::layout::ResolvedBorders,
) {
    if borders.top.width_pt > 0.0 {
        let half = borders.top.width_pt * 0.5;
        strokes.push(PositionedStroke {
            x1_pt: x,
            y1_top_pt: y_top + half,
            x2_pt: x + width,
            y2_top_pt: y_top + half,
            width_pt: borders.top.width_pt,
            color: borders.top.color,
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
            color: borders.bottom.color,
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
            color: borders.left.color,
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
            color: borders.right.color,
        });
    }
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
) -> Result<(), RenderError> {
    if table.rows.is_empty() || table.col_widths_pt.is_empty() {
        return Ok(());
    }

    let mut col_x = Vec::with_capacity(table.col_widths_pt.len() + 1);
    let mut cx = x_left;
    col_x.push(cx);
    for w in &table.col_widths_pt {
        cx += *w;
        col_x.push(cx);
    }

    let header_count = table.rows.iter().take_while(|row| row.is_header).count();
    let header_height: f32 = table.rows[..header_count]
        .iter()
        .map(|row| row.height_pt)
        .sum();
    let header_glyphs = table.rows[..header_count]
        .iter()
        .flat_map(|row| &row.cells)
        .flat_map(|cell| &cell.lines)
        .flat_map(|line| &line.runs)
        .map(|run| run.glyphs.len())
        .sum();
    let page_height = content_bottom_limit - content_top;
    let mut previous = None;
    let (first_group_end, first_group_height) = row_keep_group(&table.rows, header_count);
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
    for (index, row) in table.rows.iter().enumerate() {
        let repeated_height = if index >= header_count {
            header_height
        } else {
            0.0
        };
        let capacity = page_height - repeated_height;
        let oversized = row.height_pt > capacity + 1e-4;
        let forced = index > header_count
            && forced_boundary(table.rows[index - 1].break_after, row.break_before);
        let mut required = row.height_pt;
        if index >= keep_until {
            let (end, group_height) = row_keep_group(&table.rows, index);
            keep_until = end;
            if group_height <= capacity + 1e-4 {
                required = group_height;
            }
        }
        // Keep the initial header group and the first body row together.
        if index == 0 && header_count > 0 {
            required = header_height + first_body_height;
        }
        if header_height > page_height + 1e-4 || (capacity <= 1e-4 && row.height_pt > 0.0) {
            return Err(indivisible_table_error(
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
                    &col_x,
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
            *cur_y = content_top;
            previous = None;
            if index >= header_count {
                reserve_fragment_glyphs(glyphs_remaining, header_glyphs, diagnostics)?;
                previous = emit_repeated_header(
                    table,
                    header_count,
                    &col_x,
                    cur_y,
                    pages.last_mut().unwrap(),
                );
            }
        }

        if !oversized {
            emit_whole_row(
                table,
                index,
                &col_x,
                *cur_y,
                previous,
                pages.last_mut().unwrap(),
            );
            *cur_y += row.height_pt;
            previous = Some(index);
            continue;
        }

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
            return Err(indivisible_table_error(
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
                // A line that crosses this boundary starts at the next fragment's top.
                // Each cell advances independently so different font sizes cannot deadlock a row.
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
                            col_x[state.cell.col_index],
                            *cur_y + state.next_y,
                            page,
                        );
                        state.next_y += line.line_height_pt;
                        state.next_line += 1;
                        state.remaining_text -= line.line_height_pt;
                    }
                }
                let last = remaining <= height + 1e-4;
                emit_row_chrome(table, index, &col_x, *cur_y, height, first, last, page);
                if first {
                    emit_horizontal_edge(
                        table,
                        &col_x,
                        shared_edge(previous, index),
                        *cur_y,
                        &mut page.strokes,
                    );
                } else if let Some(header) = previous {
                    emit_horizontal_edge(table, &col_x, header + 1, *cur_y, &mut page.strokes);
                }
                *cur_y += height;
                consumed += height;
                remaining -= height;
                if last {
                    previous = Some(index);
                    break;
                }
            } else if let Some(last) = previous {
                emit_horizontal_edge(
                    table,
                    &col_x,
                    last + 1,
                    *cur_y,
                    &mut pages.last_mut().unwrap().strokes,
                );
            }
            push_new_page(pages, layout, limits, diagnostics)?;
            *cur_y = content_top;
            reserve_fragment_glyphs(glyphs_remaining, header_glyphs, diagnostics)?;
            previous = emit_repeated_header(
                table,
                header_count,
                &col_x,
                cur_y,
                pages.last_mut().unwrap(),
            );
        }
    }

    if let Some(last) = previous {
        emit_horizontal_edge(
            table,
            &col_x,
            last + 1,
            *cur_y,
            &mut pages.last_mut().unwrap().strokes,
        );
    }
    Ok(())
}

fn row_keep_group(rows: &[LayoutTableRow], start: usize) -> (usize, f32) {
    let Some(first) = rows.get(start) else {
        return (start, 0.0);
    };
    let mut end = start + 1;
    let mut height = first.height_pt;
    while let Some(next) = rows.get(end) {
        if !avoided_boundary(rows[end - 1].break_after, next.break_before) {
            break;
        }
        height += next.height_pt;
        end += 1;
    }
    (end, height)
}

struct CellFragment<'a> {
    cell: &'a LayoutTableCell,
    next_line: usize,
    next_y: f32,
    remaining_text: f32,
}

fn indivisible_table_error(diagnostics: &[Diagnostic], message: &str) -> RenderError {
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
    col_x: &[f32],
    cur_y: &mut f32,
    page: &mut PageFragment,
) -> Option<usize> {
    let mut previous = None;
    for index in 0..count {
        emit_whole_row(table, index, col_x, *cur_y, previous, page);
        *cur_y += table.rows[index].height_pt;
        previous = Some(index);
    }
    previous
}

fn emit_whole_row(
    table: &LayoutTable,
    index: usize,
    col_x: &[f32],
    y: f32,
    previous: Option<usize>,
    page: &mut PageFragment,
) {
    let row = &table.rows[index];
    emit_row_chrome(table, index, col_x, y, row.height_pt, true, true, page);
    emit_horizontal_edge(
        table,
        col_x,
        shared_edge(previous, index),
        y,
        &mut page.strokes,
    );
    for cell in &row.cells {
        let mut line_y = y + cell_text_top(cell, row.height_pt);
        for line in &cell.lines {
            emit_cell_line(cell, line, col_x[cell.col_index], line_y, page);
            line_y += line.line_height_pt;
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn emit_row_chrome(
    table: &LayoutTable,
    index: usize,
    col_x: &[f32],
    y: f32,
    height: f32,
    first: bool,
    last: bool,
    page: &mut PageFragment,
) {
    if height <= 0.0 {
        return;
    }
    let row = &table.rows[index];
    if let Some(color) = row.background_color {
        page.fills.push(PositionedRect {
            x_pt: col_x[0],
            y_top_pt: y,
            width_pt: table.width_pt,
            height_pt: height,
            color,
        });
    }
    for cell in &row.cells {
        let col = cell.col_index;
        if let Some(color) = cell.background_color {
            page.fills.push(PositionedRect {
                x_pt: col_x[col],
                y_top_pt: y,
                width_pt: cell.col_width_pt,
                height_pt: height,
                color,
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
                col_x[col],
                y,
                cell.col_width_pt,
                height,
                borders,
            );
        }
    }
    if table.border_collapse == BorderCollapse::Collapse {
        for (&x, seg) in col_x.iter().zip(&table.v_borders[index]) {
            if seg.width_pt > 0.0 {
                page.strokes.push(PositionedStroke {
                    x1_pt: x,
                    y1_top_pt: y,
                    x2_pt: x,
                    y2_top_pt: y + height,
                    width_pt: seg.width_pt,
                    color: seg.color,
                });
            }
        }
    }
}

fn emit_horizontal_edge(
    table: &LayoutTable,
    col_x: &[f32],
    index: usize,
    y: f32,
    strokes: &mut Vec<PositionedStroke>,
) {
    if table.border_collapse == BorderCollapse::Collapse {
        for (col, seg) in table.h_borders[index].iter().enumerate() {
            if seg.width_pt > 0.0 {
                strokes.push(PositionedStroke {
                    x1_pt: col_x[col],
                    y1_top_pt: y,
                    x2_pt: col_x[col + 1],
                    y2_top_pt: y,
                    width_pt: seg.width_pt,
                    color: seg.color,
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
            "repeated headers and page margin text exceed max_glyphs",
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
        for (box_opt, is_top) in boxes {
            let Some(box_style) = box_opt else {
                continue;
            };
            if box_style.content.is_empty() {
                continue;
            }
            let text = evaluate_margin_content(&box_style.content, page_num, total_pages);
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
                TextAlign::Left => 0.0,
                TextAlign::Center => horizontal_space * 0.5,
                TextAlign::Right => horizontal_space,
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
            });
        }
    }

    Ok(())
}

fn evaluate_margin_content(
    parts: &[PageMarginContentPart],
    page_num: usize,
    total_pages: usize,
) -> String {
    let mut out = String::new();
    for part in parts {
        match part {
            PageMarginContentPart::Text(t) => out.push_str(t),
            PageMarginContentPart::CounterPage => out.push_str(&page_num.to_string()),
            PageMarginContentPart::CounterPages => out.push_str(&total_pages.to_string()),
        }
    }
    out
}
