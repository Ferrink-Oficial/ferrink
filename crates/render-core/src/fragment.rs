//! Stage 5: Pagination and vertical fragmentation across pages.

use crate::diagnostics::{Diagnostic, ErrorCode, PipelineStage, RenderError};
use crate::layout::{LayoutDocument, LayoutLine};
use crate::options::RenderLimits;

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
    pub lines: Vec<PositionedLine>,
}

/// Stage 5 intermediate representation snapshot.
#[derive(Debug, Clone, PartialEq)]
pub struct PaginatedDocument {
    pub title: Option<String>,
    pub lang: Option<String>,
    pub pages: Vec<PageFragment>,
}

/// Fragments a [`LayoutDocument`] into bounded pages, always guaranteeing forward progress
/// and producing at least one valid page even for an empty document.
pub fn paginate_document(
    layout: &LayoutDocument,
    limits: &RenderLimits,
    diagnostics: &[Diagnostic],
) -> Result<PaginatedDocument, RenderError> {
    let content_top = layout.content_top_pt;
    let content_bottom_limit =
        (layout.page_height_pt - layout.content_bottom_pt).max(content_top + 1.0);

    let mut pages = vec![PageFragment {
        page_index: 0,
        width_pt: layout.page_width_pt,
        height_pt: layout.page_height_pt,
        lines: Vec::new(),
    }];

    let mut cur_y = content_top;
    let mut prev_margin_bottom = 0.0f32;

    for block in &layout.blocks {
        if !pages.last().unwrap().lines.is_empty() {
            let collapsed_margin = prev_margin_bottom.max(block.margin_top_pt);
            cur_y += collapsed_margin;
        } else {
            cur_y += block.margin_top_pt;
        }

        let x_left = layout.content_left_pt + block.margin_left_pt;
        for line in &block.lines {
            let current_page_has_lines = !pages.last().unwrap().lines.is_empty();
            if current_page_has_lines && cur_y + line.line_height_pt > content_bottom_limit + 1e-4 {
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
                    lines: Vec::new(),
                });
                cur_y = content_top;
            }

            pages.last_mut().unwrap().lines.push(PositionedLine {
                x_pt: x_left,
                y_top_pt: cur_y,
                available_width_pt: block.available_width_pt,
                line: line.clone(),
            });
            cur_y += line.line_height_pt;
        }

        prev_margin_bottom = block.margin_bottom_pt;
    }

    Ok(PaginatedDocument {
        title: layout.title.clone(),
        lang: layout.lang.clone(),
        pages,
    })
}
