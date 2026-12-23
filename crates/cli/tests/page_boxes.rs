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

fn texts(page: &Value) -> Vec<&str> {
    page["elements"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|e| e["text"].as_str())
        .collect()
}

#[test]
fn first_side_and_base_cascade_with_separate_rules() {
    let html = r#"<style>
      @page { size:200pt 120pt; margin:20pt; @top-center { content:'BASE'; } }
      @page :left { margin-left:30pt; margin-right:10pt; }
      @page :right { margin-left:10pt; margin-right:30pt; }
      @page :right { @top-center { content:'RIGHT-OLD'; } }
      @page :right { @top-center { content:'RIGHT'; } }
      @page :left { @top-center { content:'LEFT'; } }
      @page :first { @top-center { content:'FIRST'; } }
      p { margin:0; } .next { break-before:page; }
    </style><p>One</p><p class='next'>Two</p><p class='next'>Three</p>"#;
    let out = inspect(html, "--strict").unwrap();
    assert_eq!(out["page_count"], 3);
    for (i, expected) in ["FIRST", "LEFT", "RIGHT"].iter().enumerate() {
        let t = texts(&out["pages"][i]);
        assert!(t.contains(expected), "page {}: {t:?}", i + 1);
        assert!(!t.contains(&"BASE") && !t.contains(&"RIGHT-OLD"));
    }
}

#[test]
fn six_slots_counters_and_suppression_with_fallback() {
    let html = r#"<style>
      @page { size:300pt 160pt; margin:30pt;
        @top-left { content:'TL'; } @top-center { content:'TC'; } @top-right { content:'TR'; }
        @bottom-left { content:'BL'; } @bottom-center { content:'BC'; } @bottom-right { content:'BR'; }
      }
      @page :first { @top-left { content:none; } @bottom-left { content:normal; } }
      @page :left { @top-center { content:counter(page); } @bottom-center { content:counter(pages); } }
      p { margin:0; } .next { break-before:page; }
    </style><p>One</p><p class='next'>Two</p><p class='next'>Three</p>"#;
    let out = inspect(html, "--strict").unwrap();
    let first = texts(&out["pages"][0]);
    for text in ["TC", "TR", "BC", "BR"] {
        assert!(first.contains(&text), "{first:?}");
    }
    assert!(!first.contains(&"TL") && !first.contains(&"BL"));
    let second = texts(&out["pages"][1]);
    for text in ["TL", "TR", "BL", "BR", "2", "3"] {
        assert!(second.contains(&text), "{second:?}");
    }
    let third = texts(&out["pages"][2]);
    for text in ["TL", "TC", "TR", "BL", "BC", "BR"] {
        assert!(third.contains(&text), "{third:?}");
    }
}

#[test]
fn override_inherits_base_style() {
    let html = r#"<style>@page { size:200pt 120pt; margin:20pt; @top-center { font-size:7pt; content:'BASE'; } } @page :first { @top-center { content:'FIRST'; } }</style><p>Text</p>"#;
    let control = html
        .replace("@page :first { @top-center { content:'FIRST'; } }", "")
        .replace("'BASE'", "'FIRST'");
    let a = inspect(html, "--strict").unwrap();
    let b = inspect(&control, "--strict").unwrap();
    let find = |v: &Value| {
        v["pages"][0]["elements"]
            .as_array()
            .unwrap()
            .iter()
            .find(|e| e["text"] == "FIRST")
            .unwrap()
            .clone()
    };
    assert_eq!(find(&a), find(&b));
}

#[test]
fn unsupported_overrides_are_reported() {
    for rule in [
        "@page :right { @top-center { color:red; content:'X'; } }",
        "@page :first { @top-center { content:'X' !important; } }",
        "@page :right { @top-center { content:url(test); } }",
    ] {
        let html = format!(
            "<style>@page {{ size:200pt 120pt; margin:20pt; @top-center {{ content:'BASE'; }} }} {rule}</style><p>Text</p>"
        );
        assert!(inspect(&html, "--strict").is_err(), "{rule}");
        let out = inspect(&html, "--compatible").unwrap();
        assert!(!out["diagnostics"].as_array().unwrap().is_empty(), "{rule}");
        assert!(texts(&out["pages"][0]).contains(&"Text"));
        assert!(texts(&out["pages"][0]).contains(&"BASE"));
    }
}

