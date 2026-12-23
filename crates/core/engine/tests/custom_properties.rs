use render_core::styles::{Color, ComputedStyle, Dimension, StyledNode};
use render_core::{CompatibilityMode, Engine, RenderInput, RenderOptions};

fn run(
    html: &str,
    mode: CompatibilityMode,
) -> Result<render_core::DebugRenderOutput, render_core::RenderError> {
    Engine::default().render_debug(
        &RenderInput::from_bytes(html.as_bytes()),
        &RenderOptions {
            mode,
            ..Default::default()
        },
    )
}
fn find<'a>(nodes: &'a [StyledNode], wanted: &str) -> Option<&'a ComputedStyle> {
    for node in nodes {
        if let StyledNode::Element {
            id,
            style,
            children,
            ..
        } = node
        {
            if id.as_deref() == Some(wanted) {
                return Some(style);
            }
            if let Some(style) = find(children, wanted) {
                return Some(style);
            }
        }
    }
    None
}
#[test]
fn root_cascade_inheritance_fallback_and_case() {
    let html = r#"<html><style>html { --size: 13pt; --Color:red; --w:20pt } body {--w:30pt ! IMPORTANT} #p { --w:50pt; color:var(--Color); font-size:var(--size); width:var(--w); margin-left:var(--missing, var(--x, 7pt)) }</style><body><p id="p" style="--w:40pt">Text</p></body></html>"#;
    let out = run(html, CompatibilityMode::Strict).unwrap();
    let p = find(&out.artifacts.styled.nodes, "p").unwrap();
    assert_eq!(p.font_size_pt, 13.0);
    assert_eq!(p.width, Dimension::Pt(40.0));
    assert_eq!(p.margin_left_pt, 7.0);
    assert_eq!(
        p.color,
        Color {
            r: 1.0,
            g: 0.0,
            b: 0.0
        }
    );
}
#[test]
fn cycle_and_invalid_winners_reset_not_previous_declarations() {
    let html = r#"<body style="color:blue;font-size:17pt"><p id="p" style="--a:var(--b);--b:var(--a,red);color:red;color:var(--a);width:50pt;width:var(--bad);font-size:30pt;font-size:var(--absent);margin-left:10pt;margin-left:var(--absent)">Text</p></body>"#;
    let out = run(html, CompatibilityMode::Strict).unwrap();
    let p = find(&out.artifacts.styled.nodes, "p").unwrap();
    assert_eq!(
        p.color,
        Color {
            r: 0.0,
            g: 0.0,
            b: 1.0
        }
    );
    assert_eq!(p.font_size_pt, 17.0);
    assert_eq!(p.width, Dimension::Auto);
    assert_eq!(p.margin_left_pt, 0.0);
}
#[test]
fn unsupported_consumers_and_page_variables_fail_closed() {
    for css in [
        "body {direction:var(--d)}",
        "@page {margin:var(--m)}",
        "@page {@top-left {content:var(--x)}}",
        "html body {--x:red}",
    ] {
        let html = format!("<html><style>{css}</style><body><p>Text</p></body></html>");
        let err = run(&html, CompatibilityMode::Strict).unwrap_err();
        assert!(
            err.diagnostics
                .iter()
                .any(|d| d.code == "unsupported-css-variable"),
            "{css}: {err:?}"
        );
        let compatible = run(&html, CompatibilityMode::Compatible).unwrap();
        assert!(
            compatible
                .diagnostics
                .iter()
                .any(|d| d.code == "unsupported-css-variable"),
            "{css}"
        );
    }
}

#[test]
fn important_specificity_and_frozen_inherited_values() {
    let html = r#"<html><style>html{--n:10pt;--f:var(--n)} p{--n:20pt ! IMPORTANT;width:var(--f);font-size:var(--n)} #p{--n:30pt} </style><body><p id="p" style="--n:40pt">Text</p></body></html>"#;
    let out = run(html, CompatibilityMode::Strict).unwrap();
    let p = find(&out.artifacts.styled.nodes, "p").unwrap();
    assert_eq!(p.width, Dimension::Pt(10.0));
    assert_eq!(p.font_size_pt, 20.0);
}

