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

const PAGE: &str = "@page { size:200pt 100pt; margin:20pt } @page :left { margin-left:30pt; margin-right:10pt } @page :right { margin-left:10pt; margin-right:30pt }";

fn x(element: &Value) -> f64 {
    element["bbox_pt"][0].as_f64().unwrap()
}

#[test]
fn forced_pages_use_right_left_right_margins_and_keep_links() {
    let html = format!(
        "<style>{PAGE} p {{ margin:0; line-height:20pt }} .next {{ break-before:page }}</style><p><a href='https://example.com'>One</a></p><p class='next'><a href='https://example.com'>Two</a></p><p class='next'>Three</p>"
    );
    let output = inspect(&html, "--strict").unwrap();
    assert_eq!(output["page_count"], 3);
    for (page, (label, expected)) in
        output["pages"]
            .as_array()
            .unwrap()
            .iter()
            .zip([("One", 10.), ("Two", 30.), ("Three", 10.)])
    {
        let elements = page["elements"].as_array().unwrap();
        let text = elements.iter().find(|e| e["text"] == label).unwrap();
        assert!((x(text) - expected).abs() < 0.001, "{text}");
        if label != "Three" {
            let link = elements.iter().find(|e| e["kind"] == "link").unwrap();
            assert!((x(link) - expected).abs() < 0.001, "{link}");
        }
    }
}

#[test]
fn natural_fragments_and_relative_offsets_follow_page_side() {
    let render = |position: &str| {
        let html = format!(
            "<style>{PAGE} div {{ margin:0; line-height:20pt; position:{position}; left:5pt; top:3pt }}</style><div id='start'><a href='https://example.com'>Link</a><br>{}</div>",
            "Item<br>".repeat(8)
        );
        inspect(&html, "--strict").unwrap()
    };
    let control = render("static");
    let shifted = render("relative");
    assert!(control["page_count"].as_u64().unwrap() >= 3);
    assert_eq!(control["page_count"], shifted["page_count"]);
    assert_eq!(
        shifted["destinations"][0]["y_top_pt"].as_f64().unwrap(),
        control["destinations"][0]["y_top_pt"].as_f64().unwrap() + 3.
    );
    let mut item_count = 0;
    for (i, (a, b)) in control["pages"]
        .as_array()
        .unwrap()
        .iter()
        .zip(shifted["pages"].as_array().unwrap())
        .enumerate()
    {
        let left = if i % 2 == 0 { 10. } else { 30. };
        let original = a["elements"].as_array().unwrap();
        let moved = b["elements"].as_array().unwrap();
        assert_eq!(original.len(), moved.len());
        for (a, b) in original.iter().zip(moved) {
            assert_eq!(a["kind"], b["kind"]);
            assert_eq!(a["text"], b["text"]);
            assert!((x(a) - left).abs() < 0.001, "page {}: {a}", i + 1);
            assert!((x(b) - x(a) - 5.).abs() < 0.001);
            assert!(
                (b["bbox_pt"][1].as_f64().unwrap() - a["bbox_pt"][1].as_f64().unwrap() - 3.).abs()
                    < 0.001
            );
            item_count += usize::from(a["text"] == "Item");
        }
    }
    assert_eq!(item_count, 8);
}

#[test]
fn unsupported_page_side_declarations_are_reported() {
    for rule in [
        "@page :left { margin-left:31pt; margin-right:10pt }",
        "@page :left { size:100pt 100pt }",
        "@page :left { margin-top:10pt }",
        "@page :right { margin-left:30pt }",
        "@page :right { margin-left:10%;margin-right:30pt }",
        "@page :left { margin-left:-10pt;margin-right:50pt }",
        "@page :left { margin-left:10pt;margin-right:30pt; @top-left { content: 'X' } }",
    ] {
        let html =
            format!("<style>@page {{ size:200pt 100pt; margin:20pt }} {rule}</style><p>Text</p>");
        assert!(inspect(&html, "--strict").is_err(), "{rule}");
        let output = inspect(&html, "--compatible").unwrap();
        assert!(
            !output["diagnostics"].as_array().unwrap().is_empty(),
            "{rule}"
        );
        assert!(
            output["pages"][0]["elements"]
                .as_array()
                .unwrap()
                .iter()
                .any(|e| e["text"] == "Text")
        );
    }
}

