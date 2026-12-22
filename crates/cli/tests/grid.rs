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
fn element<'a>(page: &'a Value, text: &str) -> &'a Value {
    page["elements"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["text"] == text)
        .unwrap()
}
fn coord(e: &Value, axis: usize) -> f64 {
    e["bbox_pt"][axis].as_f64().unwrap()
}

#[test]
fn equal_tracks_place_items_in_ltr_and_rtl_order() {
    for (direction, first, second) in [("ltr", 20., 105.), ("rtl", 180., 95.)] {
        let html = format!(
            "<style>@page {{ size:200pt 200pt; margin:20pt }} body {{ margin:0 }} .g {{ display:grid; grid-template-columns:1fr 1fr; gap:10pt }} .g div {{ margin:0; line-height:20pt }}</style><div class='g' dir='{direction}'><div>A</div><div>B</div><div>C</div></div>"
        );
        let out = inspect(&html, "--strict").unwrap();
        let page = &out["pages"][0];
        let a = element(page, "A");
        let b = element(page, "B");
        let c = element(page, "C");
        let start = |e: &Value| coord(e, 0) + if direction == "rtl" { coord(e, 2) } else { 0. };
        assert!((start(a) - first).abs() < 0.001, "{direction}: {a}");
        assert!((start(b) - second).abs() < 0.001, "{direction}: {b}");
        assert!((start(c) - first).abs() < 0.001);
        assert!((coord(c, 1) - coord(a, 1) - 30.).abs() < 0.001);
    }
}

#[test]
fn rows_paginate_without_carrying_gap() {
    for forced in [false, true] {
        let height = if forced { 200 } else { 90 };
        let break_style = if forced { "break-before:page;" } else { "" };
        let html = format!(
            "<style>@page {{ size:200pt {height}pt; margin:20pt }} body {{ margin:0 }} .g {{ display:grid; grid-template-columns:1fr 1fr; gap:10pt }} .g div {{ margin:0; line-height:25pt }} .next {{ {break_style} }}</style><div class='g'><div>A</div><div>B</div><div class='next'>C</div><div>D</div></div>"
        );
        let out = inspect(&html, "--strict").unwrap();
        assert_eq!(out["page_count"], 2, "forced={forced}");
        for (i, labels) in [["A", "B"], ["C", "D"]].iter().enumerate() {
            for label in labels {
                assert!((coord(element(&out["pages"][i], label), 1) - 20.).abs() < 0.001);
            }
        }
    }
}

#[test]
fn separate_rules_cascade_and_support_two_to_eight_tracks() {
    for n in 2..=8 {
        let tracks = vec!["1fr"; n].join(" ");
        let items = (0..n)
            .map(|i| format!("<div>Item{i}</div>"))
            .collect::<String>();
        let html = format!(
            "<style>@page {{ size:400pt 200pt; margin:20pt }} body {{ margin:0 }} .g {{ display:grid }} .g {{ grid-template-columns:{tracks}; gap:10pt }} .g div {{ margin:0 }}</style><div class='g'>{items}</div>"
        );
        let out = inspect(&html, "--strict").unwrap();
        let page = &out["pages"][0];
        let y = coord(element(page, "Item0"), 1);
        for i in 1..n {
            assert_eq!(coord(element(page, &format!("Item{i}")), 1), y);
        }
    }
}

#[test]
fn unsupported_tracks_and_placement_fail_strict() {
    for css in [
        "grid-template-columns:1fr",
        "grid-template-columns:1fr 2fr",
        "grid-template-columns:repeat(2,1fr)",
        "grid-template-columns:1fr 1fr 1fr 1fr 1fr 1fr 1fr 1fr 1fr",
        "grid-template-columns:1fr 1fr;grid-auto-flow:column",
    ] {
        let html = format!("<div style='display:grid;{css}'><div>Text</div></div>");
        assert!(inspect(&html, "--strict").is_err(), "{css}");
    }
    let html = "<div style='display:grid;grid-template-columns:1fr 1fr'><div style='grid-column:2'>Text</div></div>";
    assert!(inspect(html, "--strict").is_err());
}

#[test]
fn margins_tallest_item_and_cascaded_gaps_determine_positions() {
    let html = "<style>@page{size:200pt 200pt;margin:20pt}body{margin:0} #g{display:grid;grid-template-columns:1fr 1fr;gap:10pt!important} .g{display:block;gap:1pt} #g div{margin:0;line-height:20pt}</style><div id='g' class='g' style='column-gap:8pt;row-gap:5pt!important'><div style='margin:3pt 0 7pt 4pt'>A<br>B</div><div>C</div><div>D</div></div>";
    let doc = inspect(html, "--strict").unwrap();
    let p = &doc["pages"][0];
    for (label, x, y) in [
        ("A", 24., 23.),
        ("B", 24., 43.),
        ("C", 105., 20.),
        ("D", 20., 75.),
    ] {
        let e = element(p, label);
        assert!(
            (coord(e, 0) - x).abs() < 0.001 && (coord(e, 1) - y).abs() < 0.001,
            "{e}"
        );
    }
}

#[test]
fn unsupported_items_warn_and_overlarge_rows_fail() {
    for style in [
        "width:20pt",
        "background-color:red",
        "grid-row-start:2",
        "order:2",
        "align-self:end",
    ] {
        let html = format!(
            "<div style='display:grid;grid-template-columns:1fr 1fr'><div style='{style}'>A</div></div>"
        );
        assert!(inspect(&html, "--strict").is_err(), "{style}");
        let doc = inspect(&html, "--compatible").unwrap();
        assert!(
            doc["diagnostics"].as_array().is_some_and(|d| !d.is_empty()),
            "{doc}"
        );
    }
    for css in ["line-height:100pt", "margin-left:120pt"] {
        let html = format!(
            "<style>@page{{size:200pt 90pt;margin:20pt}}</style><div style='display:grid;grid-template-columns:1fr 1fr'><div style='{css}'>A</div></div>"
        );
        assert!(inspect(&html, "--strict").is_err(), "{css}");
    }
}

#[test]
fn display_override_disables_grid_and_empty_items_cannot_shift_columns() {
    let html = "<style>.g{display:grid;grid-template-columns:1fr 1fr}</style><div class='g' style='display:block'><div>A</div><div>B</div></div>";
    let doc = inspect(html, "--strict").unwrap();
    let p = &doc["pages"][0];
    assert!(coord(element(p, "B"), 1) > coord(element(p, "A"), 1));
    for content in [
        "<span></span>",
        "<span style='display:none'>hidden</span>",
        "<div>nested</div>",
    ] {
        let html = format!(
            "<div style='display:grid;grid-template-columns:1fr 1fr'><div>{content}</div><div>B</div></div>"
        );
        assert!(inspect(&html, "--strict").is_err(), "{content}");
    }
}