#[test]
fn quoted_page_content_does_not_create_variable_diagnostic() {
    let html =
        r#"<style>@page { @top-left { content:"normal;--x: var(example)" } }</style><p>Text</p>"#;
    let out = run(html, CompatibilityMode::Compatible).unwrap();
    assert!(
        out.diagnostics
            .iter()
            .all(|d| d.code != "unsupported-css-variable")
    );
}

#[test]
fn unresolved_color_inherits_and_unresolved_width_is_initial_in_both_modes() {
    let html = r#"<body style="color:blue"><p id="p" style="color:red;width:30pt;color:var(--missing);width:var(--missing)">Text</p></body>"#;
    for mode in [CompatibilityMode::Strict, CompatibilityMode::Compatible] {
        let out = run(html, mode).unwrap();
        let p = find(&out.artifacts.styled.nodes, "p").unwrap();
        assert_eq!(
            p.color,
            Color {
                r: 0.0,
                g: 0.0,
                b: 1.0
            }
        );
        assert_eq!(p.width, Dimension::Auto);
    }
}

#[test]
fn root_pseudo_specificity_and_inherited_values() {
    let html = r#"<html><style>
      :root { --ink: red; --size: 14pt; color: var(--ink); font-size: var(--size) }
      html { color: blue; font-size: 19pt }
      html:root { --ink: blue }
    </style><body><p id="p">Text</p></body></html>"#;
    let out = run(html, CompatibilityMode::Strict).unwrap();
    let p = find(&out.artifacts.styled.nodes, "p").unwrap();
    assert_eq!(
        p.color,
        Color {
            r: 0.0,
            g: 0.0,
            b: 1.0
        }
    );
    assert_eq!(p.font_size_pt, 14.0);
}

#[test]
fn root_inline_important_and_scope_do_not_style_descendants_directly() {
    let html = r#"<html style="--ink:blue ! IMPORTANT; color:var(--ink) ! important; font-size:15pt !IMPORTANT"><style>
      html:root { --ink:red !important; color:red !important; font-size:18pt !important }
      p:root { color:red }
    </style><body><p id="p">Text</p><p id="override" style="color:red">Text</p></body></html>"#;
    let out = run(html, CompatibilityMode::Strict).unwrap();
    let p = find(&out.artifacts.styled.nodes, "p").unwrap();
    let other = find(&out.artifacts.styled.nodes, "override").unwrap();
    assert_eq!(
        p.color,
        Color {
            r: 0.0,
            g: 0.0,
            b: 1.0
        }
    );
    assert_eq!(p.font_size_pt, 15.0);
    assert_eq!(
        other.color,
        Color {
            r: 1.0,
            g: 0.0,
            b: 0.0
        }
    );
}

#[test]
fn root_cycles_and_invalid_winners_inherit_initial_values() {
    let html = r#"<html style="--a:var(--b);--b:var(--a,blue);color:red;color:var(--a);font-size:20pt;font-size:var(--missing)"><body><p id="p">Text</p></body></html>"#;
    for mode in [CompatibilityMode::Strict, CompatibilityMode::Compatible] {
        let out = run(html, mode).unwrap();
        let p = find(&out.artifacts.styled.nodes, "p").unwrap();
        assert_eq!(
            p.color,
            Color {
                r: 0.0,
                g: 0.0,
                b: 0.0
            }
        );
        assert_eq!(
            p.font_size_pt,
            RenderOptions::default().page.default_font_size_pt
        );
    }
}

#[test]
fn root_geometry_with_variables_is_diagnosed() {
    for css in [
        "html {width:var(--w, 100pt)}",
        ":root {margin-left:var(--m, 10pt)}",
    ] {
        let html = format!("<html><style>{css}</style><body><p>Text</p></body></html>");
        let err = run(&html, CompatibilityMode::Strict).unwrap_err();
        assert!(
            err.diagnostics
                .iter()
                .any(|d| d.code == "unsupported-css-variable"),
            "{css}: {err:?}"
        );
        let out = run(&html, CompatibilityMode::Compatible).unwrap();
        assert!(
            out.diagnostics
                .iter()
                .any(|d| d.code == "unsupported-css-variable"),
            "{css}"
        );
    }
}

