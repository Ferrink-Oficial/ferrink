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
        return Err(String::from_utf8(output.stderr).unwrap());
    }
    Ok(serde_json::from_slice(&output.stdout).unwrap())
}

#[test]
fn fragments_links_and_destinations_move_without_reflow() {
    let render = |position| {
        inspect(&format!(
        "<style>div {{ position:{position}; left:16px; top:6pt; background-color:blue; border:1pt solid red }}</style><div id='start'><a href='https://example.com'>Link</a><br>{}</div><p>Next</p>",
        "Item<br>".repeat(110)), "--strict").unwrap()
    };
    let control = render("static");
    let shifted = render("relative");
    assert!(control["page_count"].as_u64().unwrap() >= 3);
    assert_eq!(control["page_count"], shifted["page_count"]);
    assert_eq!(
        shifted["destinations"][0]["y_top_pt"].as_f64().unwrap(),
        control["destinations"][0]["y_top_pt"].as_f64().unwrap() + 6.
    );
    let mut items = 0;
    let mut link = false;
    let mut next = false;
    for (i, page) in control["pages"].as_array().unwrap().iter().enumerate() {
        let elements = page["elements"].as_array().unwrap();
        let moved = shifted["pages"][i]["elements"].as_array().unwrap();
        assert_eq!(elements.len(), moved.len());
        for (a, b) in elements.iter().zip(moved) {
            assert_eq!(a["kind"], b["kind"]);
            assert_eq!(a["text"], b["text"]);
            if a["text"] == "Next" {
                assert_eq!(a, b);
                next = true;
                continue;
            }
            items += usize::from(a["text"] == "Item");
            link |= a["kind"] == "link";
            for (axis, delta) in [12., 6., 0., 0.].into_iter().enumerate() {
                let coord = |el: &Value| el["bbox_pt"][axis].as_f64().unwrap();
                assert!((coord(b) - coord(a) - delta).abs() < 0.001);
            }
        }
    }
    assert!(link && next);
    assert_eq!(items, 110);
}

#[test]
fn physical_insets_cascade_and_resolve_by_direction() {
    for (style, dx, dy) in [
        ("left:2pt;right:5pt;top:-3pt;bottom:4pt", 2., -3.),
        ("direction:rtl;left:2pt;right:5pt;bottom:4pt", -5., -4.),
        ("left:2pt;left:auto;right:-4pt", 4., 0.),
        ("left:5pt;position:static", 0., 0.),
    ] {
        let render = |pos| {
            inspect(
                &format!("<div style='position:{pos};{style}'>ABC שלום</div>"),
                "--strict",
            )
            .unwrap()
        };
        let coord = |pos, axis: usize| {
            render(pos)["pages"][0]["elements"][0]["bbox_pt"][axis]
                .as_f64()
                .unwrap()
        };
        for (axis, delta) in [dx, dy].into_iter().enumerate() {
            assert!((coord("relative", axis) - coord("static", axis) - delta).abs() < 0.001);
        }
    }
}

#[test]
fn unsupported_contexts_still_report_layout_errors() {
    for html in [
        "<span style='position:relative'>X</span>",
        "<div style='position:relative'><p>X</p></div>",
        "<div style='position:relative;top:10%'>X</div>",
        "<div style='position:relative;inset:1pt'>X</div>",
        "<section><div style='position:relative'>X</div></section>",
        "<div style='position:fixed'>X</div>",
        "<div style='position:absolute'>X</div>",
        "<div style='display:grid'>X</div>",
        "<div style='display:flex'>X</div>",
    ] {
        assert!(inspect(html, "--strict").is_err(), "{html}");
        let output = inspect(html, "--compatible").unwrap();
        assert!(!output["diagnostics"].as_array().unwrap().is_empty());
        assert_eq!(output["pages"][0]["elements"][0]["text"], "X");
    }
}