#[test]
fn unresolved_progression_drops_only_side_content() {
    for direction in ["direction:rtl", "direction:var(--d)"] {
        let html = format!(
            r#"<html style="{direction}"><style>
            @page :right {{ @top-left {{content:'SIDE'}} }}
            @page :first {{ @bottom-center {{content:'TITLE'}} }}
            @page {{ @top-left {{content:'BASE'}} }}
        </style><body><p>Text</p></body></html>"#
        );
        assert!(inspect(&html, "--strict").is_err());
        let out = inspect(&html, "--compatible").unwrap();
        let words = texts(&out["pages"][0]);
        assert!(words.contains(&"TITLE") && words.contains(&"BASE") && !words.contains(&"SIDE"));
        assert!(
            out["diagnostics"]
                .as_array()
                .unwrap()
                .iter()
                .any(|d| d["code"] == "unsupported-rtl-facing-pages")
        );
    }
}

#[test]
fn selected_boxes_without_base_and_important_base() {
    let html = r#"<style>
        @page :FIRST { @top-center {content:'Title'} @bottom-center {content:'Hidden'} }
        @page :right { @top-center {content:'Side'} }
        @page { @bottom-center {content:'Legal' !important} }
    </style><div>Body</div>"#;
    let out = inspect(html, "--strict").unwrap();
    let words = texts(&out["pages"][0]);
    assert!(words.contains(&"Title") && words.contains(&"Legal"));
    assert!(!words.contains(&"Side") && !words.contains(&"Hidden"));
}

#[test]
fn important_content_does_not_discard_later_styles() {
    for declaration in [
        "content:'B'; font-size:20pt; color:red; font-weight:bold",
        "font-size:20pt; color:red; font-weight:bold",
    ] {
        let html = format!(
            "<style>@page {{ margin:40pt; @top-left {{ content:'A' !important }} }} @page {{ @top-left {{ {declaration} }} }}</style><p>Body</p>"
        );
        let control = "<style>@page { margin:40pt; @top-left { content:'A'; font-size:20pt; color:red; font-weight:bold } }</style><p>Body</p>";
        let a = inspect(&html, "--strict").unwrap();
        let b = inspect(control, "--strict").unwrap();
        let find = |v: &Value| {
            v["pages"][0]["elements"]
                .as_array()
                .unwrap()
                .iter()
                .find(|e| e["text"] == "A")
                .unwrap()
                .clone()
        };
        assert_eq!(find(&a), find(&b));
        assert_eq!(find(&a)["bbox_pt"][3], 28.0);
        assert!(!texts(&a["pages"][0]).contains(&"B"));
    }
}

#[test]
fn important_style_is_diagnosed() {
    let html =
        "<style>@page { @top-left { content:'A'; color:red !important } }</style><p>Body</p>";
    assert!(inspect(html, "--strict").is_err());
    let out = inspect(html, "--compatible").unwrap();
    assert!(
        out["diagnostics"]
            .as_array()
            .unwrap()
            .iter()
            .any(|d| d["code"] == "unsupported-css-page-box-important")
    );
    assert!(texts(&out["pages"][0]).contains(&"A"));
}

#[test]
fn selected_content_inherits_later_base_page_style() {
    for selector in [":first", ":left", ":right"] {
        let selected = format!("@page {selector} {{ @top-left {{ content:'A' }} }}");
        let base = "@page { margin:40pt; font-size:20pt; @top-left { content:'B'; font-weight:bold; color:red } }";
        for rules in [format!("{selected} {base}"), format!("{base} {selected}")] {
            let html = format!(
                "<style>{rules} p.next {{break-before:page}}</style><p>One</p><p class='next'>Two</p>"
            );
            let out = inspect(&html, "--strict").unwrap();
            let page = if selector == ":left" { 1 } else { 0 };
            let item = out["pages"][page]["elements"]
                .as_array()
                .unwrap()
                .iter()
                .find(|e| e["text"] == "A")
                .unwrap();
            assert_eq!(item["bbox_pt"][3], 28.0, "{selector}: {rules}");
            assert_eq!(item["font_size_pt"], 20.0);
        }
    }
}