#[test]
fn root_descendant_and_invalid_pseudo_syntax_are_diagnosed() {
    for selector in [":root p", "html:root > p", ":root(foo)", ":rootly"] {
        let html = format!(
            "<html><style>{selector} {{ color: red }}</style><body><p>Text</p></body></html>"
        );
        let err = run(&html, CompatibilityMode::Strict).unwrap_err();
        assert!(
            err.diagnostics
                .iter()
                .any(|d| d.code == "unsupported-css-selector"),
            "{selector}: {err:?}"
        );
        let out = run(&html, CompatibilityMode::Compatible).unwrap();
        assert!(
            out.diagnostics
                .iter()
                .any(|d| d.code == "unsupported-css-selector"),
            "{selector}"
        );
    }
}

#[test]
fn rem_font_size_reports_unsupported_in_both_modes() {
    for css in [
        ":root{font-size:20pt} body{font-size:10pt} p{font-size:1rem}",
        "html{font-size:1rem}",
        "body{--s:1rem} p{font-size:var(--s)}",
        "p{font-size:var(--missing, 1rem)}",
    ] {
        let html = format!("<html><style>{css}</style><body><p>Example</p></body></html>");
        let strict = run(&html, CompatibilityMode::Strict).unwrap_err();
        assert!(
            strict
                .diagnostics
                .iter()
                .any(|d| d.message.contains("rem font-size")),
            "{css}"
        );
        let compat = run(&html, CompatibilityMode::Compatible).unwrap();
        assert!(
            compat
                .diagnostics
                .iter()
                .any(|d| d.message.contains("rem font-size")),
            "{css}"
        );
    }
}

#[test]
fn rem_diagnostics_follow_font_size_cascade() {
    for (css, expected) in [
        ("p{font-size:1rem;font-size:12pt}", 12.0),
        ("p{--x:1rem;font-size:var(--x);font-size:12pt}", 12.0),
        ("p{font-size:1rem} #p{font-size:12pt}", 12.0),
        ("p{font-size:1rem;font-size:12pt !important}", 12.0),
        ("p{font-size:1rem;font:12pt serif}", 12.0),
    ] {
        let html = format!("<style>{css}</style><p id=p>Text</p>");
        for mode in [CompatibilityMode::Strict, CompatibilityMode::Compatible] {
            let output = run(&html, mode).unwrap();
            assert_eq!(
                find(&output.artifacts.styled.nodes, "p")
                    .unwrap()
                    .font_size_pt,
                expected,
                "{css}"
            );
            assert!(
                output
                    .diagnostics
                    .iter()
                    .all(|d| !d.message.contains("rem font-size")),
                "{css}"
            );
        }
    }
    for css in [
        "p{font-size:12pt;font-size:1rem}",
        "p{--x:1rem;font-size:12pt;font-size:var(--x)}",
        "p{font-size:1rem !important;font-size:12pt}",
        "#p{font-size:1rem} p{font-size:12pt}",
        "p{font:12pt serif;font-size:1rem}",
    ] {
        let html = format!("<style>{css}</style><p id=p>Text</p>");
        assert!(
            run(&html, CompatibilityMode::Strict)
                .unwrap_err()
                .diagnostics
                .iter()
                .any(|d| d.message.contains("rem font-size")),
            "{css}"
        );
        let output = run(&html, CompatibilityMode::Compatible).unwrap();
        assert!(
            output
                .diagnostics
                .iter()
                .any(|d| d.message.contains("rem font-size")),
            "{css}"
        );
        assert_eq!(
            find(&output.artifacts.styled.nodes, "p")
                .unwrap()
                .font_size_pt,
            RenderOptions::default().page.default_font_size_pt,
            "{css}"
        );
    }
}
