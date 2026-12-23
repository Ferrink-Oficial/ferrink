use render_core::fragment::PageFragment;
use render_core::{Engine, ErrorCode, PipelineStage, RenderInput, RenderOptions};

fn render(html: &str) -> Vec<PageFragment> {
    Engine::default()
        .render_debug(
            &RenderInput::from_bytes(html.as_bytes()),
            &RenderOptions::default(),
        )
        .unwrap_or_else(|error| panic!("{error}"))
        .artifacts
        .paginated
        .pages
}

fn lines(page: &PageFragment) -> Vec<String> {
    page.lines
        .iter()
        .map(|line| line.line.runs.iter().map(|run| run.text.as_str()).collect())
        .collect()
}

#[test]
fn forced_break_overrides_avoid_and_retains_only_following_margin() {
    let pages = render(
        r#"
        <style>@page { size: 200pt 100pt; margin: 10pt; }
            p { margin: 0; line-height: 20pt; }
            .first { break-after: avoid-page; margin-bottom: 29pt; }
            .chapter { break-before: page; break-inside: avoid; }
            .lead { margin-top: 7pt; }
            .final { page-break-after: always; }
        </style>
        <p class=first>ONE</p><div class=chapter><p class=lead>TWO</p>
        <p class=final>THREE</p></div>
    "#,
    );
    assert_eq!(pages.len(), 2);
    assert_eq!(lines(&pages[0]), ["ONE"]);
    assert_eq!(lines(&pages[1]), ["TWO", "THREE"]);
    assert_eq!(pages[1].lines[0].y_top_pt, 17.0);
}

#[test]
fn avoided_break_moves_a_group_and_drops_margins_at_the_unforced_boundary() {
    let pages = render(
        r#"
        <style>@page { size: 200pt 100pt; margin: 10pt; }
            p { margin: 0; line-height: 20pt; }
            .fill { height: 40pt; margin-bottom: 18pt; }
            .keep { margin-top: 13pt; break-after: avoid; }
            .tail { line-height: 60pt; }
        </style>
        <p class=fill>INTRO</p><p class=keep>TITLE</p><p class=tail>BODY</p>
    "#,
    );
    assert_eq!(pages.len(), 2);
    assert_eq!(lines(&pages[0]), ["INTRO"]);
    assert_eq!(lines(&pages[1]), ["TITLE", "BODY"]);
    assert_eq!(pages[1].lines[0].y_top_pt, 10.0);
    assert_eq!(
        pages[1].lines[1].y_top_pt + pages[1].lines[1].line.line_height_pt,
        90.0
    );
}

