use render_core::draw::DrawOp;
use render_core::styles::TextAlign;
use render_core::{
    CompatibilityMode, DebugRenderOutput, Engine, PageOptions, RenderInput, RenderOptions,
};

fn strict_a4_options() -> RenderOptions {
    RenderOptions {
        mode: CompatibilityMode::Strict,
        page: PageOptions::default(),
        ..Default::default()
    }
}

fn render_strict(html: &str) -> DebugRenderOutput {
    Engine::default()
        .render_debug(
            &RenderInput::from_bytes(html.as_bytes()),
            &strict_a4_options(),
        )
        .expect("render succeeds")
}

#[test]
fn orphans_widows_and_pagination_keep_lines_together() {
    let lines_p1 = (1..=5)
        .map(|i| format!("Head line {i}"))
        .collect::<Vec<_>>()
        .join("<br/>");
    let lines_p2 = (1..=6)
        .map(|i| format!("Clause line {i}"))
        .collect::<Vec<_>>()
        .join("<br/>");
    let html = format!(
        r#"<!doctype html><html><head><style>
        @page {{ size: 300pt 120pt; margin: 10pt; }}
        p {{ margin: 0; font-size: 10pt; line-height: 14pt; orphans: 3; widows: 3; }}
        </style></head><body>
        <p>{lines_p1}</p>
        <p>{lines_p2}</p>
        </body></html>"#
    );

    let out = render_strict(&html);
    assert_eq!(out.artifacts.paginated.pages.len(), 2);
    assert_eq!(out.artifacts.paginated.pages[0].lines.len(), 5);
    assert_eq!(out.artifacts.paginated.pages[1].lines.len(), 6);

    // Boundary: orphans/widows larger than page capacity still makes forward progress cleanly.
    let overflow = (1..=10)
        .map(|i| format!("Long {i}"))
        .collect::<Vec<_>>()
        .join("<br/>");
    let bound_html = format!(
        r#"<!doctype html><html><head><style>
        @page {{ size: 300pt 90pt; margin: 10pt; }}
        p {{ margin: 0; font-size: 10pt; line-height: 14pt; orphans: 20; widows: 20; }}
        </style></head><body><p>{overflow}</p></body></html>"#
    );
    let bound_out = render_strict(&bound_html);
    assert!(bound_out.artifacts.paginated.pages.len() >= 2);
}