#[test]
fn styled_folios_follow_final_page_count_and_selector_priority() {
    let selected = "@page :first{@top-left{content:counter(page,upper-roman)}} @page :right{@top-left{content:counter(page,lower-roman)}} @page :left{@top-left{content:counter(page,upper-latin)}}";
    let base = "@page{size:300pt 200pt;margin:30pt;@top-left{content:'Base'}@bottom-center{content:counter(page, decimal-leading-zero) '/' counter( pages , lower-alpha )}}";
    let body = (1..=27)
        .map(|i| format!("<p>Body{i}</p>"))
        .collect::<String>();
    for rules in [format!("{base}{selected}"), format!("{selected}{base}")] {
        let out = inspect(
            &format!("<style>{rules}p{{break-after:page}}</style>{body}"),
            "--strict",
        )
        .unwrap();
        assert_eq!(out["page_count"], 27);
        for (index, label) in [
            (0, "I"),
            (1, "B"),
            (3, "D"),
            (8, "ix"),
            (25, "Z"),
            (26, "xxvii"),
        ] {
            let t = texts(&out["pages"][index]);
            assert!(t.contains(&label), "{t:?}");
            assert!(
                t.contains(&format!("{:02}/aa", index + 1).as_str()),
                "{t:?}"
            );
        }
    }
}

#[test]
fn malformed_folios_do_not_silently_replace_base_content() {
    for value in [
        "counter(page,)",
        "counter(page,roman)",
        "counter(page,decimal,upper-alpha)",
        "counter(chapter,upper-roman)",
        "counter(pages,lower-alpha",
    ] {
        let html = format!(
            "<style>@page{{margin:30pt;@top-left{{content:'Base';content:{value}}}}}</style><p>Body</p>"
        );
        assert!(inspect(&html, "--strict").is_err(), "{value}");
        let out = inspect(&html, "--compatible").unwrap();
        assert!(texts(&out["pages"][0]).contains(&"Base"));
        assert!(
            out["diagnostics"]
                .as_array()
                .unwrap()
                .iter()
                .any(|d| d["code"] == "unsupported-css-content")
        );
    }
}

#[test]
fn printed_folios_do_not_change_physical_sides_or_total() {
    let base = "@page{size:300pt 200pt;margin:30pt;@bottom-center{content:counter(page,upper-roman) '/' counter(pages)}}@page :left{@top-left{content:'LEFT'}}@page :right{@top-left{content:'RIGHT'}}";
    let first = "@page :first{counter-reset:page 8 ! IMPORTANT;@top-left{content:'FIRST'}}@page :first{counter-reset:page 1}";
    for css in [format!("{base}{first}"), format!("{first}{base}")] {
        let doc = inspect(
            &format!("<style>{css}p{{break-after:page}}</style><p>One</p><p>Two</p><p>Three</p>"),
            "--strict",
        )
        .unwrap();
        assert_eq!(doc["page_count"], 3);
        for (i, (side, folio)) in [("FIRST", "VIII/3"), ("LEFT", "IX/3"), ("RIGHT", "X/3")]
            .iter()
            .enumerate()
        {
            let labels = texts(&doc["pages"][i]);
            assert!(
                labels.contains(side) && labels.contains(folio),
                "{labels:?}"
            );
        }
    }
}

#[test]
fn folio_reset_limits_and_compatible_fallback() {
    for (value, expected) in [
        ("page", "00"),
        ("page +9", "09"),
        ("page 2147483647", "2147483647"),
    ] {
        let html = format!(
            "<style>@page{{margin:40pt;@bottom-center{{content:counter(page,decimal-leading-zero)}}}}@page :first{{counter-reset:page 2;counter-reset:{value}}}</style><p>X</p>"
        );
        assert!(texts(&inspect(&html, "--strict").unwrap()["pages"][0]).contains(&expected));
    }
    for value in [
        "page -1",
        "pages 4",
        "page 2147483648",
        "page 1.5",
        "page 3 extra",
        "page 2 !bad",
    ] {
        let html = format!(
            "<style>@page{{margin:30pt;@bottom-center{{content:counter(page)}}}}@page :first{{counter-reset:page 7;counter-reset:{value}}}</style><p>X</p>"
        );
        assert!(inspect(&html, "--strict").is_err());
        let report = inspect(&html, "--compatible").unwrap();
        assert!(texts(&report["pages"][0]).contains(&"7"));
        assert!(!report["diagnostics"].as_array().unwrap().is_empty());
    }
}