#[test]
fn oversized_decorated_block_fragments_without_clipping_or_losing_lines() {
    let pages = render(
        r#"
        <style>@page { size: 200pt 80pt; margin: 10pt; }
            p { margin: 0; padding: 3pt; border: 1pt solid black;
                background: #eee; line-height: 24pt; break-inside: avoid; }
        </style>
        <p>ONE<br>TWO<br>THREE<br>FOUR<br>FIVE</p>
    "#,
    );
    assert_eq!(pages.len(), 3);
    assert_eq!(
        pages.iter().flat_map(lines).collect::<Vec<_>>(),
        ["ONE", "TWO", "THREE", "FOUR", "FIVE"]
    );
    for page in &pages {
        assert_eq!(page.fills.len(), 1);
        let fill = &page.fills[0];
        assert!(fill.y_top_pt >= 10.0 && fill.y_top_pt + fill.height_pt <= 70.001);
        assert!(page.lines.iter().all(|line| line.y_top_pt >= fill.y_top_pt
            && line.y_top_pt + line.line.line_height_pt <= fill.y_top_pt + fill.height_pt + 0.001));
    }
    assert_eq!(pages[0].strokes.len(), 3);
    assert_eq!(pages[1].strokes.len(), 2);
    assert_eq!(pages[2].strokes.len(), 3);
}

#[test]
fn forced_row_boundary_repeats_header_and_takes_precedence() {
    let pages = render(
        r#"
        <style>@page { size: 200pt 110pt; margin: 10pt; }
            .first { break-after: avoid; }
            .second { page-break-before: always; }
        </style>
        <table><thead><tr><th>HEADER</th></tr></thead>
        <tr class=first><td>ONE</td></tr><tr class=second><td>TWO</td></tr></table>
    "#,
    );
    assert_eq!(pages.len(), 2);
    assert_eq!(lines(&pages[0]), ["HEADER", "ONE"]);
    assert_eq!(lines(&pages[1]), ["HEADER", "TWO"]);
}

#[test]
fn line_larger_than_a_page_has_a_fragmentation_error() {
    let input = RenderInput::from_bytes(b"<style>@page { size: 200pt 100pt; margin: 10pt; } p { line-height: 90pt; }</style><p>TEXT</p>");
    let error = Engine::default()
        .render(&input, &RenderOptions::default())
        .expect_err("indivisible line cannot fit");
    assert_eq!(error.code, ErrorCode::UnsupportedFeature);
    assert_eq!(error.stage, PipelineStage::Fragmentation);
}

#[test]
fn adjacent_chapter_selector_uses_element_order_and_combined_specificity() {
    let pages = render(
        r#"
        <style>@page { size: 200pt 190pt; margin: 10pt; }
            .chapter + .chapter { break-before: page; }
            .chapter { break-before: auto; }
        </style>
        <section class=chapter><p>ONE</p></section>
        <!-- Non-element nodes do not interrupt adjacency. -->
        <section class=chapter>
            <p>TWO</p>
        </section>
        <p>SEPARATOR</p><section class=chapter><p>THREE</p></section>
    "#,
    );
    assert_eq!(pages.len(), 2);
    assert_eq!(lines(&pages[0]), ["ONE"]);
    assert_eq!(lines(&pages[1]), ["TWO", "SEPARATOR", "THREE"]);
}

#[test]
fn first_avoided_row_group_moves_with_the_header() {
    let pages = render(
        r#"
        <style>@page { size: 200pt 100pt; margin: 10pt; }
            p { margin: 0; height: 35pt; }
            th, td { height: 20pt; }
            .keep { break-after: avoid; }
        </style>
        <p>INTRO</p><table><thead><tr><th>HEADER</th></tr></thead>
        <tr class=keep><td>ONE</td></tr><tr><td>TWO</td></tr></table>
    "#,
    );
    assert_eq!(pages.len(), 2);
    assert_eq!(lines(&pages[0]), ["INTRO"]);
    assert_eq!(lines(&pages[1]), ["HEADER", "ONE", "TWO"]);
}

#[test]
fn width_cache_preserves_pdf_bytes_and_is_scoped_to_one_document() {
    fn source(rows: usize) -> String {
        format!(
            "<style>.wide {{ font-size: 13pt; }}</style><table>{}</table>",
            (0..rows)
                .map(|i| format!(
                    "<tr><td{}>Repeated cell text measured at a controlled size</td></tr>",
                    if i % 2 == 0 { "" } else { " class=wide" }
                ))
                .collect::<String>()
        )
    }
    let engine = Engine::default();
    let options = RenderOptions::default();
    let mut expected_shapes = None;
    for rows in [12, 240, 12] {
        let html = source(rows);
        let input = RenderInput::from_bytes(html.as_bytes());
        let (cached, profile) = engine.render_profiled(&input, &options, true).unwrap();
        let (uncached, baseline) = engine.render_profiled(&input, &options, false).unwrap();
        let debug_cached = engine.render_debug(&input, &options).unwrap();
        assert_eq!(cached.pdf, uncached.pdf);
        assert_eq!(cached.pdf, debug_cached.pdf);
        assert_eq!(cached.diagnostics, uncached.diagnostics);
        assert_eq!(
            profile
                .stages
                .iter()
                .map(|(stage, _)| *stage)
                .collect::<Vec<_>>(),
            debug_cached.artifacts.stages_executed[1..]
        );
        let text = profile.text;
        assert_eq!(text.width_requests, baseline.text.width_requests);
        assert_eq!(
            text.width_requests,
            text.width_shapes + text.width_cache_hits
        );
        assert_eq!(baseline.text.width_shapes, baseline.text.width_requests);
        assert_eq!(baseline.text.width_cache_hits, 0);
        assert!(text.width_shapes > 0 && text.width_cache_hits > text.width_shapes);
        if let Some(expected) = expected_shapes {
            assert_eq!(text.width_shapes, expected);
        } else {
            expected_shapes = Some(text.width_shapes);
        }
    }
}

#[test]
fn page_counters_follow_height_changes_and_empty_boxes_do_not_add_text() {
    let markup = |height: u16| {
        format!(
            r#"<style>
            @page {{ size: 200pt 100pt; margin: 10pt; @bottom-center {{
                font: 8pt/10pt sans-serif; content: "PAGE " counter(page) " / " counter(pages);
            }} }}
            p {{ line-height: 20pt; margin: 0; }}
            div {{ height: {height}pt; }}
        </style>
        <div></div><p>CONTENT</p><section style="break-after: page"></section>"#
        )
    };
    let short = render(&markup(60));
    assert_eq!(short.len(), 1);
    assert_eq!(lines(&short[0]), ["CONTENT", "PAGE 1 / 1"]);
    assert_eq!(short[0].lines[0].y_top_pt, 70.0);
    let tall = render(&markup(61));
    assert_eq!(tall.len(), 2);
    assert_eq!(lines(&tall[0]), ["PAGE 1 / 2"]);
    assert_eq!(lines(&tall[1]), ["CONTENT", "PAGE 2 / 2"]);
    assert_eq!(tall[1].lines[0].y_top_pt, 10.0);

    let blank = render("<section></section><table></table>");
    assert_eq!(blank.len(), 1);
    assert!(blank[0].lines.is_empty());
}

#[test]
fn repeated_headers_and_counters_are_charged_to_the_document_glyph_budget() {
    let engine = Engine::default();
    for html in [
        "<style>@page { size: 200pt 70pt; margin: 10pt; } td { height: 27pt; }</style><table><thead><tr><th>HEADER</th></tr></thead><tr><td>ONE</td></tr><tr><td>TWO</td></tr></table>",
        "<style>@page { size: 200pt 100pt; margin: 10pt; @bottom-center { font: 6pt/8pt sans-serif; content: counter(page); } }</style><p>ONE</p>",
        "<style>@page { size: 200pt 100pt; margin: 10pt; }</style><div style='position:fixed;left:0;top:0'>STAMP</div><p>ONE</p><p style='break-before:page'>TWO</p>",
    ] {
        let input = RenderInput::from_bytes(html.as_bytes());
        let mut options = RenderOptions::default();
        let output = engine.render_debug(&input, &options).unwrap();
        options.limits.max_glyphs = output.artifacts.layout.total_glyphs;
        let error = engine
            .render(&input, &options)
            .expect_err("pagination creates additional glyphs");
        assert_eq!(error.code, ErrorCode::LimitExceeded);
        assert_eq!(error.stage, PipelineStage::Fragmentation);
    }
}

#[test]
fn impossible_page_area_and_zero_page_budget_fail_without_emitting_a_pdf() {
    let engine = Engine::default();
    let invalid = RenderInput::from_bytes(
        b"<style>@page { size: 100pt 80pt; margin: 40pt; }</style><p>TEXT</p>",
    );
    let error = engine
        .render(&invalid, &RenderOptions::default())
        .expect_err("page has no content area");
    assert_eq!(error.code, ErrorCode::InvalidInput);
    assert_eq!(error.stage, PipelineStage::Fragmentation);
    let empty = RenderInput::from_bytes(b"");
    let mut options = RenderOptions::default();
    options.limits.max_pages = 0;
    let error = engine
        .render(&empty, &options)
        .expect_err("even an empty document needs one page");
    assert_eq!(error.code, ErrorCode::LimitExceeded);
    assert_eq!(error.stage, PipelineStage::Fragmentation);
}

#[test]
fn a_heading_can_stay_with_the_start_of_an_oversized_following_block() {
    let pages = render(
        r#"
        <style>@page { size: 200pt 100pt; margin: 10pt; }
            p, h2 { margin: 0; line-height: 20pt; }
            .intro { height: 60pt; }
            h2 { break-after: avoid; }
        </style>
        <p class=intro>INTRO</p><h2>HEADING</h2>
        <p>ONE<br>TWO<br>THREE<br>FOUR<br>FIVE</p>
    "#,
    );
    assert_eq!(pages.len(), 3);
    assert_eq!(lines(&pages[0]), ["INTRO"]);
    assert_eq!(lines(&pages[1]), ["HEADING", "ONE", "TWO", "THREE"]);
    assert_eq!(lines(&pages[2]), ["FOUR", "FIVE"]);
}

#[test]
fn page_margin_text_reports_clipping_and_overlap() {
    let engine = Engine::default();
    let options = RenderOptions::default();
    let examples = [
        (
            r#"@bottom-center { font-size: 30pt; content: counter(page); }"#,
            "does not fit",
        ),
        (
            r#"@bottom-center { font: 8pt/10pt sans-serif; content: "A long footer repeated many times A long footer repeated many times"; }"#,
            "does not fit",
        ),
        (
            r#"@bottom-left { font: 8pt/10pt sans-serif; content: "Left footer"; } @bottom-center { font: 8pt/10pt sans-serif; content: "Centered page counter"; }"#,
            "overlaps",
        ),
    ];
    for (css, reason) in examples {
        let html =
            format!("<style>@page {{ size: 130pt 100pt; margin: 10pt; {css} }}</style><p>TEXT</p>");
        let error = engine
            .render(&RenderInput::from_bytes(html.as_bytes()), &options)
            .expect_err("invalid margin text geometry");
        assert_eq!(error.stage, PipelineStage::Fragmentation);
        assert_eq!(error.code, ErrorCode::UnsupportedFeature);
        assert!(error.message.contains(reason), "{error}");
    }
}

#[test]
fn explicit_left_alignment_overrides_the_margin_box_default() {
    use render_core::draw::DrawOp;

    let engine = Engine::default();
    let options = RenderOptions::default();
    let footer_x = |alignment: &str| {
        let html = format!(
            r#"<style>@page {{ size: 200pt 100pt; margin: 20pt;
            @bottom-center {{ {alignment} content: counter(page); }} }}
            </style><p>TEXT</p>"#
        );
        let output = engine
            .render_debug(&RenderInput::from_bytes(html.as_bytes()), &options)
            .unwrap();
        match output.artifacts.display_list.pages[0].ops.last().unwrap() {
            DrawOp::TextRun { x_pt, .. } => *x_pt,
            op => panic!("expected footer text, found {op:?}"),
        }
    };
    assert_eq!(footer_x("text-align: left;"), 20.0);
    assert!(footer_x("") > 90.0);
}

