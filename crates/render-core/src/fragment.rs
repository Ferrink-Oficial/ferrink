//! Stage 5: Pagination, box/table geometry placement, vertical fragmentation, and `@page` margin counters.

use crate::diagnostics::{CompatibilityMode, Diagnostic, ErrorCode, PipelineStage, RenderError};
use crate::fonts::FontCatalog;
use crate::layout::{LayoutDocument, LayoutLine, LayoutTable, shape_margin_box_line};
use crate::options::RenderLimits;
use crate::styles::{
    BorderCollapse, BreakValue, Color, PageMarginBoxStyle, PageMarginContentPart, TextAlign,
    VerticalAlign,
};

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

/// A single page fragment.
#[derive(Debug, Clone, PartialEq)]
pub struct PageFragment {
    pub page_index: usize,
    pub width_pt: f32,
    pub height_pt: f32,
    pub fills: Vec<PositionedRect>,
    pub strokes: Vec<PositionedStroke>,
    pub lines: Vec<PositionedLine>,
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
    let content_bottom_limit =
        (layout.page_height_pt - layout.content_bottom_pt).max(content_top + 1.0);

    let mut pages = vec![PageFragment {
        page_index: 0,
        width_pt: layout.page_width_pt,
        height_pt: layout.page_height_pt,
        fills: Vec::new(),
        strokes: Vec::new(),
        lines: Vec::new(),
    }];

    let mut cur_y = content_top;
    let mut prev_margin_bottom = 0.0f32;

    for block in &layout.blocks {
        let has_content = page_has_content(pages.last().unwrap());
        if has_content {
            let collapsed_margin = prev_margin_bottom.max(block.margin_top_pt);
            cur_y += collapsed_margin;
        } else {
            cur_y += block.margin_top_pt;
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
            )?;
            prev_margin_bottom = block.margin_bottom_pt;
            continue;
        }

        let content_height: f32 = block.lines.iter().map(|l| l.line_height_pt).sum();
        let chrome_top = block.borders.top.width_pt + block.padding_top_pt;
        let chrome_bottom = block.padding_bottom_pt + block.borders.bottom.width_pt;
        let natural_box_h = chrome_top + content_height + chrome_bottom;
        let box_h = block
            .box_height_pt
            .map(|h| h.max(natural_box_h))
            .unwrap_or(natural_box_h);

        // Simple block break-inside: avoid when whole block fits on a fresh page.
        if block.break_inside == BreakValue::Avoid
            && page_has_content(pages.last().unwrap())
            && cur_y + box_h > content_bottom_limit + 1e-4
            && box_h <= content_bottom_limit - content_top + 1e-4
        {
            push_new_page(&mut pages, layout, limits, diagnostics)?;
            cur_y = content_top;
        }

        let block_has_chrome = block.background_color.is_some()
            || block.borders.top.width_pt > 0.0
            || block.borders.right.width_pt > 0.0
            || block.borders.bottom.width_pt > 0.0
            || block.borders.left.width_pt > 0.0;

        if block_has_chrome {
            let page = pages.last_mut().unwrap();
            let box_y = cur_y;
            if let Some(bg) = block.background_color {
                page.fills.push(PositionedRect {
                    x_pt: x_left,
                    y_top_pt: box_y,
                    width_pt: block.box_width_pt,
                    height_pt: box_h,
                    color: bg,
                });
            }
            emit_box_border_strokes(
                &mut page.strokes,
                x_left,
                box_y,
                block.box_width_pt,
                box_h,
                block.borders,
            );
        }

