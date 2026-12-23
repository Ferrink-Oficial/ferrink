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
        ("direction:rtl;left:2pt;right:5pt;bottom:4pt", 2., -4.),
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

#[test]
fn containing_direction_and_signed_zero() {
    for (body, child, expected) in [("rtl", "ltr", -5.0), ("ltr", "rtl", 2.0)] {
        let render = |pos| {
            inspect(&format!("<body dir='{body}'><div dir='{child}' style='position:{pos};left:2pt;right:5pt'>X</div></body>"), "--strict").unwrap()
        };
        let x = |pos| {
            render(pos)["pages"][0]["elements"][0]["bbox_pt"][0]
                .as_f64()
                .unwrap()
        };
        assert!((x("relative") - x("static") - expected).abs() < 0.001);
    }
    assert!(inspect("<div style='position:relative;left:+0'>X</div>", "--strict").is_ok());
}

#[test]
fn destination_follows_heading_moved_to_next_page() {
    let html = format!(
        "<style>@page {{ size: 200pt 100pt; margin:20pt }} p {{ margin:0; line-height:20pt }} h1 {{ margin:0; line-height:20pt; position:relative;top:10pt }}</style><p>{}</p><h1 id='heading'>Heading</h1>",
        "Line<br>".repeat(2)
    );
    let out = inspect(&html, "--strict").unwrap();
    let destination = &out["destinations"][0];
    let bookmark = &out["bookmarks"][0];
    let page = destination["page"].as_u64().unwrap() as usize;
    assert_eq!(page, 2);
    let heading = out["pages"][page - 1]["elements"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["text"] == "Heading")
        .unwrap();
    let y = heading["bbox_pt"][1].as_f64().unwrap();
    assert_eq!(destination["y_top_pt"].as_f64().unwrap(), y);
    assert_eq!(bookmark["y_top_pt"].as_f64().unwrap(), y);
    assert_eq!(y, 30.0);
}

#[test]
fn fixed_stamp_uses_each_page_area_without_changing_flow() {
    let render = |stamp: &str| {
        inspect(&format!(r#"<style>
        @page {{size:240pt 140pt;margin:20pt}}
        @page :left {{margin-left:30pt;margin-right:10pt}}
        body {{margin:0;font-size:10pt;line-height:15pt}}
        div {{position:relative;left:0;top:5pt}}
        .stamp {{position:fixed;left:120pt}}
        </style><body><p id="here"><a href="https://example.com">Start</a><br>{}</p>{stamp}<p>End</p>"#,
        "Line<br>".repeat(20)), "--strict").unwrap()
    };
    let control = render("");
    let stamped = render("<div class='stamp'>DRAFT</div>");
    assert_eq!(control["page_count"], stamped["page_count"]);
    assert_eq!(control["destinations"], stamped["destinations"]);
    assert!(control["page_count"].as_u64().unwrap() >= 3);
    for (i, page) in stamped["pages"].as_array().unwrap().iter().enumerate() {
        let mut elements = page["elements"].as_array().unwrap().clone();
        let index = elements.iter().position(|e| e["text"] == "DRAFT").unwrap();
        let stamp = elements.remove(index);
        assert_eq!(stamp["text"], "DRAFT");
        assert_eq!(
            stamp["bbox_pt"][0].as_f64(),
            Some(if i % 2 == 0 { 140. } else { 150. })
        );
        assert_eq!(stamp["bbox_pt"][1].as_f64(), Some(25.));
        assert_eq!(Value::Array(elements), control["pages"][i]["elements"]);
    }
}

#[test]
fn fixed_stamp_rejects_ambiguous_geometry_and_interactive_content() {
    for (attr, content) in [
        ("right:0", "Stamp"),
        ("top:-1pt", "Stamp"),
        ("left:199pt", "Stamp"),
        ("top:99pt", "Stamp"),
        ("width:120pt", "Stamp"),
        ("", "<a href='https://example.com'>Stamp</a>"),
        ("", "Stamp<br>Stamp"),
        ("", "Stamp ".repeat(20).as_str()),
    ] {
        let html = format!(
            "<style>@page {{size:240pt 140pt;margin:20pt}}</style><div style='position:fixed;left:0;top:0;{attr}'>{content}</div><p>Flow</p>"
        );
        assert!(inspect(&html, "--strict").is_err(), "{html}");
        let output = inspect(&html, "--compatible").unwrap();
        assert!(
            !output["diagnostics"].as_array().unwrap().is_empty(),
            "{html}"
        );
        assert!(output["pages"].to_string().contains("Stamp"), "{html}");
    }
}

#[test]
fn fixed_only_document_and_cascade_reset() {
    let render = |pos| {
        inspect(&format!("<style>div {{position:fixed;left:8pt;top:5pt}}</style><div style='position:{pos}'>Stamp</div>"), "--strict").unwrap()
    };
    let fixed = render("fixed");
    assert_eq!(fixed["page_count"], 1);
    assert_eq!(fixed["pages"][0]["elements"][0]["text"], "Stamp");
    assert_eq!(
        render("static")["pages"],
        inspect("<div>Stamp</div>", "--strict").unwrap()["pages"]
    );
}

#[test]
fn fixed_stamp_preserves_inline_source_order_in_compatible_fallback() {
    for left in ["0", "999pt"] {
        let html = format!(
            "<body>Alpha <div style='position:fixed;left:{left};top:60pt'>Stamp</div>Bravo</body>"
        );
        assert!(inspect(&html, "--strict").is_err());
        let output = inspect(&html, "--compatible").unwrap();
        assert!(!output["diagnostics"].as_array().unwrap().is_empty());
        let control = inspect(&html.replace("fixed", "static"), "--strict").unwrap();
        assert_eq!(output["pages"], control["pages"]);
    }
}

#[test]
fn fixed_fallback_does_not_steal_ancestor_margins_or_destinations() {
    for attr in [
        "id='here'",
        "style='margin:30pt'",
        "style='padding:5pt'",
        "style='background-color:red'",
    ] {
        let html =
            format!("<body {attr}><div style='position:fixed;left:0;top:0'>Stamp</div><p>Flow</p>");
        assert!(inspect(&html, "--strict").is_err(), "{html}");
        let output = inspect(&html, "--compatible").unwrap();
        let control = inspect(&html.replace("fixed", "static"), "--strict").unwrap();
        assert_eq!(output["pages"], control["pages"]);
        assert_eq!(output["destinations"], control["destinations"]);
    }
}