#[test]
fn avoid_chain_still_keeps_its_suffix_after_a_retained_top_margin() {
    let pages = render(
        r#"
        <style>@page { size: 200pt 100pt; margin: 10pt; }
            p { margin: 0; line-height: 20pt; }
            .start { break-before: page; margin-top: 40pt; }
            .keep { break-after: avoid; }
        </style>
        <p>INTRO</p><p class="start keep">ONE</p><p class=keep>TWO</p><p>THREE</p>
    "#,
    );
    assert_eq!(pages.len(), 3);
    assert_eq!(lines(&pages[0]), ["INTRO"]);
    assert_eq!(lines(&pages[1]), ["ONE"]);
    assert_eq!(lines(&pages[2]), ["TWO", "THREE"]);
    assert_eq!(pages[1].lines[0].y_top_pt, 50.0);
}

#[test]
fn zero_height_table_rows_do_not_create_new_pages() {
    let html = r#"<style>@page { size: 200pt 90pt; margin: 10pt; }</style>
        <table><thead><tr><th>HEADER</th></tr></thead>
        <tr><td></td></tr><tr><td>BODY</td></tr><tr><td></td></tr></table>"#;
    let pages = render(html);
    assert_eq!(pages.len(), 1);
    assert_eq!(lines(&pages[0]), ["HEADER", "BODY"]);
}