        let text_x = x_left + block.borders.left.width_pt + block.padding_left_pt;
        cur_y += chrome_top;
        for line in &block.lines {
            let current_page_has_lines = page_has_content(pages.last().unwrap());
            if current_page_has_lines && cur_y + line.line_height_pt > content_bottom_limit + 1e-4 {
                push_new_page(&mut pages, layout, limits, diagnostics)?;
                cur_y = content_top;
            }

            pages.last_mut().unwrap().lines.push(PositionedLine {
                x_pt: text_x,
                y_top_pt: cur_y,
                available_width_pt: block.available_width_pt,
                line: line.clone(),
            });
            cur_y += line.line_height_pt;
        }
        let used_content = content_height;
        let extra_explicit = (box_h - chrome_top - chrome_bottom - used_content).max(0.0);
        cur_y += extra_explicit + chrome_bottom;

        prev_margin_bottom = block.margin_bottom_pt;
    }

    render_page_margin_boxes(layout, fonts, mode, limits, diagnostics, &mut pages)?;

    Ok(PaginatedDocument {
        title: layout.title.clone(),
        lang: layout.lang.clone(),
        pages,
    })
}

fn page_has_content(page: &PageFragment) -> bool {
    !page.lines.is_empty() || !page.fills.is_empty() || !page.strokes.is_empty()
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

    let mut page_slice_start_row = 0usize;
    let mut page_row_ys: Vec<(usize, f32)> = Vec::with_capacity(table.rows.len());

    for (r, row) in table.rows.iter().enumerate() {
        if page_has_content(pages.last().unwrap())
            && *cur_y + row.height_pt > content_bottom_limit + 1e-4
        {
            if table.border_collapse == BorderCollapse::Collapse && !page_row_ys.is_empty() {
                emit_collapsed_borders_slice(
                    table,
                    &col_x,
                    page_slice_start_row,
                    r,
                    &page_row_ys,
                    &mut pages.last_mut().unwrap().strokes,
                );
                page_row_ys.clear();
            }
            push_new_page(pages, layout, limits, diagnostics)?;
            *cur_y = content_top;
            page_slice_start_row = r;
        }

        let row_y = *cur_y;
        page_row_ys.push((r, row_y));
        let page = pages.last_mut().unwrap();

        if let Some(row_bg) = row.background_color {
            page.fills.push(PositionedRect {
                x_pt: x_left,
                y_top_pt: row_y,
                width_pt: table.width_pt,
                height_pt: row.height_pt,
                color: row_bg,
            });
        }

        for (c, cell) in row.cells.iter().enumerate() {
            let cell_x = col_x[c];
            if let Some(cell_bg) = cell.background_color {
                page.fills.push(PositionedRect {
                    x_pt: cell_x,
                    y_top_pt: row_y,
                    width_pt: cell.col_width_pt,
                    height_pt: row.height_pt,
                    color: cell_bg,
                });
            }

            if table.border_collapse == BorderCollapse::Separate
                && let Some(borders) = table.cell_borders.get(r).and_then(|row_b| row_b.get(c))
            {
                emit_box_border_strokes(
                    &mut page.strokes,
                    cell_x,
                    row_y,
                    cell.col_width_pt,
                    row.height_pt,
                    *borders,
                );
            }

            let text_h: f32 = cell.lines.iter().map(|l| l.line_height_pt).sum();
            let inner_h = (row.height_pt
                - cell.border_top_pt
                - cell.border_bottom_pt
                - cell.padding_top_pt
                - cell.padding_bottom_pt)
                .max(0.0);
            let v_offset = match cell.vertical_align {
                VerticalAlign::Top | VerticalAlign::Baseline => 0.0,
                VerticalAlign::Middle => ((inner_h - text_h) * 0.5).max(0.0),
                VerticalAlign::Bottom => (inner_h - text_h).max(0.0),
            };

            let cell_text_x = cell_x + cell.border_left_pt + cell.padding_left_pt;
            let mut line_y = row_y + cell.border_top_pt + cell.padding_top_pt + v_offset;
            for line in &cell.lines {
                page.lines.push(PositionedLine {
                    x_pt: cell_text_x,
                    y_top_pt: line_y,
                    available_width_pt: cell.content_width_pt,
                    line: line.clone(),
                });
                line_y += line.line_height_pt;
            }
        }

        *cur_y += row.height_pt;
    }

    if table.border_collapse == BorderCollapse::Collapse && !page_row_ys.is_empty() {
        emit_collapsed_borders_slice(
            table,
            &col_x,
            page_slice_start_row,
            table.rows.len(),
            &page_row_ys,
            &mut pages.last_mut().unwrap().strokes,
        );
    }

    Ok(())
}