#[test]
fn single_side_uses_final_base_and_leaves_other_pages_unchanged() {
    let html = "<style>@page :RIGHT { margin-left:5pt; margin-right:35pt }
        @page { margin:20pt } #second { break-before:page }</style>
        <div>One</div><div id='second'>Two</div>";
    let output = inspect(html, "--strict").unwrap();
    assert_eq!(x(&output["pages"][0]["elements"][0]), 5.);
    assert_eq!(x(&output["pages"][1]["elements"][0]), 20.);
    let invalid = html.replace("35pt", "36pt");
    let fallback = inspect(&invalid, "--compatible").unwrap();
    assert_eq!(x(&fallback["pages"][0]["elements"][0]), 20.);
    assert!(!fallback["diagnostics"].as_array().unwrap().is_empty());
}

#[test]
fn rtl_root_facing_pages_are_diagnosed_and_fall_back() {
    let html = format!(
        "<html dir='rtl'><style>{PAGE} body {{ text-align:left }}</style><body><div>Text</div></body></html>"
    );
    assert!(inspect(&html, "--strict").is_err());
    let result = inspect(&html, "--compatible").unwrap();
    assert!(
        result["diagnostics"]
            .to_string()
            .contains("unsupported-rtl-facing-pages")
    );
    assert_eq!(x(&result["pages"][0]["elements"][0]), 20.);
}

#[test]
fn important_in_facing_rule_is_explicitly_unsupported() {
    let html = "<style>@page { margin:20pt } @page :right { margin-left:10pt !important; margin-right:30pt }</style><div>Text</div>";
    assert!(inspect(html, "--strict").is_err());
    let result = inspect(html, "--compatible").unwrap();
    assert!(result["diagnostics"].to_string().contains("!important"));
    assert_eq!(x(&result["pages"][0]["elements"][0]), 20.);
}

#[test]
fn root_direction_uses_cascade_and_auto_fails_closed() {
    for (attrs, css, blocked) in [
        ("style='direction:rtl'", "", true),
        ("", "html {direction:rtl}", true),
        ("dir='auto'", "", true),
        ("dir='rtl'", "html {direction:ltr}", false),
        (
            "dir='rtl' style='direction:ltr'",
            "html {direction:rtl}",
            false,
        ),
        (
            "style='direction:ltr'",
            "html {direction:rtl !important}",
            true,
        ),
        ("dir='ltr'", "body {direction:rtl}", false),
        (
            "id='root'",
            "#root {direction:rtl} html {direction:ltr}",
            true,
        ),
        ("", "html {direction:ltr} html {direction:rtl}", true),
    ] {
        let html = format!(
            "<html {attrs}><style>{PAGE} {css} body {{text-align:left}}</style><body>שלום</body></html>"
        );
        assert_eq!(
            inspect(&html, "--strict").is_err(),
            blocked,
            "{attrs} {css}"
        );
        let result = inspect(&html, "--compatible").unwrap();
        assert_eq!(
            result["diagnostics"]
                .to_string()
                .contains("unsupported-rtl-facing-pages"),
            blocked,
            "{attrs} {css}"
        );
        assert_eq!(
            x(&result["pages"][0]["elements"][0]),
            if blocked { 20. } else { 10. }
        );
    }
}

#[test]
fn unknown_selector_cannot_silently_choose_page_progression() {
    let html = format!("<style>{PAGE} html:has(body) {{direction:rtl}}</style><body>Text</body>");
    assert!(inspect(&html, "--strict").is_err());
    let result = inspect(&html, "--compatible").unwrap();
    assert!(
        result["diagnostics"]
            .to_string()
            .contains("unsupported-rtl-facing-pages")
    );
    assert_eq!(x(&result["pages"][0]["elements"][0]), 20.);
}

#[test]
fn unresolved_direction_values_keep_base_margins() {
    for (attrs, css) in [
        ("", "html { --d:rtl; direction:var(--d) }"),
        ("style='direction:var(--d)'", "html { --d:rtl }"),
        ("", "html { direction:var(--missing, rtl) }"),
        ("", "html { direction:inherit }"),
    ] {
        let html = format!(
            "<html {attrs}><style>{PAGE} {css} body {{text-align:left}}</style><body>Text</body></html>"
        );
        assert!(inspect(&html, "--strict").is_err(), "{attrs} {css}");
        let result = inspect(&html, "--compatible").unwrap();
        assert!(
            result["diagnostics"]
                .to_string()
                .contains("unsupported-rtl-facing-pages"),
            "{attrs} {css}"
        );
        assert_eq!(x(&result["pages"][0]["elements"][0]), 20.);
    }
    let html = format!("<style>{PAGE} html {{ direction:ltr }}</style><div>Text</div>");
    let result = inspect(&html, "--strict").unwrap();
    assert_eq!(x(&result["pages"][0]["elements"][0]), 10.);
}