#[test]
fn overlong_keep_chain_does_not_move_a_block_away_from_a_fitting_suffix() {
    let pages = render(
        r#"
        <style>@page { size: 200pt 100pt; margin: 10pt; }
            p { margin: 0; line-height: 14pt; }
            .keep { break-after: avoid; }
        </style>
        <p style="height: 45pt">INTRO</p><p class=keep style="height: 30pt">ONE</p>
        <p class=keep style="height: 25pt">TWO</p><p style="height: 45pt">THREE</p>
    "#,
    );
    assert_eq!(pages.len(), 2);
    assert_eq!(lines(&pages[0]), ["INTRO", "ONE"]);
    assert_eq!(lines(&pages[1]), ["TWO", "THREE"]);
}

#[test]
fn page_size_names_orientations_and_square_lengths() {
    let mm = |value: f32| value * 72.0 / 25.4;
    for (value, width, height) in [
        ("A3", mm(297.0), mm(420.0)),
        ("a5", mm(148.0), mm(210.0)),
        ("b4", mm(250.0), mm(353.0)),
        ("b5", mm(176.0), mm(250.0)),
        ("jis-b4", mm(257.0), mm(364.0)),
        ("jis-b5", mm(182.0), mm(257.0)),
        ("legal", 612.0, 1008.0),
        ("ledger", 792.0, 1224.0),
        ("landscape a5", mm(210.0), mm(148.0)),
        ("a5 landscape", mm(210.0), mm(148.0)),
        ("100pt", 100.0, 100.0),
        ("100pt 120pt", 100.0, 120.0),
    ] {
        let html = format!(
            "<style>@page {{ size: {value}; margin: 5pt; }} p {{ break-after: page }}</style><p>ONE</p><p>TWO</p>"
        );
        let pages = render(&html);
        assert_eq!(pages.len(), 2, "{value}");
        for page in &pages {
            assert!((page.width_pt - width).abs() < 0.01, "{value}");
            assert!((page.height_pt - height).abs() < 0.01, "{value}");
        }
        assert_eq!(
            pages.iter().flat_map(lines).collect::<Vec<_>>(),
            ["ONE", "TWO"]
        );
    }
}

