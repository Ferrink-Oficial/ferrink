//! Stage 6: Ordered drawing display list generation in PDF page coordinate space.

use std::sync::Arc;

use crate::assets::DecodedImage;
use crate::fonts::FontId;
use crate::fragment::{LinkTarget, MarginArtifact, PaginatedDocument};
use crate::layout::ShapedGlyph;
use crate::options::PageOptions;
use crate::styles::{BorderStyle, Color, TextAlign, VerticalShift};
use crate::svg::{
    LineCap, LineJoin, PathSegment, SvgCommand, Transform2D, VectorPaint, VectorStroke,
    viewbox_to_box_transform,
};

/// A single drawing operation on a PDF page (in PDF bottom-left coordinates).
#[derive(Debug, Clone, PartialEq)]
pub enum DrawOp {
    SaveState,
    RestoreState,
    ConcatMatrix([f32; 6]),
    SetExtGState {
        fill_alpha: f32,
        stroke_alpha: f32,
    },
    ClipPath {
        segments: Vec<PathSegment>,
        even_odd: bool,
    },
    DrawPath {
        segments: Vec<PathSegment>,
        fill: Option<VectorPaint>,
        stroke: Option<VectorStroke>,
        even_odd: bool,
    },
    FillRect {
        x_pt: f32,
        y_pt: f32,
        width_pt: f32,
        height_pt: f32,
        color: Color,
    },
    StrokeLine {
        x1_pt: f32,
        y1_pt: f32,
        x2_pt: f32,
        y2_pt: f32,
        width_pt: f32,
        color: Color,
    },
    Image {
        x_pt: f32,
        y_pt: f32,
        width_pt: f32,
        height_pt: f32,
        image: Arc<DecodedImage>,
    },
    TextRun {
        x_pt: f32,
        baseline_y_pt: f32,
        font_id: FontId,
        font_size_pt: f32,
        color: Color,
        glyphs: Vec<ShapedGlyph>,
        y_flip: bool,
        synthetic_oblique: bool,
        margin_artifact: Option<MarginArtifact>,
    },
}

/// Clickable hyperlink annotation in PDF bottom-left page coordinates.
#[derive(Debug, Clone, PartialEq)]
pub struct PdfLink {
    pub x1_pt: f32,
    pub y1_pt: f32,
    pub x2_pt: f32,
    pub y2_pt: f32,
    pub target: LinkTarget,
}

/// Named internal destination in PDF bottom-left page coordinates.
#[derive(Debug, Clone, PartialEq)]
pub struct PdfNamedDestination {
    pub id: String,
    pub page_index: usize,
    pub y_pt: f32,
}

/// Outline bookmark entry in PDF bottom-left page coordinates.
#[derive(Debug, Clone, PartialEq)]
pub struct PdfBookmark {
    pub level: u8,
    pub title: String,
    pub page_index: usize,
    pub y_pt: f32,
}

/// Ordered drawing operations for a single page.
#[derive(Debug, Clone, PartialEq)]
pub struct PageDisplayList {
    pub width_pt: f32,
    pub height_pt: f32,
    pub ops: Vec<DrawOp>,
    pub links: Vec<PdfLink>,
}

/// Stage 6 intermediate representation snapshot.
#[derive(Debug, Clone, PartialEq)]
pub struct DisplayList {
    pub title: Option<String>,
    pub author: Option<String>,
    pub subject: Option<String>,
    pub keywords: Vec<String>,
    pub creator: String,
    pub lang: Option<String>,
    pub generate_bookmarks: bool,
    pub destinations: Vec<PdfNamedDestination>,
    pub bookmarks: Vec<PdfBookmark>,
    pub pages: Vec<PageDisplayList>,
    pub page_labels: Option<Vec<String>>,
}

