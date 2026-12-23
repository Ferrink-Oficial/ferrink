use std::fs;
use std::io::Read;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use flate2::read::ZlibDecoder;
use render_core::draw::DrawOp;
use render_core::svg::{PathSegment, Transform2D, parse_svg_path, parse_transform_list};
use render_core::{
    AuthorizedFileResolver, Engine, ErrorCode, RenderInput, RenderLimits, RenderOptions,
};

fn temp_dir(prefix: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("{prefix}-{}-{nanos}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn inflate_streams(pdf_bytes: &[u8]) -> Vec<String> {
    let marker = b"/Filter /FlateDecode >>\nstream\n";
    let mut out = Vec::new();
    let mut pos = 0usize;
    while let Some(rel) = pdf_bytes[pos..]
        .windows(marker.len())
        .position(|w| w == marker)
    {
        let start = pos + rel + marker.len();
        let end = start
            + pdf_bytes[start..]
                .windows(b"\nendstream".len())
                .position(|w| w == b"\nendstream")
                .unwrap();
        let mut decoder = ZlibDecoder::new(&pdf_bytes[start..end]);
        let mut decoded = Vec::new();
        if decoder.read_to_end(&mut decoded).is_ok()
            && let Ok(text) = String::from_utf8(decoded)
        {
            out.push(text);
        }
        pos = end;
    }
    out
}

#[test]
fn svg_path_and_transform_micro_geometry() {
    // M, L, H, V, C, S, Q, T, A, Z and implicit commands
    let segs = parse_svg_path("M 0 0 L 10 0 H 20 V 10 C 25 10 30 15 30 20 S 25 30 20 30 Q 10 30 10 20 T 0 20 A 10 10 0 010 0 Z").unwrap();
    assert!(matches!(segs.first(), Some(PathSegment::MoveTo(x, y)) if *x == 0.0 && *y == 0.0));
    assert!(matches!(segs.last(), Some(PathSegment::Close)));
    assert!(segs.iter().any(|s| matches!(s, PathSegment::CurveTo(..))));

    let m = parse_transform_list("translate(10, 20) scale(2) rotate(90)");
    let (px, py) = m.apply(1.0, 0.0);
    // rotate(90): (1, 0) -> (0, 1); scale(2) -> (0, 2); translate(10, 20) -> (10, 22)
    assert!((px - 10.0).abs() < 1e-4);
    assert!((py - 22.0).abs() < 1e-4);

    let rot_center = parse_transform_list("rotate(180 5 5)");
    let (rx, ry) = rot_center.apply(10.0, 5.0);
    assert!((rx - 0.0).abs() < 1e-4);
    assert!((ry - 5.0).abs() < 1e-4);

    assert_ne!(Transform2D::IDENTITY, m);
}

#[test]
fn svg_shapes_paths_transforms_clipping_gradients_and_text_render_as_vectors() {
    let engine = Engine::default();
    let html = r##"<!doctype html><html><head><style>
    body { margin: 20pt; }
    svg { border: 1pt solid #233047; }
    </style></head><body>
    <svg width="420" height="200" viewBox="0 0 420 200" xmlns="http://www.w3.org/2000/svg">
      <defs>
        <linearGradient id="lg" x1="0%" y1="0%" x2="100%" y2="0%">
          <stop offset="0%" stop-color="#276d99"/>
          <stop offset="50%" stop-color="#5da0c9"/>
          <stop offset="100%" stop-color="#e6edf6"/>
        </linearGradient>
        <radialGradient id="rg" cx="50%" cy="50%" r="50%">
          <stop offset="0%" stop-color="#ffffff"/>
          <stop offset="100%" stop-color="#233047"/>
        </radialGradient>
        <clipPath id="clip">
          <rect x="10" y="10" width="100" height="60" rx="8" ry="8"/>
        </clipPath>
        <circle id="dot" cx="0" cy="0" r="6" fill="orange"/>
      </defs>
      <rect x="0" y="0" width="420" height="200" fill="url(#lg)" opacity="0.9"/>
      <g clip-path="url(#clip)" transform="translate(5, 5)">
        <circle cx="50" cy="40" r="45" fill="url(#rg)"/>
      </g>
      <ellipse cx="180" cy="50" rx="30" ry="18" fill="none" stroke="#233047" stroke-width="2" stroke-dasharray="4 2"/>
      <line x1="10" y1="100" x2="200" y2="100" stroke="#233047" stroke-linecap="round"/>
      <polyline points="220,30 250,10 280,40" fill="none" stroke="red" stroke-linejoin="round"/>
      <polygon points="300,20 340,20 320,60" fill="teal" fill-rule="evenodd"/>
      <path d="M 10 130 C 40 100 80 160 120 130 A 20 20 0 0 1 160 130" fill="none" stroke="navy" stroke-width="2"/>
      <use href="#dot" x="380" y="40"/>
      <text x="210" y="170" text-anchor="middle" font-family="DejaVu Sans" font-size="14" fill="#111111">Chart <tspan font-weight="bold">Title</tspan></text>
    </svg>
    </body></html>"##;

    let out = engine
        .render_debug(
            &RenderInput::from_bytes(html.as_bytes()),
            &RenderOptions::default(),
        )
        .unwrap();

    // Display list contains vector DrawOps and SVG TextRun ops (with y_flip=true)
    let ops = &out.artifacts.display_list.pages[0].ops;
    assert!(ops.iter().any(|op| matches!(op, DrawOp::ClipPath { .. })));
    assert!(
        ops.iter()
            .any(|op| matches!(op, DrawOp::SetExtGState { .. }))
    );
    assert!(ops.iter().any(|op| matches!(op, DrawOp::DrawPath { .. })));
    assert!(
        ops.iter()
            .any(|op| matches!(op, DrawOp::TextRun { y_flip: true, .. }))
    );

    let pdf_str = String::from_utf8_lossy(out.pdf.as_bytes());
    assert!(pdf_str.contains("/ShadingType 2"));
    assert!(pdf_str.contains("/ShadingType 3"));
    assert!(pdf_str.contains("/FunctionType 3"));
    assert!(pdf_str.contains("/ExtGState"));
    assert!(pdf_str.contains("/ToUnicode"));

    let streams = inflate_streams(out.pdf.as_bytes());
    let content = streams
        .iter()
        .find(|s| s.contains(" sh\n") && s.contains("W n\n"))
        .expect("expected SVG vector operators in page content stream");
    assert!(content.contains(" c\n"));
    assert!(content.contains("1 0 0 -1 "));
}

#[test]
fn svg_external_img_and_data_uri_plus_pagination_keep_together() {
    let dir = temp_dir("render-core-svg-ext");
    let svg_file = dir.join("badge.svg");
    fs::write(
        &svg_file,
        r##"<?xml version="1.0" encoding="UTF-8"?>
        <svg width="200" height="100" viewBox="0 0 200 100" xmlns="http://www.w3.org/2000/svg">
          <rect x="0" y="0" width="200" height="100" fill="#276d99"/>
          <text x="100" y="55" text-anchor="middle" fill="#ffffff" font-size="16">BADGE</text>
        </svg>"##,
    )
    .unwrap();

    let html_path = dir.join("doc.html");
    let sections: String = (1..=8)
        .map(|i| {
            format!(
                r#"<section style="break-inside: avoid;"><h2>Grafico {i}</h2>
                <img src="badge.svg" style="width: 120pt;">
                </section>"#
            )
        })
        .collect();
    let inline_data = r#"<img src="data:image/svg+xml;utf8,%3Csvg%20width%3D%2240%22%20height%3D%2240%22%20viewBox%3D%220%200%2040%2040%22%20xmlns%3D%22http%3A%2F%2Fwww.w3.org%2F2000%2Fsvg%22%3E%3Ccircle%20cx%3D%2220%22%20cy%3D%2220%22%20r%3D%2218%22%20fill%3D%22red%22%2F%3E%3C%2Fsvg%3E">"#;
    fs::write(
        &html_path,
        format!("<!doctype html><html><body>{sections}{inline_data}</body></html>"),
    )
    .unwrap();

    let engine = Engine::default();
    let opts = RenderOptions {
        resolver: Arc::new(AuthorizedFileResolver::with_directory(dir)),
        ..RenderOptions::default()
    };
    let out = engine
        .render_debug(&RenderInput::from_file(&html_path), &opts)
        .unwrap();
    assert!(out.artifacts.paginated.pages.len() >= 2);
}

#[test]
fn svg_negative_cycles_limits_dtd_and_external_refs() {
    let engine = Engine::default();

    // 1. Cyclic <use> reference
    let cyclic = r##"<svg width="50" height="50"><defs><g id="a"><use href="#b"/></g><g id="b"><use href="#a"/></g></defs><use href="#a"/></svg>"##;
    assert_eq!(
        engine
            .render(
                &RenderInput::from_bytes(cyclic.as_bytes()),
                &RenderOptions::default()
            )
            .unwrap_err()
            .code,
        ErrorCode::InvalidInput
    );

    // 2. max_svg_nodes limit
    let small_svg = r#"<svg width="10" height="10"><rect width="5" height="5"/><rect width="5" height="5"/></svg>"#;
    let node_limit = RenderOptions {
        limits: RenderLimits {
            max_svg_nodes: 2,
            ..Default::default()
        },
        ..Default::default()
    };
    assert_eq!(
        engine
            .render(&RenderInput::from_bytes(small_svg.as_bytes()), &node_limit)
            .unwrap_err()
            .code,
        ErrorCode::LimitExceeded
    );

    // 3. DTD/ENTITY forbidden in standalone SVG data URI
    let dtd_svg = r#"<img src="data:image/svg+xml;utf8,%3C!DOCTYPE%20svg%20[%3C!ENTITY%20x%20%22a%22%3E]%3E%3Csvg%20width%3D%2210%22%20height%3D%2210%22/%3E">"#;
    assert_eq!(
        engine
            .render(
                &RenderInput::from_bytes(dtd_svg.as_bytes()),
                &RenderOptions::default()
            )
            .unwrap_err()
            .code,
        ErrorCode::InvalidInput
    );

    // 4. External href inside inline <svg> denied under DenyAllResolver
    let ext_svg = r#"<svg width="20" height="20"><image href="https://example.com/a.png"/></svg>"#;
    assert_eq!(
        engine
            .render(
                &RenderInput::from_bytes(ext_svg.as_bytes()),
                &RenderOptions::default()
            )
            .unwrap_err()
            .code,
        ErrorCode::ResourceDenied
    );

    // 5. <script> inside <svg> rejected in Strict mode
    let script_svg = r#"<svg width="20" height="20"><script>alert(1)</script></svg>"#;
    assert_eq!(
        engine
            .render(
                &RenderInput::from_bytes(script_svg.as_bytes()),
                &RenderOptions::default()
            )
            .unwrap_err()
            .code,
        ErrorCode::UnsupportedFeature
    );

    // 6. Malformed SVG path rejected
    assert!(parse_svg_path("M 10").is_err());
    assert!(parse_svg_path("Q 10 10").is_err());
    assert!(parse_svg_path("10 20").is_err());
}

#[test]
fn svg_shape_opacity_is_scoped_between_siblings() {
    let html = r##"<!doctype html><html><body>
      <svg width="120" height="40" viewBox="0 0 120 40" xmlns="http://www.w3.org/2000/svg">
        <circle cx="20" cy="20" r="10" fill="#ffffff" fill-opacity="0.22"/>
        <rect x="40" y="10" width="20" height="20" fill="#000000"/>
        <text x="70" y="25" font-size="12" fill="#000000">OK</text>
      </svg>
    </body></html>"##;
    let out = Engine::default()
        .render_debug(
            &RenderInput::from_bytes(html.as_bytes()),
            &RenderOptions::default(),
        )
        .unwrap();
    let ops = &out.artifacts.display_list.pages[0].ops;
    let gs_idx = ops
        .iter()
        .position(|op| matches!(op, DrawOp::SetExtGState { .. }))
        .expect("expected SetExtGState for circle fill-opacity");
    assert!(
        matches!(ops.get(gs_idx.saturating_sub(1)), Some(DrawOp::SaveState)),
        "SetExtGState must be preceded by SaveState"
    );
    assert!(
        matches!(ops.get(gs_idx + 1), Some(DrawOp::DrawPath { .. }))
            && matches!(ops.get(gs_idx + 2), Some(DrawOp::RestoreState)),
        "SetExtGState must be restored immediately after the translucent shape"
    );
}

#[test]
fn inline_svg_gets_css_strut_while_block_svg_does_not() {
    let html_for = |display: &str| {
        format!(
            r#"<!doctype html><html><head><style>
            @page {{ size: A4; margin: 0; }}
            body {{ font: 10pt/1.35 "DejaVu Sans", sans-serif; margin: 0; }}
            </style></head><body>
            <div><svg width="100" height="50" style="display: {display};"><rect width="100" height="50" fill="black"/></svg></div>
            <p style="margin: 0;">AFTER</p>
            </body></html>"#
        )
    };
    let line_height_of = |display: &str| {
        let out = Engine::default()
            .render_debug(
                &RenderInput::from_bytes(html_for(display).as_bytes()),
                &RenderOptions::default(),
            )
            .unwrap();
        let page = &out.artifacts.paginated.pages[0];
        page.lines
            .iter()
            .find(|pl| {
                pl.line
                    .runs
                    .iter()
                    .map(|r| r.text.as_str())
                    .collect::<String>()
                    .contains("AFTER")
            })
            .map(|pl| pl.y_top_pt)
            .expect("missing AFTER line fragment")
    };
    let y_inline = line_height_of("inline");
    let y_block = line_height_of("block");
    let delta = y_inline - y_block;
    assert!(
        delta > 2.0 && delta < 5.0,
        "expected inline SVG to add CSS strut descender + half-leading (~3.29pt for DejaVu Sans 10pt/1.35), got inline={y_inline} block={y_block} delta={delta}"
    );
}

#[test]
fn inline_svg_top_and_bottom_do_not_add_baseline_descender() {
    let after = |style: &str| {
        let html = format!(
            r#"<style>@page{{size:200pt 200pt;margin:0}}body{{font:10pt/1.35 "DejaVu Sans";margin:0}}p{{margin:0}}</style><div><svg width="100" height="50" style="{style}"><rect width="100" height="50"/></svg></div><p>After</p>"#
        );
        let out = Engine::default()
            .render_debug(
                &RenderInput::from_bytes(html.as_bytes()),
                &RenderOptions::default(),
            )
            .unwrap();
        out.artifacts.paginated.pages[0]
            .lines
            .iter()
            .find(|line| line.line.runs.iter().any(|run| run.text.contains("After")))
            .unwrap()
            .y_top_pt
    };
    let baseline = after("vertical-align:baseline");
    let top = after("vertical-align:top");
    let bottom = after("vertical-align:bottom");
    let block = after("display:block");
    assert!((top - block).abs() < 0.01, "{top} {block}");
    assert!((bottom - block).abs() < 0.01, "{bottom} {block}");
    assert!(baseline - top > 2.0 && baseline - top < 5.0);
}