#[test]
fn page_size_auto_and_orientation_use_configured_default_and_invalid_values_do_not_override() {
    let mut options = RenderOptions::default();
    options.page.size = render_core::PageSize::custom(300.0, 200.0);
    for (value, width, height) in [
        ("auto", 300.0, 200.0),
        ("portrait", 200.0, 300.0),
        ("landscape", 300.0, 200.0),
    ] {
        let html = format!(
            "<style>@page {{ size: 150pt; size: {value}; margin: 5pt }}</style><p>TEXT</p>"
        );
        let result = Engine::default()
            .render_debug(&RenderInput::from_bytes(html.as_bytes()), &options)
            .unwrap();
        let page = &result.artifacts.paginated.pages[0];
        assert_eq!((page.width_pt, page.height_pt), (width, height));
    }
    for value in [
        "0pt",
        "-1pt",
        "infinitypt",
        "landscape 100pt",
        "a5 auto",
        "a5 landscape portrait",
    ] {
        let html = format!(
            "<style>@page {{ size: 150pt; size: {value}; margin: 5pt }}</style><p>TEXT</p>"
        );
        let result = Engine::default()
            .render_debug(&RenderInput::from_bytes(html.as_bytes()), &options)
            .unwrap();
        let page = &result.artifacts.paginated.pages[0];
        assert_eq!((page.width_pt, page.height_pt), (150.0, 150.0), "{value}");
        assert!(
            result
                .diagnostics
                .iter()
                .any(|d| d.code == "css-invalid-value" && d.feature == "size"),
            "{value}"
        );
    }
}