/// Converts a [`PaginatedDocument`] into a [`DisplayList`] in PDF bottom-left coordinates.
pub fn build_display_list(paginated: &PaginatedDocument, page_opts: &PageOptions) -> DisplayList {
    let mut pages = Vec::with_capacity(paginated.pages.len());

    for page in &paginated.pages {
        let mut ops = Vec::new();

        // Paint order per CSS 2.1 Appendix E: backgrounds, then borders, then replaced/vector, then text.
        for fill in &page.fills {
            if fill.width_pt > 0.0 && fill.height_pt > 0.0 {
                let needs_alpha = (fill.opacity - 1.0).abs() > 1e-3;
                if needs_alpha {
                    ops.push(DrawOp::SaveState);
                    ops.push(DrawOp::SetExtGState {
                        fill_alpha: fill.opacity,
                        stroke_alpha: fill.opacity,
                    });
                }
                let y_pdf = page.height_pt - fill.y_top_pt - fill.height_pt;
                if fill.border_radius_pt > 0.0 {
                    let r = fill
                        .border_radius_pt
                        .min(fill.width_pt * 0.5)
                        .min(fill.height_pt * 0.5);
                    ops.push(DrawOp::DrawPath {
                        segments: rounded_rect_segments(
                            fill.x_pt,
                            y_pdf,
                            fill.width_pt,
                            fill.height_pt,
                            r,
                        ),
                        fill: Some(VectorPaint::Solid(fill.color)),
                        stroke: None,
                        even_odd: false,
                    });
                } else {
                    ops.push(DrawOp::FillRect {
                        x_pt: fill.x_pt,
                        y_pt: y_pdf,
                        width_pt: fill.width_pt,
                        height_pt: fill.height_pt,
                        color: fill.color,
                    });
                }
                if needs_alpha {
                    ops.push(DrawOp::RestoreState);
                }
            }
        }

        for stroke in &page.strokes {
            if stroke.width_pt > 0.0 {
                let needs_alpha = (stroke.opacity - 1.0).abs() > 1e-3;
                if needs_alpha {
                    ops.push(DrawOp::SaveState);
                    ops.push(DrawOp::SetExtGState {
                        fill_alpha: stroke.opacity,
                        stroke_alpha: stroke.opacity,
                    });
                }
                let x1 = stroke.x1_pt;
                let y1 = page.height_pt - stroke.y1_top_pt;
                let x2 = stroke.x2_pt;
                let y2 = page.height_pt - stroke.y2_top_pt;
                match stroke.style {
                    BorderStyle::Solid | BorderStyle::None | BorderStyle::Hidden => {
                        ops.push(DrawOp::StrokeLine {
                            x1_pt: x1,
                            y1_pt: y1,
                            x2_pt: x2,
                            y2_pt: y2,
                            width_pt: stroke.width_pt,
                            color: stroke.color,
                        });
                    }
                    BorderStyle::Dashed => {
                        let w = stroke.width_pt;
                        ops.push(DrawOp::DrawPath {
                            segments: vec![
                                PathSegment::MoveTo(x1, y1),
                                PathSegment::LineTo(x2, y2),
                            ],
                            fill: None,
                            stroke: Some(VectorStroke {
                                color: stroke.color,
                                width_pt: w,
                                line_cap: LineCap::Butt,
                                line_join: LineJoin::Miter,
                                miter_limit: 4.0,
                                dash_array: vec![(w * 3.0).max(2.0), (w * 2.0).max(1.5)],
                                dash_offset: 0.0,
                            }),
                            even_odd: false,
                        });
                    }
                    BorderStyle::Dotted => {
                        let w = stroke.width_pt;
                        ops.push(DrawOp::DrawPath {
                            segments: vec![
                                PathSegment::MoveTo(x1, y1),
                                PathSegment::LineTo(x2, y2),
                            ],
                            fill: None,
                            stroke: Some(VectorStroke {
                                color: stroke.color,
                                width_pt: w,
                                line_cap: LineCap::Round,
                                line_join: LineJoin::Round,
                                miter_limit: 4.0,
                                dash_array: vec![0.01, (w * 2.0).max(1.5)],
                                dash_offset: 0.0,
                            }),
                            even_odd: false,
                        });
                    }
                    BorderStyle::Double => {
                        let third = (stroke.width_pt / 3.0).max(0.5);
                        let dx = x2 - x1;
                        let dy = y2 - y1;
                        let len = (dx * dx + dy * dy).sqrt().max(1e-6);
                        let nx = -dy / len * third;
                        let ny = dx / len * third;
                        for sign in [-1.0f32, 1.0f32] {
                            ops.push(DrawOp::StrokeLine {
                                x1_pt: x1 + nx * sign,
                                y1_pt: y1 + ny * sign,
                                x2_pt: x2 + nx * sign,
                                y2_pt: y2 + ny * sign,
                                width_pt: third,
                                color: stroke.color,
                            });
                        }
                    }
                }
                if needs_alpha {
                    ops.push(DrawOp::RestoreState);
                }
            }
        }

        for rb in &page.rounded_borders {
            let half = rb.width * 0.5;
            let rw = rb.width_pt - rb.width;
            let rh = rb.height_pt - rb.width;
            if rb.width > 0.0 && rw > 0.0 && rh > 0.0 {
                let needs_alpha = (rb.opacity - 1.0).abs() > 1e-3;
                if needs_alpha {
                    ops.push(DrawOp::SaveState);
                    ops.push(DrawOp::SetExtGState {
                        fill_alpha: rb.opacity,
                        stroke_alpha: rb.opacity,
                    });
                }
                let rx = rb.x_pt + half;
                let ry = page.height_pt - rb.y_top_pt - rb.height_pt + half;
                let rad = (rb.border_radius_pt - half)
                    .max(0.0)
                    .min(rw * 0.5)
                    .min(rh * 0.5);
                let segments = rounded_rect_segments(rx, ry, rw, rh, rad);
                let emit_ring = |ops: &mut Vec<DrawOp>, w: f32, segs: Vec<PathSegment>| {
                    let (line_cap, dash_array) = match rb.style {
                        BorderStyle::Dashed => {
                            (LineCap::Butt, vec![(w * 3.0).max(2.0), (w * 2.0).max(1.5)])
                        }
                        BorderStyle::Dotted => (LineCap::Round, vec![0.01, (w * 2.0).max(1.5)]),
                        BorderStyle::Solid
                        | BorderStyle::Double
                        | BorderStyle::None
                        | BorderStyle::Hidden => (LineCap::Butt, Vec::new()),
                    };
                    ops.push(DrawOp::DrawPath {
                        segments: segs,
                        fill: None,
                        stroke: Some(VectorStroke {
                            color: rb.color,
                            width_pt: w,
                            line_cap,
                            line_join: LineJoin::Round,
                            miter_limit: 4.0,
                            dash_array,
                            dash_offset: 0.0,
                        }),
                        even_odd: false,
                    });
                };
                if rb.style == BorderStyle::Double {
                    let third = (rb.width / 3.0).max(0.5);
                    let inset = third * 2.0;
                    emit_ring(
                        &mut ops,
                        third,
                        rounded_rect_segments(
                            rb.x_pt + third * 0.5,
                            page.height_pt - rb.y_top_pt - rb.height_pt + third * 0.5,
                            (rb.width_pt - third).max(0.5),
                            (rb.height_pt - third).max(0.5),
                            (rb.border_radius_pt - third * 0.5).max(0.0),
                        ),
                    );
                    if rb.width_pt > inset * 2.0 && rb.height_pt > inset * 2.0 {
                        emit_ring(
                            &mut ops,
                            third,
                            rounded_rect_segments(
                                rb.x_pt + rb.width - third * 0.5,
                                page.height_pt - rb.y_top_pt - rb.height_pt + rb.width
                                    - third * 0.5,
                                (rb.width_pt - rb.width * 2.0 + third).max(0.5),
                                (rb.height_pt - rb.width * 2.0 + third).max(0.5),
                                (rb.border_radius_pt - rb.width + third * 0.5).max(0.0),
                            ),
                        );
                    }
                } else {
                    emit_ring(&mut ops, rb.width, segments);
                }
                if needs_alpha {
                    ops.push(DrawOp::RestoreState);
                }
            }
        }

        for image in &page.images {
            if image.width_pt > 0.0 && image.height_pt > 0.0 {
                ops.push(DrawOp::Image {
                    x_pt: image.x_pt,
                    y_pt: page.height_pt - image.y_top_pt - image.height_pt,
                    width_pt: image.width_pt,
                    height_pt: image.height_pt,
                    image: image.image.clone(),
                });
            }
        }

        for svg in &page.svgs {
            if svg.width_pt > 0.0 && svg.height_pt > 0.0 {
                let box_top_pdf = page.height_pt - svg.y_top_pt;
                let box_bottom_pdf = box_top_pdf - svg.height_pt;
                ops.push(DrawOp::SaveState);
                ops.push(DrawOp::ClipPath {
                    segments: vec![
                        PathSegment::MoveTo(svg.x_pt, box_bottom_pdf),
                        PathSegment::LineTo(svg.x_pt + svg.width_pt, box_bottom_pdf),
                        PathSegment::LineTo(svg.x_pt + svg.width_pt, box_top_pdf),
                        PathSegment::LineTo(svg.x_pt, box_top_pdf),
                        PathSegment::Close,
                    ],
                    even_odd: false,
                });
                let pdf_box_transform = Transform2D([1.0, 0.0, 0.0, -1.0, svg.x_pt, box_top_pdf]);
                let vb_transform = viewbox_to_box_transform(
                    svg.picture.view_box,
                    &svg.picture.preserve_aspect_ratio,
                    svg.width_pt,
                    svg.height_pt,
                );
                let root_matrix = pdf_box_transform.concat(vb_transform);
                ops.push(DrawOp::ConcatMatrix(root_matrix.0));

                for cmd in &svg.picture.commands {
                    match cmd {
                        SvgCommand::PushState => ops.push(DrawOp::SaveState),
                        SvgCommand::PopState => ops.push(DrawOp::RestoreState),
                        SvgCommand::Transform(t) => ops.push(DrawOp::ConcatMatrix(t.0)),
                        SvgCommand::SetOpacity {
                            fill_alpha,
                            stroke_alpha,
                        } => ops.push(DrawOp::SetExtGState {
                            fill_alpha: *fill_alpha,
                            stroke_alpha: *stroke_alpha,
                        }),
                        SvgCommand::ClipPath { segments, even_odd } => ops.push(DrawOp::ClipPath {
                            segments: segments.clone(),
                            even_odd: *even_odd,
                        }),
                        SvgCommand::Path {
                            segments,
                            fill,
                            stroke,
                            even_odd,
                        } => ops.push(DrawOp::DrawPath {
                            segments: segments.clone(),
                            fill: fill.clone(),
                            stroke: stroke.clone(),
                            even_odd: *even_odd,
                        }),
                        SvgCommand::TextRun {
                            x,
                            y,
                            font_id,
                            font_size,
                            color,
                            glyphs,
                        } => ops.push(DrawOp::TextRun {
                            x_pt: *x,
                            baseline_y_pt: *y,
                            font_id: *font_id,
                            font_size_pt: *font_size,
                            color: *color,
                            glyphs: glyphs.clone(),
                            y_flip: true,
                            synthetic_oblique: false,
                            margin_artifact: None,
                        }),
                    }
                }
                ops.push(DrawOp::RestoreState);
            }
        }

        for item in &page.lines {
            let align_offset = match item.line.text_align {
                TextAlign::Left | TextAlign::Justify | TextAlign::Start => 0.0,
                TextAlign::Center => {
                    ((item.available_width_pt - item.line.width_pt) * 0.5).max(0.0)
                }
                TextAlign::Right | TextAlign::End => {
                    (item.available_width_pt - item.line.width_pt).max(0.0)
                }
            };
            // Place baseline using line ascent plus vertical half-leading inside line_height.
            let content_height = (item.line.ascent_pt - item.line.descent_pt).max(1.0);
            let leading_top = ((item.line.line_height_pt - content_height) * 0.5).max(0.0);
            let baseline_from_top = item.y_top_pt + leading_top + item.line.ascent_pt;
            let baseline_y_pt = page.height_pt - baseline_from_top;

            let justify_extra_per_space = if item.line.text_align == TextAlign::Justify
                && !item.line.is_last_line
                && item.line.images.is_empty()
                && item.line.svgs.is_empty()
                && item.line.inline_boxes.is_empty()
            {
                let extra = (item.available_width_pt - item.line.width_pt).max(0.0);
                let space_count: usize = item
                    .line
                    .runs
                    .iter()
                    .flat_map(|r| &r.glyphs)
                    .filter(|g| g.unicode == " ")
                    .count();
                if space_count > 0 && extra > 0.01 {
                    extra / (space_count as f32)
                } else {
                    0.0
                }
            } else {
                0.0
            };

            let mut accum_justify_shift = 0.0f32;
            for run in &item.line.runs {
                if !run.glyphs.is_empty() {
                    let mut glyphs = run.glyphs.clone();
                    let run_x = item.x_pt + align_offset + run.x_offset_pt + accum_justify_shift;
                    let mut run_width = run.width_pt;
                    if justify_extra_per_space > 0.0 {
                        for g in &mut glyphs {
                            if g.unicode == " " {
                                g.x_advance_pt += justify_extra_per_space;
                                run_width += justify_extra_per_space;
                                accum_justify_shift += justify_extra_per_space;
                            }
                        }
                    }
                    let shift_y = match run.vertical_shift {
                        VerticalShift::Baseline => 0.0,
                        VerticalShift::Sub => -run.font_size_pt * 0.25,
                        VerticalShift::Super => run.font_size_pt * 0.40,
                    };
                    let run_baseline_y = baseline_y_pt + shift_y;
                    let needs_alpha = (run.opacity - 1.0).abs() > 1e-3;
                    if needs_alpha {
                        ops.push(DrawOp::SaveState);
                        ops.push(DrawOp::SetExtGState {
                            fill_alpha: run.opacity,
                            stroke_alpha: run.opacity,
                        });
                    }
                    ops.push(DrawOp::TextRun {
                        x_pt: run_x,
                        baseline_y_pt: run_baseline_y,
                        font_id: run.font_id,
                        font_size_pt: run.font_size_pt,
                        color: run.color,
                        glyphs,
                        y_flip: false,
                        synthetic_oblique: run.synthetic_oblique,
                        margin_artifact: item.margin_artifact,
                    });
                    let dec_thickness = (run.font_size_pt * 0.07).max(0.5);
                    if run.text_decoration.underline {
                        let uy = run_baseline_y - run.font_size_pt * 0.12;
                        ops.push(DrawOp::StrokeLine {
                            x1_pt: run_x,
                            y1_pt: uy,
                            x2_pt: run_x + run_width,
                            y2_pt: uy,
                            width_pt: dec_thickness,
                            color: run.color,
                        });
                    }
                    if run.text_decoration.line_through {
                        let sy = run_baseline_y + run.font_size_pt * 0.30;
                        ops.push(DrawOp::StrokeLine {
                            x1_pt: run_x,
                            y1_pt: sy,
                            x2_pt: run_x + run_width,
                            y2_pt: sy,
                            width_pt: dec_thickness,
                            color: run.color,
                        });
                    }
                    if needs_alpha {
                        ops.push(DrawOp::RestoreState);
                    }
                }
            }
        }

        let links = page
            .links
            .iter()
            .map(|l| PdfLink {
                x1_pt: l.x_pt,
                y1_pt: (page.height_pt - l.y_top_pt - l.height_pt).max(0.0),
                x2_pt: l.x_pt + l.width_pt,
                y2_pt: (page.height_pt - l.y_top_pt).max(0.0),
                target: l.target.clone(),
            })
            .collect();

        pages.push(PageDisplayList {
            width_pt: page.width_pt,
            height_pt: page.height_pt,
            ops,
            links,
        });
    }

    let destinations = paginated
        .destinations
        .iter()
        .filter_map(|d| {
            paginated
                .pages
                .get(d.page_index)
                .map(|p| PdfNamedDestination {
                    id: d.id.clone(),
                    page_index: d.page_index,
                    y_pt: (p.height_pt - d.y_top_pt).clamp(0.0, p.height_pt),
                })
        })
        .collect();
    let bookmarks = paginated
        .bookmarks
        .iter()
        .filter_map(|b| {
            paginated.pages.get(b.page_index).map(|p| PdfBookmark {
                level: b.level,
                title: b.title.clone(),
                page_index: b.page_index,
                y_pt: (p.height_pt - b.y_top_pt).clamp(0.0, p.height_pt),
            })
        })
        .collect();
    let keywords = if page_opts.keywords.is_empty() {
        paginated.keywords.clone()
    } else {
        page_opts.keywords.clone()
    };

    DisplayList {
        title: page_opts.title.clone().or_else(|| paginated.title.clone()),
        author: page_opts
            .author
            .clone()
            .or_else(|| paginated.author.clone()),
        subject: page_opts
            .subject
            .clone()
            .or_else(|| paginated.subject.clone()),
        keywords,
        creator: page_opts.creator.clone(),
        lang: paginated.lang.clone(),
        generate_bookmarks: page_opts.generate_bookmarks,
        destinations,
        bookmarks,
        page_labels: paginated.page_labels.clone(),
        pages,
    }
}

fn rounded_rect_segments(x: f32, y: f32, w: f32, h: f32, r: f32) -> Vec<PathSegment> {
    let k = r * 0.552_284_8;
    let x1 = x + w;
    let y1 = y + h;
    vec![
        PathSegment::MoveTo(x + r, y),
        PathSegment::LineTo(x1 - r, y),
        PathSegment::CurveTo(x1 - r + k, y, x1, y + r - k, x1, y + r),
        PathSegment::LineTo(x1, y1 - r),
        PathSegment::CurveTo(x1, y1 - r + k, x1 - r + k, y1, x1 - r, y1),
        PathSegment::LineTo(x + r, y1),
        PathSegment::CurveTo(x + r - k, y1, x, y1 - r + k, x, y1 - r),
        PathSegment::LineTo(x, y + r),
        PathSegment::CurveTo(x, y + r - k, x + r - k, y, x + r, y),
        PathSegment::Close,
    ]
}
