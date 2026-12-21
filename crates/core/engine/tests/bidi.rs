//! Micro and boundary tests for UAX #9 bidi reordering and RTL layout.

use render_core::{Engine, RenderInput, RenderOptions, TextAlign, TextDirection};

fn render_debug_ok(html: &str) -> render_core::DebugRenderOutput {
    let engine = Engine::default();
    engine
        .render_debug(
            &RenderInput::from_bytes(html.as_bytes()),
            &RenderOptions::default(),
        )
        .unwrap_or_else(|err| panic!("expected render success for `{html}`, got: {err:?}"))
}

#[test]
fn arabic_rtl_renders_in_strict_mode_and_right_aligns_by_default() {
    let html = r#"<p dir="rtl" lang="ar">مرحبا بالعالم</p>"#;
    let out = render_debug_ok(html);
    assert!(out.pdf.as_bytes().starts_with(b"%PDF-"));
    assert!(
        out.diagnostics
            .iter()
            .all(|d| d.code != "bidi-rtl-unsupported")
    );

    let first_line = &out.artifacts.layout.blocks[0].lines[0];
    assert_eq!(first_line.text_align, TextAlign::Right);
    assert!(!first_line.runs.is_empty());
    assert!(first_line.width_pt > 0.0);
}

#[test]
fn css_direction_rtl_and_explicit_text_align_override() {
    let html = r#"<p style="direction: rtl">مرحبا</p><p style="direction: rtl; text-align: left">مرحبا</p>"#;
    let out = render_debug_ok(html);
    assert_eq!(
        out.artifacts.layout.blocks[0].lines[0].text_align,
        TextAlign::Right
    );
    assert_eq!(
        out.artifacts.layout.blocks[1].lines[0].text_align,
        TextAlign::Left
    );
}

#[test]
fn dir_auto_resolves_per_paragraph_direction() {
    let html = r#"<p dir="auto">مرحبا بالعالم</p><p dir="auto">Hello world</p>"#;
    let out = render_debug_ok(html);
    assert_eq!(
        out.artifacts.layout.blocks[0].lines[0].text_align,
        TextAlign::Right
    );
    assert_eq!(
        out.artifacts.layout.blocks[1].lines[0].text_align,
        TextAlign::Left
    );
    let body_children = match out.artifacts.styled.nodes.first() {
        Some(render_core::styles::StyledNode::Element { children, .. }) => children,
        other => panic!("expected body element, got {other:?}"),
    };
    assert_eq!(
        body_children
            .iter()
            .filter_map(|n| match n {
                render_core::styles::StyledNode::Element { style, .. } => Some(style.direction),
                _ => None,
            })
            .collect::<Vec<_>>(),
        vec![TextDirection::Auto, TextDirection::Auto]
    );
}

#[test]
fn mixed_ltr_and_rtl_visual_runs_are_reordered() {
    let (level, runs) =
        render_core::bidi::visual_text_runs("Hello مرحبا World", TextDirection::Ltr);
    assert!(level.is_ltr());
    assert!(
        runs.len() >= 3,
        "expected at least 3 bidi runs, got {runs:?}"
    );
    assert!(!runs[0].is_rtl());
    assert!(runs[1].is_rtl());
    assert!(!runs[2].is_rtl());

    let out = render_debug_ok(r#"<p>Hello مرحبا World</p>"#);
    assert!(out.pdf.as_bytes().starts_with(b"%PDF-"));
}

#[test]
fn hebrew_rtl_and_styled_inline_spans_render_cleanly() {
    let html = r#"<p dir="rtl"><b>مرحبا</b> <span>بالعالم</span></p><p dir="rtl">שלום עולם</p>"#;
    let out = render_debug_ok(html);
    assert!(out.pdf.as_bytes().starts_with(b"%PDF-"));
}

#[test]
fn invalid_dir_attribute_fails_closed_in_strict_mode() {
    let engine = Engine::default();
    let err = engine
        .render(
            &RenderInput::from_bytes(br#"<p dir="sideways">text</p>"#),
            &RenderOptions::default(),
        )
        .unwrap_err();
    assert!(err.diagnostics.iter().any(|d| d.code == "bidi-dir-invalid"));
}

#[test]
fn wrapped_multiline_rtl_paragraph_keeps_all_lines() {
    let repeated = std::iter::repeat_n("مرحبا بالعالم", 20)
        .collect::<Vec<_>>()
        .join(" ");
    let html = format!(r#"<div style="width: 140pt"><p dir="rtl">{repeated}</p></div>"#);
    let out = render_debug_ok(&html);
    assert!(
        out.artifacts.layout.blocks[0].lines.len() >= 2,
        "expected wrapped multiline RTL paragraph"
    );
    assert!(
        out.artifacts.layout.blocks[0]
            .lines
            .iter()
            .all(|line| line.text_align == TextAlign::Right && !line.runs.is_empty())
    );
}