#[test]
fn table_colspan_rowspan_caption_and_border_spacing() {
    let html = r#"<!doctype html><html><head><style>
        @page { size: 420pt 320pt; margin: 20pt; }
        table { width: 100%; border-collapse: collapse; table-layout: fixed; }
        caption { font-weight: bold; margin-bottom: 6pt; }
        th, td { border: 1pt solid #222222; padding: 4pt; font-size: 10pt; }
    </style></head><body>
      <table>
        <caption>Quarterly Summary</caption>
        <tr><th colspan="3">Full Header</th></tr>
        <tr><td rowspan="2">Side</td><td>Row1-B</td><td>Row1-C</td></tr>
        <tr><td>Row2-B</td><td>Row2-C</td></tr>
      </table>
    </body></html>"#;

    let out = render_strict(html);
    let page = &out.artifacts.paginated.pages[0];
    let texts: Vec<String> = page
        .lines
        .iter()
        .map(|l| {
            l.line
                .runs
                .iter()
                .map(|r| r.text.as_str())
                .collect::<String>()
        })
        .collect();
    assert!(texts.iter().any(|t| t.contains("Quarterly Summary")));
    assert!(texts.iter().any(|t| t.contains("Full Header")));
    assert!(texts.iter().any(|t| t.contains("Side")));

    let table_block = out
        .artifacts
        .layout
        .blocks
        .iter()
        .find(|b| b.table.is_some())
        .expect("table block present");
    let tbl = table_block.table.as_ref().unwrap();
    assert_eq!(tbl.col_widths_pt.len(), 3);
    assert_eq!(tbl.v_borders[0][1].width_pt, 0.0);
    assert_eq!(tbl.v_borders[0][2].width_pt, 0.0);
    assert_eq!(tbl.h_borders[2][0].width_pt, 0.0);

    let sep_html = r#"<!doctype html><html><body>
      <table style="border-collapse: separate; border-spacing: 6pt; width: 200pt;">
        <tr><td colspan="2" style="border: 1pt solid black;">Top</td></tr>
        <tr><td style="border: 1pt solid black;">L</td><td style="border: 1pt solid black;">R</td></tr>
      </table>
    </body></html>"#;
    let sep_out = render_strict(sep_html);
    let sep_tbl = sep_out.artifacts.layout.blocks[0].table.as_ref().unwrap();
    assert!((sep_tbl.border_spacing_pt - 6.0).abs() < 1e-4);
}

#[test]
fn multicolumn_layout_balances_and_overflows_pages() {
    let mut paragraphs = String::new();
    for i in 1..=24 {
        paragraphs.push_str(&format!(
            "<p>Column paragraph {i}: structured text designed to flow cleanly across multiple columns and pages.</p>"
        ));
    }
    let html = format!(
        r#"<!doctype html><html><head><style>
        @page {{ size: 420pt 260pt; margin: 20pt; }}
        .cols {{ column-count: 2; column-gap: 18pt; column-rule: 1pt dashed #445566; }}
        p {{ margin: 0 0 6pt 0; font-size: 10pt; line-height: 13pt; }}
        </style></head><body><div class="cols">{paragraphs}</div></body></html>"#
    );

    let out = render_strict(&html);
    assert!(out.artifacts.paginated.pages.len() >= 2);
    let p0 = &out.artifacts.paginated.pages[0];
    assert!(p0.lines.iter().any(|l| l.x_pt < 200.0));
    assert!(p0.lines.iter().any(|l| l.x_pt > 200.0));
    assert!(!p0.strokes.is_empty());
}

#[test]
fn inline_block_labels_grid_wraps_and_paginates() {
    let mut cards = String::new();
    for i in 1..=9 {
        cards.push_str(&format!(
            r#"<article><b>Label {i}</b><br/>SKU-{i:03}</article>"#
        ));
    }
    let html = format!(
        r#"<!doctype html><html><head><style>
        @page {{ size: 420pt 220pt; margin: 20pt; }}
        body {{ margin: 0; font-size: 9pt; }}
        article {{
            display: inline-block;
            vertical-align: top;
            box-sizing: border-box;
            width: 32%;
            height: 45pt;
            margin: 3pt 0.5%;
            padding: 4pt;
            border: 1pt solid #bac4cf;
            border-radius: 3pt;
        }}
        </style></head><body>{cards}</body></html>"#
    );

    let out = render_strict(&html);
    let block = &out.artifacts.layout.blocks[0];
    assert_eq!(block.lines.len(), 3);
    for line in &block.lines {
        assert_eq!(line.inline_boxes.len(), 3);
    }
    assert!(out.pdf.as_bytes().starts_with(b"%PDF-"));
}

#[test]
fn lists_combinators_pseudo_selectors_and_text_effects() {
    let html = r#"<!doctype html><html><head><style>
        @page { size: 420pt 520pt; margin: 24pt; }
        .doc > p:first-child { text-indent: 18pt; text-align: justify; }
        .doc p + p { text-transform: uppercase; letter-spacing: 1pt; }
        ul.inside { list-style: square inside; }
        ol[start] li:nth-child(even) { color: #114488; text-decoration: underline; }
        .card {
            background-color: #eeeeee;
            border: 2pt dotted #334455;
            border-radius: 6pt;
            opacity: 0.85;
            padding: 8pt;
        }
    </style></head><body>
      <div class="doc">
        <p style="width: 180pt;">Justified paragraph text long enough to wrap across more than one line cleanly.</p>
        <p>uppercase spaced text with <sub>sub</sub> and <sup>sup</sup> and <s>strike</s></p>
      </div>
      <ul class="inside"><li>Inside Bullet</li></ul>
      <ol start="4"><li>Fourth</li><li>Fifth</li></ol>
      <div class="card">Rounded Card</div>
    </body></html>"#;

    let out = render_strict(html);
    let first_p = &out.artifacts.layout.blocks[0];
    assert!(first_p.lines.len() >= 2);
    assert_eq!(first_p.lines[0].text_align, TextAlign::Justify);
    assert!(!first_p.lines[0].is_last_line);
    assert!(first_p.lines.last().unwrap().is_last_line);
    assert!((first_p.lines[0].x_indent_pt - 18.0).abs() < 1e-4);

    let all_ops = &out.artifacts.display_list.pages[0].ops;
    assert!(
        all_ops
            .iter()
            .any(|op| matches!(op, DrawOp::SetExtGState { fill_alpha, .. } if *fill_alpha < 0.99))
    );
    assert!(
        all_ops
            .iter()
            .any(|op| matches!(op, DrawOp::DrawPath { .. }))
    );
}

#[test]
fn container_box_chrome_and_rounded_borders_preserve_across_columns_and_pages() {
    let html = r#"<!doctype html><html><head><style>
        @page { size: 420pt 320pt; margin: 24pt; }
        .cols { column-count: 2; column-gap: 12pt; }
        .box-card {
            background-color: #f1f5f9;
            border: 1.5pt dashed #334155;
            border-radius: 6pt;
            padding: 8pt;
            break-inside: avoid;
        }
    </style></head><body>
      <div class="cols">
        <div class="box-card">
          <h3>Card Title</h3>
          <p>Inside nested child block with padding and rounded dashed border.</p>
        </div>
        <p>Trailing paragraph inside multi-column container.</p>
      </div>
    </body></html>"#;

    let out = render_strict(html);
    let page = &out.artifacts.paginated.pages[0];
    assert!(
        !page.fills.is_empty(),
        "expected container card background fill inside columns"
    );
    assert!(
        !page.rounded_borders.is_empty(),
        "expected rounded border rectangle on .box-card"
    );
    let card_fill = &page.fills[0];
    let card_rb = &page.rounded_borders[0];
    assert!((card_rb.border_radius_pt - 6.0).abs() < 1e-3);
    assert!(card_fill.height_pt > 30.0);
    // Heading inside container card must still produce an outline bookmark.
    assert!(
        out.artifacts
            .paginated
            .bookmarks
            .iter()
            .any(|b| b.title == "Card Title")
    );
}

#[test]
fn list_margin_is_preserved_inside_a_bordered_container() {
    let html = r#"<!doctype html><html><head><style>
        @page { size: 300pt 300pt; margin: 20pt; }
        .toc { border: 1pt solid #888888; padding: 6pt; }
        .toc ol { margin: 4pt 0 0 20pt; padding: 0; }
    </style></head><body>
      <div class="toc"><h2>Contents</h2><ol><li>First</li><li>Second</li></ol></div>
    </body></html>"#;
    let out = render_strict(html);
    let page = &out.artifacts.paginated.pages[0];
    let heading_x = page
        .lines
        .iter()
        .find(|l| l.line.runs.iter().any(|r| r.text.contains("Contents")))
        .unwrap()
        .x_pt;
    let item_x = page
        .lines
        .iter()
        .find(|l| l.line.runs.iter().any(|r| r.text.contains("First")))
        .unwrap()
        .x_pt;
    assert!(
        (item_x - heading_x - 20.0).abs() < 0.01,
        "list item text must be indented by the list margin (heading {heading_x}, item {item_x})"
    );
}