fn emit_collapsed_borders_slice(
    table: &LayoutTable,
    col_x: &[f32],
    row_start: usize,
    row_end: usize,
    page_row_ys: &[(usize, f32)],
    strokes: &mut Vec<PositionedStroke>,
) {
    let col_count = table.col_widths_pt.len();
    if page_row_ys.is_empty() {
        return;
    }

    // Horizontal boundaries: top of first row in slice, and bottom of each row in slice.
    for offset in 0..=page_row_ys.len() {
        let r_idx = row_start + offset;
        let y = if offset < page_row_ys.len() {
            page_row_ys[offset].1
        } else {
            let (last_r, last_y) = page_row_ys[offset - 1];
            last_y + table.rows[last_r].height_pt
        };
        if r_idx >= table.h_borders.len() {
            continue;
        }
        for c in 0..col_count {
            let seg = table.h_borders[r_idx][c];
            if seg.width_pt > 0.0 {
                strokes.push(PositionedStroke {
                    x1_pt: col_x[c],
                    y1_top_pt: y,
                    x2_pt: col_x[c + 1],
                    y2_top_pt: y,
                    width_pt: seg.width_pt,
                    color: seg.color,
                });
            }
        }
    }

    // Vertical boundaries for each row in slice.
    for &(r_idx, row_y) in page_row_ys {
        if r_idx >= row_end || r_idx >= table.v_borders.len() {
            continue;
        }
        let row_h = table.rows[r_idx].height_pt;
        for (c, &x) in col_x.iter().enumerate().take(col_count + 1) {
            let seg = table.v_borders[r_idx][c];
            if seg.width_pt > 0.0 {
                strokes.push(PositionedStroke {
                    x1_pt: x,
                    y1_top_pt: row_y,
                    x2_pt: x,
                    y2_top_pt: row_y + row_h,
                    width_pt: seg.width_pt,
                    color: seg.color,
                });
            }
        }
    }
}

fn render_page_margin_boxes(
    layout: &LayoutDocument,
    fonts: &FontCatalog,
    mode: CompatibilityMode,
    limits: &RenderLimits,
    diagnostics: &mut Vec<Diagnostic>,
    pages: &mut [PageFragment],
) -> Result<(), RenderError> {
    let total_pages = pages.len();
    let content_w =
        (layout.page_width_pt - layout.content_left_pt - layout.content_right_pt).max(1.0);
    let ps = &layout.page_style;

    for (idx, page) in pages.iter_mut().enumerate() {
        let page_num = idx + 1;
        let boxes: [(Option<&PageMarginBoxStyle>, bool, TextAlign); 6] = [
            (ps.top_left.as_ref(), true, TextAlign::Left),
            (ps.top_center.as_ref(), true, TextAlign::Center),
            (ps.top_right.as_ref(), true, TextAlign::Right),
            (ps.bottom_left.as_ref(), false, TextAlign::Left),
            (ps.bottom_center.as_ref(), false, TextAlign::Center),
            (ps.bottom_right.as_ref(), false, TextAlign::Right),
        ];

        for (box_opt, is_top, default_align) in boxes {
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
            let mut effective_style = box_style.style.clone();
            if effective_style.text_align == TextAlign::Left && default_align != TextAlign::Left {
                effective_style.text_align = default_align;
            }
            let line =
                shape_margin_box_line(&text, &effective_style, fonts, mode, limits, diagnostics)?;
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
            let y_top_pt = band_top + ((band_height - line.line_height_pt) * 0.5).max(0.0);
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
