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

#[test]
fn auto_keeps_rtl_base_across_latin_soft_wraps() {
    let out = render_debug_ok(
        r#"
        <style>@page {size: 100pt 100pt; margin: 10pt;}
        p {width: 65pt; margin: 0; line-height: 20pt;}</style>
        <p dir="auto">שלום Hello world Hello world Hello world Hello world Hello world Hello world</p>"#,
    );
    let pages = &out.artifacts.paginated.pages;
    assert!(pages.len() > 1);
    assert!(
        pages
            .iter()
            .flat_map(|page| &page.lines)
            .all(|l| l.line.text_align == TextAlign::Right)
    );
    let lines = &out.artifacts.layout.blocks[0].lines;
    assert!(lines.len() > 1);
    assert!(lines.last().unwrap().runs.iter().all(|r| r.text.is_ascii()));
    assert!(lines.iter().all(|l| l.text_align == TextAlign::Right));
}

#[test]
fn inline_dir_isolates_use_the_block_alignment_and_keep_sibling_order() {
    let out = render_debug_ok(
        r#"<p dir="ltr"><span dir="rtl">אב</span><span dir="rtl">גד</span> Hello</p>"#,
    );
    let line = &out.artifacts.layout.blocks[0].lines[0];
    assert_eq!(line.text_align, TextAlign::Left);
    let visual: String = line
        .runs
        .iter()
        .flat_map(|r| &r.glyphs)
        .map(|g| g.unicode.as_str())
        .collect();
    assert_eq!(visual, "באדג Hello");
}

#[test]
fn rtl_objects_follow_visual_order_and_latin_glyphs_stay_ltr() {
    for object in [
        r#"<span style="display:inline-block;width:12pt;height:10pt">X</span>"#,
        r#"<img src="data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII=">"#,
    ] {
        let out = render_debug_ok(&format!(r#"<p dir="rtl">שלום{object}ABC</p>"#));
        let line = &out.artifacts.layout.blocks[0].lines[0];
        let x = line
            .images
            .first()
            .map(|i| i.x_offset_pt)
            .unwrap_or_else(|| line.inline_boxes[0].x_offset_pt);
        assert_eq!(line.text_align, TextAlign::Right);
        let left = &line.runs[0];
        assert_eq!(
            left.glyphs
                .iter()
                .map(|g| g.unicode.as_str())
                .collect::<String>(),
            "ABC"
        );
        assert!(left.x_offset_pt < x && x < line.runs.last().unwrap().x_offset_pt);
    }
}

#[test]
fn logical_alignment_resolves_against_each_paragraph_direction() {
    let out = render_debug_ok(
        r#"
        <div style="text-align:start">
          <p dir="ltr">Hello שלום</p><p dir="rtl">שלום Hello</p>
        </div>
        <div style="text-align:end">
          <p dir="ltr">Hello שלום</p><p dir="rtl">שלום Hello</p>
          <p dir="auto">שלום Hello</p><p dir="auto">Hello שלום</p>
        </div>"#,
    );
    let aligns: Vec<_> = out
        .artifacts
        .layout
        .blocks
        .iter()
        .filter_map(|b| b.lines.first().map(|line| line.text_align))
        .collect();
    assert_eq!(
        aligns,
        vec![
            TextAlign::Left,
            TextAlign::Right,
            TextAlign::Right,
            TextAlign::Left,
            TextAlign::Left,
            TextAlign::Right
        ]
    );
}

#[test]
fn inherited_logical_alignment_is_preserved_across_pages() {
    let text = std::iter::repeat_n("שלום Hello", 30)
        .collect::<Vec<_>>()
        .join(" ");
    let html = format!(
        r#"<style>@page {{size:100pt 100pt; margin:10pt}}
        p {{width:65pt; margin:0; line-height:20pt}}</style>
        <div style="text-align:end"><p dir="auto">{text}</p></div>"#
    );
    let out = render_debug_ok(&html);
    assert!(out.artifacts.paginated.pages.len() > 1);
    assert!(
        out.artifacts
            .paginated
            .pages
            .iter()
            .flat_map(|p| &p.lines)
            .all(|line| line.line.text_align == TextAlign::Left)
    );
}

#[test]
fn unsupported_modern_css_fails_closed_in_strict_mode() {
    for css in [
        "unicode-bidi: isolate",
        "margin-inline: 1pt",
        "grid-column: span 2",
        "--accent: red",
        "color: var(--accent, red)",
    ] {
        let html = format!("<p style=\"{css}\">text</p>");
        let error = Engine::default()
            .render(
                &RenderInput::from_bytes(html.as_bytes()),
                &RenderOptions::default(),
            )
            .expect_err(css);
        assert!(
            error
                .diagnostics
                .iter()
                .any(|d| d.kind == render_core::DiagnosticKind::Unsupported),
            "{css}: {error:?}"
        );
    }
}

#[test]
fn quoted_var_text_is_not_a_custom_property_function() {
    let out = render_debug_ok(r#"<p style="font-family: 'var(example)', serif">Hello</p>"#);
    assert!(
        out.diagnostics
            .iter()
            .all(|d| d.code != "unsupported-css-variable")
    );
}
