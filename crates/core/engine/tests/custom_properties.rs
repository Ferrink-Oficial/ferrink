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
        "html {color:var(--x, red)}",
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
