use serde_json::Value;
use std::io::Write;
use std::process::{Command, Stdio};

fn inspect(html: &str, mode: &str) -> Result<Value, String> {
    let mut child = Command::new(env!("CARGO_BIN_EXE_ferrink"))
        .args(["inspect", "-", mode])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(html.as_bytes())
        .unwrap();
    let output = child.wait_with_output().unwrap();
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).into_owned());
    }
    Ok(serde_json::from_slice(&output.stdout).unwrap())
}

fn element<'a>(page: &'a Value, label: &str) -> &'a Value {
    page["elements"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["text"] == label)
        .unwrap()
}

fn coord(e: &Value, axis: usize) -> f64 {
    e["bbox_pt"][axis].as_f64().unwrap()
}

#[test]
fn column_gap_preserves_item_order_and_auto_heights() {
    let html = "<style>@page { size:200pt 200pt; margin:20pt } .flex { display:flex; flex-direction:column; gap:10pt } .flex div { margin:0; line-height:20pt }</style><div class='flex'><div>First</div><div>Second</div><div>Third</div></div>";
    let report = inspect(html, "--strict").unwrap();
    assert_eq!(report["page_count"], 1);
    let page = &report["pages"][0];
    let first = element(page, "First");
    let second = element(page, "Second");
    let third = element(page, "Third");
    assert!((coord(second, 1) - coord(first, 1) - 30.).abs() < 0.001);
    assert!((coord(third, 1) - coord(second, 1) - 30.).abs() < 0.001);
}

#[test]
fn gap_is_discarded_at_page_break_between_items() {
    let html = "<style>@page { size:200pt 90pt; margin:20pt } .flex { display:flex; flex-direction:column; gap:10pt } .flex div { margin:0; line-height:25pt }</style><div class='flex'><div>First</div><div>Second</div><div>Third</div></div>";
    let report = inspect(html, "--strict").unwrap();
    assert_eq!(report["page_count"], 3);
    for (i, label) in ["First", "Second", "Third"].iter().enumerate() {
        assert!((coord(element(&report["pages"][i], label), 1) - 20.).abs() < 0.001);
    }
}

#[test]
fn mixed_directions_do_not_change_column_order() {
    let html = "<style>@page { size:200pt 200pt; margin:20pt } .flex { display:flex; flex-direction:column; gap:10pt } .flex div { margin:0; line-height:20pt }</style><div class='flex' dir='rtl'><div dir='ltr'>First</div><div dir='rtl'>Second</div><div dir='ltr'>Third</div></div>";
    let report = inspect(html, "--strict").unwrap();
    let page = &report["pages"][0];
    let a = coord(element(page, "First"), 1);
    let b = coord(element(page, "Second"), 1);
    let c = coord(element(page, "Third"), 1);
    assert!((b - a - 30.).abs() < 0.001);
    assert!((c - b - 30.).abs() < 0.001);
}

#[test]
fn unsupported_flex_shapes_fail_strict_and_warn_compatible() {
    for html in [
        "<div style='display:flex;flex-direction:row'><div>Text</div></div>",
        "<div style='display:flex;flex-direction:column;flex-wrap:wrap'><div>Text</div></div>",
        "<div style='display:flex;flex-direction:column'>Text</div>",
    ] {
        assert!(inspect(html, "--strict").is_err(), "{html}");
        let report = inspect(html, "--compatible").unwrap();
        assert!(
            !report["diagnostics"].as_array().unwrap().is_empty(),
            "{html}"
        );
        assert!(
            report["pages"]
                .as_array()
                .unwrap()
                .iter()
                .any(|page| page["elements"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|e| e["text"] == "Text")),
            "{html}"
        );
    }
}

#[test]
fn margins_add_to_gap_and_mixed_text_keeps_its_geometry() {
    let render = |layout| {
        inspect(&format!("<style>section {{{layout}}} div {{line-height:20pt;margin:0}} .a {{margin-bottom:5pt}} .b {{margin-top:7pt}}</style><section><div class='a'>Start</div><div dir='rtl' class='b'>ABC שלום 123</div></section>"), "--strict").unwrap()
    };
    let flex = render("display:flex;flex-direction:column;gap:10pt");
    let control = render("display:block");
    let items = flex["pages"][0]["elements"].as_array().unwrap();
    let baseline = control["pages"][0]["elements"].as_array().unwrap();
    assert_eq!(items.len(), baseline.len());
    assert!(items.len() >= 3);
    for (item, reference) in items.iter().zip(baseline).skip(1) {
        assert_eq!(item["text"], reference["text"]);
        assert_eq!(coord(item, 0), coord(reference, 0));
        assert!((coord(item, 1) - coord(&items[0], 1) - 42.).abs() < 0.001);
    }
}

#[test]
fn fixed_rows_wrap_with_asymmetric_margins_and_direction() {
    for (dir, expected) in [("ltr", [22., 95., 20.]), ("rtl", [117., 30., 120.])] {
        let html = format!(
            "<style>@page{{size:200pt 200pt;margin:20pt}}body{{margin:0}}section{{display:flex;flex-direction:column;flex-wrap:wrap;gap:10pt}} #r{{flex-direction:row!important}}div{{width:60pt;line-height:20pt;text-align:left}}.a{{margin:2pt 3pt 4pt 2pt}}.b{{width:75pt}}</style><section dir='{dir}' id='r' style='flex-direction:column'><div class='a'>A</div><div class='b'>B</div><div>C</div></section>"
        );
        let doc = inspect(&html, "--strict").unwrap();
        let items = doc["pages"][0]["elements"].as_array().unwrap();
        assert_eq!(items.len(), 3);
        for (i, x) in expected.iter().enumerate() {
            assert!((coord(&items[i], 0) - x).abs() < 0.01, "{dir} {items:?}");
            assert!((coord(&items[i], 1) - [22., 20., 56.][i]).abs() < 0.01);
        }
    }
}

#[test]
fn fixed_rows_move_together_without_gap_on_new_page() {
    for (height, forced) in [(85, ""), (200, "break-before:page")] {
        let html = format!(
            "<style>@page{{size:200pt {height}pt;margin:20pt}}body{{margin:0}}section{{display:flex;flex-direction:row;flex-wrap:wrap;gap:10pt}}div{{width:75pt;line-height:20pt}}</style><section><div>A</div><div>B</div><div>C</div><div style='{forced}'>D</div></section>"
        );
        let doc = inspect(&html, "--strict").unwrap();
        assert_eq!(doc["page_count"], 2);
        for i in 0..2 {
            let items = doc["pages"][i]["elements"].as_array().unwrap();
            assert_eq!(items.len(), 2);
            assert_eq!(coord(&items[0], 1), 20.);
            assert_eq!(coord(&items[1], 0), 105.);
        }
    }
}

#[test]
fn fixed_rows_reject_unknown_geometry_and_shrink() {
    for css in [
        "width:50%",
        "width:90pt",
        "width:180pt",
        "width:40pt;order:2",
        "width:40pt;padding:4pt",
        "width:40pt;flex-grow:1",
        "width:40pt;align-self:center",
        "width:40pt;line-height:250pt",
    ] {
        let html = format!(
            "<style>@page{{size:200pt 200pt;margin:20pt}}section{{display:flex;flex-direction:row}}div{{{css}}}</style><section><div>A</div><div>B</div></section>"
        );
        assert!(inspect(&html, "--strict").is_err(), "{css}");
    }
}
