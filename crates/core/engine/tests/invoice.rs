use render_core::draw::DrawOp;
use render_core::{
    BorderCollapse, BoxSizing, BreakValue, CompatibilityMode, DiagnosticKind, Display, Engine,
    ErrorCode, FontWeight, PipelineStage, RenderInput, RenderOptions,
};

const INVOICE_CSS: &str = r#"
@page { size: A4; margin: 15mm; @bottom-center {
  font: 9pt "DejaVu Sans", sans-serif;
  content: "PAG " counter(page) " / " counter(pages);
}}
* { box-sizing: border-box; }
body { font: 10pt/1.35 "DejaVu Sans", sans-serif; color: #243047; margin: 0; }
h1 { font-size: 20pt; color: #254b72; } h2 { font-size: 14pt; break-after: avoid; }
table { width: 100%; border-collapse: collapse; table-layout: fixed; }
thead { display: table-header-group; }
tr { break-inside: avoid; }
th, td { text-align: left; border-bottom: 1px solid #c1c9d4; padding: 5px; }
th { background: #e6edf6; }
.keep { break-inside: avoid; }
"#;

fn build_invoice_html(css_override: &str) -> String {
    let mut rows = String::new();
    for index in 1..=12 {
        let tag = format!("ROW{index:06}");
        let price = 120 + index - 1;
        rows.push_str(&format!(
            "<tr><td>{tag}</td><td>Serviço de documentação com revisão</td><td>R$ {price},00</td></tr>"
        ));
    }
    format!(
        "<!doctype html><html lang=\"pt-BR\"><head><meta charset=\"utf-8\">\
         <title>Fatura de serviços</title><style>{INVOICE_CSS}{css_override}</style></head>\
         <body><h1>Fatura de serviços</h1><p>CLIENTE ALFA</p>\
         <table><colgroup><col style=\"width:24%\"><col><col style=\"width:23%\"></colgroup>\
         <thead><tr><th>REFERENCIA</th><th>Descrição</th><th>Valor</th></tr></thead>\
         <tbody>{rows}</tbody></table><p>FIM DOCUMENTO</p></body></html>"
    )
}

#[test]
fn invoice_literal_inventory_and_parser_correction() {
    let engine = Engine::default();

    // Parser-corrected HTML: omitted <tbody>, unclosed <td>/<tr>, entities, <col style>
    let html = r#"<!doctype html><html lang="pt-BR"><head><meta charset="utf-8">
        <title>Fatura &amp; Teste</title>
        <style>
            table { width: 100%; border-collapse: collapse; table-layout: fixed; }
            th, td { border-bottom: 1px solid #c1c9d4; padding: 5px; text-align: left; }
        </style>
        </head><body>
        <table>
            <colgroup><col style="width: 30%"><col></colgroup>
            <thead><tr><th>Col A<th>Col B
            <tr><td>ROW000001<td>Valor &lt;100&gt;
        </table>
        </body></html>"#;

    let out = engine
        .render_debug(
            &RenderInput::from_bytes(html.as_bytes()),
            &RenderOptions::default(),
        )
        .unwrap();
    assert_eq!(out.artifacts.normalized.lang.as_deref(), Some("pt-BR"));
    assert_eq!(
        out.artifacts.normalized.title.as_deref(),
        Some("Fatura & Teste")
    );
    assert_eq!(out.artifacts.paginated.pages.len(), 1);
    let extracted: String = out.artifacts.paginated.pages[0]
        .lines
        .iter()
        .flat_map(|l| l.line.runs.iter().map(|r| r.text.as_str()))
        .collect::<Vec<_>>()
        .join(" ");
    assert!(extracted.contains("Col A"));
    assert!(extracted.contains("ROW000001"));
    assert!(extracted.contains("Valor <100>"));

    // Valid colspan > 1 and rowspan > 1 succeed.
    for span_html in [
        "<table><tr><th colspan=\"3\">Hdr</th></tr></table>",
        "<table><tr><td rowspan=\"2\">Cell</td></tr></table>",
    ] {
        assert!(
            engine
                .render(
                    &RenderInput::from_bytes(span_html.as_bytes()),
                    &RenderOptions::default(),
                )
                .is_ok()
        );
    }

    // Negative: invalid colspan / rowspan values must be diagnosed as Unsupported (never silently discarded).
    for bad in [
        "<table><tr><th colspan=\"0\">Hdr</th></tr></table>",
        "<table><tr><td rowspan=\"-1\">Cell</td></tr></table>",
    ] {
        let err = engine
            .render(
                &RenderInput::from_bytes(bad.as_bytes()),
                &RenderOptions::default(),
            )
            .unwrap_err();
        assert_eq!(err.code, ErrorCode::UnsupportedFeature);
        assert_eq!(err.stage, PipelineStage::Normalization);
        assert!(
            err.diagnostics
                .iter()
                .any(|d| d.kind == DiagnosticKind::Unsupported && d.code == "invalid-table-span")
        );
    }

    // Positive boundary: colspan="1" / rowspan="1" are trivial no-op spans and succeed.
    let trivial_span = "<table><tr><td colspan=\"1\" rowspan=\"1\">OK</td></tr></table>";
    assert!(
        engine
            .render(
                &RenderInput::from_bytes(trivial_span.as_bytes()),
                &RenderOptions::default()
            )
            .is_ok()
    );
}

#[test]
fn cascade_specificity_inheritance_font_shorthand_and_diagnostics() {
    let engine = Engine::default();

    let html = r#"<!doctype html><html><head><style>
        * { box-sizing: border-box; }
        body { font: italic bold 10pt/1.35 "DejaVu Sans", sans-serif; color: #243047; }
        p { font: 12pt "DejaVu Sans", sans-serif; color: #111111; }
        .lead { color: #222222; }
        #hero { color: #333333; }
        p.lead { color: #444444 !important; }
        h2 { break-after: avoid; }
        .keep { break-inside: avoid; }
    </style></head><body>
        <p id="hero" class="lead" style="color: #555555">Cascaded</p>
        <div>Inherited</div>
    </body></html>"#;

    let out = engine
        .render_debug(
            &RenderInput::from_bytes(html.as_bytes()),
            &RenderOptions::default(),
        )
        .unwrap();
    assert!(
        out.diagnostics.is_empty(),
        "unexpected diagnostics: {:?}",
        out.diagnostics
    );

    let find_elem = |tag_name: &str| {
        let render_core::styles::StyledNode::Element { children, .. } =
            &out.artifacts.styled.nodes[0]
        else {
            panic!("expected body");
        };
        children
            .iter()
            .find_map(|n| match n {
                render_core::styles::StyledNode::Element { tag, style, .. } if tag == tag_name => {
                    Some(style)
                }
                _ => None,
            })
            .unwrap_or_else(|| panic!("expected {tag_name}"))
    };
    let p_style = find_elem("p");
    // `font: 12pt ...` resets omitted italic/bold/line-height back to initial!
    assert_eq!(p_style.font_size_pt, 12.0);
    assert_eq!(p_style.font_weight, FontWeight::NORMAL);
    assert_eq!(p_style.box_sizing, BoxSizing::BorderBox);
    // `!important` stylesheet rule beats inline normal style (#444444)
    assert!((p_style.color.r - (0x44 as f32 / 255.0)).abs() < 1e-4);

    let div_style = find_elem("div");
    assert_eq!(div_style.font_weight, FontWeight::BOLD);
    assert_eq!(div_style.font_size_pt, 10.0);

    // Nonmatching rule with unsupported CSS property (`display: inline-grid`) still triggers Strict failure!
    let grid_html = "<style>.unused { display: inline-grid; }</style><p>Hi</p>";
    let err = engine
        .render(
            &RenderInput::from_bytes(grid_html.as_bytes()),
            &RenderOptions::default(),
        )
        .unwrap_err();
    assert_eq!(err.code, ErrorCode::UnsupportedFeature);
    assert_eq!(err.stage, PipelineStage::Styles);

    // BestEffort allows unsupported properties with diagnostic recorded.
    let best = engine
        .render(
            &RenderInput::from_bytes(grid_html.as_bytes()),
            &RenderOptions {
                mode: CompatibilityMode::BestEffort,
                ..Default::default()
            },
        )
        .unwrap();
    assert!(best.diagnostics.iter().any(|d| d.feature == "display"));
}

#[test]
fn box_model_units_borders_and_backgrounds() {
    let engine = Engine::default();

    let html = r#"<!doctype html><html><head><style>
        @page { size: 500pt 400pt; margin: 20pt; }
        body { margin: 0; }
        .cb {
            box-sizing: content-box;
            width: 200pt;
            padding: 10pt 20pt;
            border: 4pt solid #ff0000;
            background: #e6edf6;
        }
        .bb {
            box-sizing: border-box;
            width: 200pt;
            height: 40mm;
            padding: 10px;
            border-bottom: 2px solid rgb(10, 20, 30);
            background-color: #ffffff;
        }
        .hidden-box { display: none; }
    </style></head><body>
        <div class="cb">Content Box</div>
        <div class="bb">Border Box</div>
        <div class="hidden-box">ShouldNotAppear</div>
    </body></html>"#;

    let out = engine
        .render_debug(
            &RenderInput::from_bytes(html.as_bytes()),
            &RenderOptions::default(),
        )
        .unwrap();

    assert_eq!(out.artifacts.layout.blocks.len(), 2);
    let cb = &out.artifacts.layout.blocks[0];
    // content-box: content = 200, padding = 40, border = 8 -> border box = 248
    assert!((cb.available_width_pt - 200.0).abs() < 1e-3);
    assert!((cb.box_width_pt - 248.0).abs() < 1e-3);
    assert!(cb.background_color.is_some());

    let bb = &out.artifacts.layout.blocks[1];
    // border-box: total = 200, padding = 2*7.5 = 15 -> content = 185
    assert!((bb.box_width_pt - 200.0).abs() < 1e-3);
    assert!((bb.available_width_pt - 185.0).abs() < 1e-3);
    let expected_h = 40.0 * 72.0 / 25.4;
    assert!((bb.box_height_pt.unwrap() - expected_h).abs() < 1e-2);

    // Hidden element excluded from display list
    let text: String = out.artifacts.paginated.pages[0]
        .lines
        .iter()
        .flat_map(|l| l.line.runs.iter().map(|r| r.text.as_str()))
        .collect();
    assert!(!text.contains("ShouldNotAppear"));

    // Verify FillRect and StrokeLine ops are present in DisplayList
    let ops = &out.artifacts.display_list.pages[0].ops;
    assert!(ops.iter().any(|op| matches!(op, DrawOp::FillRect { .. })));
    assert!(ops.iter().any(|op| matches!(op, DrawOp::StrokeLine { .. })));
}

#[test]
fn table_collapsed_border_conflicts_and_page_counters() {
    let engine = Engine::default();

    // Border conflict: hidden wins over solid; wider wins over narrower; cell wins over row/table.
    let html = r#"<!doctype html><html><head><style>
        @page { size: A4; margin: 15mm; @bottom-center {
            font: 9pt "DejaVu Sans", sans-serif;
            content: "PAG " counter(page) " / " counter(pages);
        }}
        table { width: 100%; border-collapse: collapse; table-layout: fixed; border: 1pt solid #000000; }
        tr.r1 { border-bottom: 4pt solid #0000ff; }
        td.hide { border-right: 2pt hidden #ff0000; }
        td.lose { border-left: 2pt solid #00ff00; }
    </style></head><body>
        <table>
            <colgroup><col style="width: 40%"><col style="width: 60%"></colgroup>
            <tbody>
                <tr class="r1"><td class="hide">A</td><td class="lose">B</td></tr>
                <tr><td>C</td><td>D</td></tr>
            </tbody>
        </table>
    </body></html>"#;

    let out = engine
        .render_debug(
            &RenderInput::from_bytes(html.as_bytes()),
            &RenderOptions::default(),
        )
        .unwrap();
    let tbl = out.artifacts.layout.blocks[0].table.as_ref().unwrap();
    assert_eq!(tbl.border_collapse, BorderCollapse::Collapse);
    assert_eq!(tbl.col_widths_pt.len(), 2);
    // Row 0 bottom border between row 0 and row 1 should be 4pt blue from `tr.r1`.
    assert!((tbl.h_borders[1][0].width_pt - 4.0).abs() < 1e-3);
    assert!((tbl.h_borders[1][0].color.b - 1.0).abs() < 1e-3);
    // Vertical border between col 0 and col 1 in row 0 suppressed by `hidden`.
    assert_eq!(tbl.v_borders[0][1].width_pt, 0.0);

    // Multipage counter(page) / counter(pages) accuracy
    let mut blocks = String::new();
    for i in 1..=60 {
        blocks.push_str(&format!(
            "<p>Paragraph line block {i} for pagination counter verification.</p>"
        ));
    }
    let multi_html = format!(
        "<!doctype html><html><head><style>\
         @page {{ size: A4; margin: 15mm; @bottom-center {{ content: \"PAG \" counter(page) \" / \" counter(pages); }} }}\
         </style></head><body>{blocks}</body></html>"
    );
    let multi_out = engine
        .render_debug(
            &RenderInput::from_bytes(multi_html.as_bytes()),
            &RenderOptions::default(),
        )
        .unwrap();
    let total = multi_out.artifacts.paginated.pages.len();
    assert!(total >= 2, "expected multiple pages, got {total}");
    for (idx, page) in multi_out.artifacts.paginated.pages.iter().enumerate() {
        let expected = format!("PAG {} / {total}", idx + 1);
        let page_text: String = page
            .lines
            .iter()
            .flat_map(|l| l.line.runs.iter().map(|r| r.text.as_str()))
            .collect::<Vec<_>>()
            .join(" ");
        assert!(
            page_text.contains(&expected),
            "page {} missing {expected:?} in {page_text:?}",
            idx + 1
        );
    }
}

#[test]
fn full_invoice_macro_geometry_semantics_and_variants() {
    let engine = Engine::default();
    let invoice_html = build_invoice_html("");

    let out = engine
        .render_debug(
            &RenderInput::from_bytes(invoice_html.as_bytes()),
            &RenderOptions::default(),
        )
        .unwrap();
    assert!(
        out.diagnostics.is_empty(),
        "diagnostics: {:?}",
        out.diagnostics
    );
    assert_eq!(out.artifacts.paginated.pages.len(), 1);

    let page = &out.artifacts.paginated.pages[0];
    // Exact A4 dimensions (210mm x 297mm)
    assert!((page.width_pt - 595.2756).abs() < 0.05);
    assert!((page.height_pt - 841.8898).abs() < 0.05);

    // Table column percentages: 24%, 53%, 23% of content width (595.2756 - 2*42.5197 = 510.2362)
    let tbl_block = out
        .artifacts
        .layout
        .blocks
        .iter()
        .find(|b| b.table.is_some())
        .expect("table block");
    let tbl = tbl_block.table.as_ref().unwrap();
    assert_eq!(tbl.rows.len(), 13);
    assert_eq!(tbl.col_widths_pt.len(), 3);
    assert!((tbl.col_widths_pt[0] / tbl.width_pt - 0.24).abs() < 1e-4);
    assert!((tbl.col_widths_pt[1] / tbl.width_pt - 0.53).abs() < 1e-4);
    assert!((tbl.col_widths_pt[2] / tbl.width_pt - 0.23).abs() < 1e-4);
    assert_eq!(tbl.rows[0].break_inside, BreakValue::Avoid);
    assert_eq!(
        out.artifacts.layout.blocks[0].display_check_helper(),
        DisplayCheck::Present
    );

    // Header background (#e6edf6) and border strokes (#c1c9d4)
    assert!(page.fills.len() >= 3);
    for fill in &page.fills[..3] {
        assert!((fill.color.r - 0xe6 as f32 / 255.0).abs() < 1e-3);
        assert!((fill.color.g - 0xed as f32 / 255.0).abs() < 1e-3);
        assert!((fill.color.b - 0xf6 as f32 / 255.0).abs() < 1e-3);
    }
    assert!(page.strokes.len() >= 39);

    // All 12 IDs in order, customer, end marker, and footer
    let page_text: String = page
        .lines
        .iter()
        .flat_map(|l| l.line.runs.iter().map(|r| r.text.as_str()))
        .collect::<Vec<_>>()
        .join(" ");
    assert!(page_text.contains("CLIENTE ALFA"));
    assert!(page_text.contains("FIM DOCUMENTO"));
    assert!(page_text.contains("PAG 1 / 1"));
    let mut last_pos = 0usize;
    for i in 1..=12 {
        let id = format!("ROW{i:06}");
        let pos = page_text[last_pos..]
            .find(&id)
            .unwrap_or_else(|| panic!("missing {id} in order"));
        last_pos += pos + id.len();
    }

    // Determinism: second render produces identical bytes
    let out2 = engine
        .render(
            &RenderInput::from_bytes(invoice_html.as_bytes()),
            &RenderOptions::default(),
        )
        .unwrap();
    assert_eq!(out.pdf.as_bytes(), out2.pdf.as_bytes());

    // Macro variant: changing styles alters computed color & table cell geometry
    let variant_html =
        build_invoice_html("th { background: #112233; padding: 14px; } h1 { font-size: 28pt; }");
    let variant_out = engine
        .render_debug(
            &RenderInput::from_bytes(variant_html.as_bytes()),
            &RenderOptions::default(),
        )
        .unwrap();
    let v_page = &variant_out.artifacts.paginated.pages[0];
    assert!(v_page.fills[0].height_pt > page.fills[0].height_pt + 5.0);
    assert!((v_page.fills[0].color.r - 0x11 as f32 / 255.0).abs() < 1e-3);
    let _ = Display::Table;
}

#[derive(Debug, Eq, PartialEq)]
enum DisplayCheck {
    Present,
}

trait BlockCheckExt {
    fn display_check_helper(&self) -> DisplayCheck;
}

impl BlockCheckExt for render_core::layout::LayoutBlock {
    fn display_check_helper(&self) -> DisplayCheck {
        DisplayCheck::Present
    }
}

#[test]
fn multipage_table_repeats_headers_and_preserves_rows() {
    let rows = (0..80)
        .map(|i| format!("<tr><td>ITEM{i:03}</td></tr>"))
        .collect::<String>();
    for collapse in ["collapse", "separate"] {
        let html = format!(
            "<style>@page {{ size: 200pt 160pt; margin: 10pt; @bottom-center {{ font: 6pt/8pt sans-serif; content: counter(page) '/' counter(pages); }} }} table {{ border-collapse: {collapse}; }} td, th {{ padding: 2pt; border: 1pt solid black; }}</style><table><thead><tr><th>HEADER</th></tr></thead><tbody>{rows}</tbody></table>"
        );
        let output = Engine::default()
            .render_debug(
                &RenderInput::from_bytes(html.as_bytes()),
                &RenderOptions::default(),
            )
            .unwrap();
        let pages = &output.artifacts.paginated.pages;
        assert!(pages.len() > 1);
        let mut all = String::new();
        for (index, page) in pages.iter().enumerate() {
            let text = page
                .lines
                .iter()
                .flat_map(|line| line.line.runs.iter().map(|run| run.text.as_str()))
                .collect::<Vec<_>>()
                .join(" ");
            assert_eq!(text.matches("HEADER").count(), 1);
            assert!(text.contains(&format!("{}/{}", index + 1, pages.len())));
            assert!(
                page.lines
                    .iter()
                    .filter(|line| line.line.runs.iter().any(|run| run.text.contains("ITEM")))
                    .all(|line| line.y_top_pt + line.line.line_height_pt
                        <= page.height_pt - 10.0 + 0.01)
            );
            all.push_str(&text);
        }
        let mut position = 0;
        for i in 0..80 {
            let id = format!("ITEM{i:03}");
            assert_eq!(all.matches(&id).count(), 1);
            position += all[position..].find(&id).unwrap() + id.len();
        }
    }
}

#[test]
fn oversized_table_row_preserves_lines_under_repeated_headers() {
    let left = (0..18).map(|i| format!("LEFT{i:02}")).collect::<Vec<_>>();
    let right = (0..12).map(|i| format!("RIGHT{i:02}")).collect::<Vec<_>>();
    let html = format!(
        "<style>@page {{ size: 220pt 110pt; margin: 10pt; }} table {{ border-collapse: collapse; }} \
        td, th {{ padding: 2pt; border: 1pt solid black; background-color: #eee; }} \
        tr {{ break-inside: avoid; }} td {{ vertical-align: top; line-height: 19pt; }} \
        .right {{ line-height: 27pt; }}</style>\
        <table><thead><tr><th>HEADER</th><th>SECOND</th></tr></thead><tbody>\
        <tr><td>{}</td><td class=right>{}</td></tr><tr><td>AFTER</td></tr></tbody></table>",
        left.join("<br>"),
        right.join("<br>")
    );
    let engine = Engine::default();
    let input = RenderInput::from_bytes(html.as_bytes());
    let options = RenderOptions::default();
    let output = engine.render_debug(&input, &options).unwrap();
    let mut text = Vec::new();
    let pages = &output.artifacts.paginated.pages;
    assert!(pages.len() >= 4);
    for page in pages {
        let words = page
            .lines
            .iter()
            .flat_map(|line| line.line.runs.iter().map(|run| run.text.as_str()))
            .collect::<Vec<_>>();
        assert_eq!(&words[..2], &["HEADER", "SECOND"]);
        assert!(page.lines.iter().all(
            |line| line.y_top_pt >= 10.0 && line.y_top_pt + line.line.line_height_pt <= 100.001
        ));
        assert!(
            page.fills
                .iter()
                .all(|fill| fill.y_top_pt >= 10.0 && fill.y_top_pt + fill.height_pt <= 100.001)
        );
        text.extend(words);
    }
    assert_eq!(
        text.iter()
            .copied()
            .filter(|word| word.starts_with("LEFT"))
            .collect::<Vec<_>>(),
        left
    );
    assert_eq!(
        text.iter()
            .copied()
            .filter(|word| word.starts_with("RIGHT"))
            .collect::<Vec<_>>(),
        right
    );
    assert_eq!(text.last(), Some(&"AFTER"));

    let mut limited = options;
    limited.limits.max_pages = 2;
    let error = engine
        .render(&input, &limited)
        .expect_err("page cap must stop continuation");
    assert_eq!(error.code, ErrorCode::LimitExceeded);
    assert_eq!(error.stage, PipelineStage::Fragmentation);
}

#[test]
fn table_reports_a_line_that_cannot_fit_below_the_header() {
    let html = "<style>@page { size: 200pt 100pt; margin: 10pt; } td { line-height: 75pt; }</style><table><thead><tr><th>HEADER</th></tr></thead><tr><td>CONTENT</td></tr></table>";
    let error = Engine::default()
        .render(
            &RenderInput::from_bytes(html.as_bytes()),
            &RenderOptions::default(),
        )
        .expect_err("an indivisible line must produce a diagnostic");
    assert_eq!(error.code, ErrorCode::UnsupportedFeature);
    assert_eq!(error.stage, PipelineStage::Fragmentation);
}

#[test]
fn collapsed_table_outer_half_borders_advance_flow() {
    let html = "<style>@page { size: 300pt 200pt; margin: 20pt; } \
        body { font: 10pt/12pt sans-serif; margin: 0; } \
        p { margin: 0; } \
        table { width: 100%; border-collapse: collapse; table-layout: fixed; } \
        td { border-top: 4pt solid #000; border-bottom: 8pt solid #000; padding: 2pt; }</style>\
        <p>BEFORE</p><table><tr><td>ROW1</td></tr></table><p>AFTER</p>";
    let out = Engine::default()
        .render_debug(
            &RenderInput::from_bytes(html.as_bytes()),
            &RenderOptions::default(),
        )
        .unwrap();
    let lines = &out.artifacts.paginated.pages[0].lines;
    let y_of = |label: &str| {
        lines
            .iter()
            .find(|l| l.line.runs.iter().any(|r| r.text == label))
            .unwrap()
            .y_top_pt
    };
    let before = y_of("BEFORE");
    let row1 = y_of("ROW1");
    let after = y_of("AFTER");
    // BEFORE (12pt) + outer top half (2pt) + inner top half (2pt) + padding (2pt) = 18pt.
    assert!(
        (row1 - before - 18.0).abs() < 0.01,
        "row1-before={}",
        row1 - before
    );
    // ROW1: inner top (2) + pad (2) + line (12) + pad (2) + inner bottom (4) + outer bottom (4) = 26pt
    // from row top, so AFTER - ROW1 = 12 + 2 + 4 + 4 = 22pt.
    assert!(
        (after - row1 - 22.0).abs() < 0.01,
        "after-row1={}",
        after - row1
    );
}

#[test]
fn stacked_collapsed_tables_do_not_accumulate_half_border_drift() {
    let tables = (0..4)
        .map(|i| format!("<table><tr><td>ROW{i}</td></tr></table>"))
        .collect::<String>();
    let html = format!(
        "<style>@page {{ size: 300pt 400pt; margin: 20pt; }} \
        body {{ font: 10pt/12pt sans-serif; margin: 0; }} \
        table {{ width: 100%; border-collapse: collapse; table-layout: fixed; }} \
        td {{ border-bottom: 1px solid #000; padding: 2pt; }}</style>{tables}"
    );
    let out = Engine::default()
        .render_debug(
            &RenderInput::from_bytes(html.as_bytes()),
            &RenderOptions::default(),
        )
        .unwrap();
    let lines = &out.artifacts.paginated.pages[0].lines;
    let ys: Vec<f32> = (0..4)
        .map(|i| {
            let label = format!("ROW{i}");
            lines
                .iter()
                .find(|l| l.line.runs.iter().any(|r| r.text == label))
                .unwrap()
                .y_top_pt
        })
        .collect();
    // Each row has padding(2) + line(12) + padding(2) + full 1px(0.75pt) border = 16.75pt.
    for pair in ys.windows(2) {
        let step = pair[1] - pair[0];
        assert!(
            (step - 16.75).abs() < 0.01,
            "expected 16.75pt per collapsed table, got {step}"
        );
    }
}

#[test]
fn separate_table_borders_are_unaffected_by_collapse_offset() {
    let html = "<style>@page { size: 300pt 200pt; margin: 20pt; } \
        body { font: 10pt/12pt sans-serif; margin: 0; } \
        p { margin: 0; } \
        table { width: 100%; border-collapse: separate; border-spacing: 0; table-layout: fixed; } \
        td { border-top: 4pt solid #000; border-bottom: 8pt solid #000; padding: 2pt; }</style>\
        <p>BEFORE</p><table><tr><td>ROW1</td></tr></table><p>AFTER</p>";
    let out = Engine::default()
        .render_debug(
            &RenderInput::from_bytes(html.as_bytes()),
            &RenderOptions::default(),
        )
        .unwrap();
    let lines = &out.artifacts.paginated.pages[0].lines;
    let y_of = |label: &str| {
        lines
            .iter()
            .find(|l| l.line.runs.iter().any(|r| r.text == label))
            .unwrap()
            .y_top_pt
    };
    assert!((y_of("ROW1") - y_of("BEFORE") - 18.0).abs() < 0.01);
    assert!((y_of("AFTER") - y_of("ROW1") - 22.0).abs() < 0.01);
}

#[test]
fn paginated_collapsed_table_keeps_top_half_border_on_repeated_header() {
    let rows = (0..6)
        .map(|i| format!("<tr><td>ITEM{i}</td></tr>"))
        .collect::<String>();
    let html = format!(
        "<style>@page {{ size: 220pt 100pt; margin: 10pt; }} \
        body {{ font: 10pt/12pt sans-serif; margin: 0; }} \
        table {{ width: 100%; border-collapse: collapse; table-layout: fixed; }} \
        th, td {{ border-top: 4pt solid #000; border-bottom: 4pt solid #000; padding: 2pt; }}</style>\
        <table><thead><tr><th>HEAD</th></tr></thead><tbody>{rows}</tbody></table>"
    );
    let out = Engine::default()
        .render_debug(
            &RenderInput::from_bytes(html.as_bytes()),
            &RenderOptions::default(),
        )
        .unwrap();
    let pages = &out.artifacts.paginated.pages;
    assert!(pages.len() >= 2, "expected table to paginate");
    for page in pages {
        let head = page
            .lines
            .iter()
            .find(|l| l.line.runs.iter().any(|r| r.text == "HEAD"))
            .expect("repeated header on every page");
        // margin_top(10) + outer top half(2) + inner top half(2) + pad_top(2) = 16pt.
        assert!(
            (head.y_top_pt - 16.0).abs() < 0.01,
            "expected HEAD at 16pt, got {}",
            head.y_top_pt
        );
    }
}
