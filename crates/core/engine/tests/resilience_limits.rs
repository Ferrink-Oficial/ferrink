use std::collections::BTreeMap;
use std::sync::Arc;

use render_core::{
    CancelToken, Engine, ErrorCode, MemoryResolver, RenderInput, RenderLimits, RenderOptions,
};

const VALID_PNG_1X1: &[u8] = &[
    0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44, 0x52,
    0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1F, 0x15, 0xC4,
    0x89, 0x00, 0x00, 0x00, 0x0A, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9C, 0x63, 0x00, 0x01, 0x00, 0x00,
    0x05, 0x00, 0x01, 0x0D, 0x0A, 0x2D, 0xB4, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4E, 0x44, 0xAE,
    0x42, 0x60, 0x82,
];

fn bundled_sans_ttf() -> Vec<u8> {
    include_bytes!("../../../../assets/fonts/LiberationSans-Regular.ttf").to_vec()
}

fn assert_limit_exceeded(
    res: Result<render_core::RenderOutput, render_core::RenderError>,
    label: &str,
) {
    let err = res.expect_err(&format!("expected LimitExceeded for {label}"));
    assert_eq!(
        err.code,
        ErrorCode::LimitExceeded,
        "expected LimitExceeded for {label}, got {err:?}"
    );
}

#[test]
fn boundary_max_input_bytes() {
    let engine = Engine::default();
    let html = b"<!doctype html><html><body><p>A</p></body></html>";
    let exact = html.len();

    // Below (limit = exact + 1 -> input is below limit)
    let mut opts = RenderOptions::default();
    opts.limits.max_input_bytes = exact + 1;
    assert!(
        engine
            .render(&RenderInput::from_bytes(html.as_slice()), &opts)
            .is_ok()
    );

    // Exact (limit = exact)
    opts.limits.max_input_bytes = exact;
    assert!(
        engine
            .render(&RenderInput::from_bytes(html.as_slice()), &opts)
            .is_ok()
    );

    // Above (limit = exact - 1)
    opts.limits.max_input_bytes = exact - 1;
    assert_limit_exceeded(
        engine.render(&RenderInput::from_bytes(html.as_slice()), &opts),
        "max_input_bytes",
    );
}

#[test]
fn boundary_max_dom_nodes_and_depth() {
    let engine = Engine::default();
    // Measure exact node count and depth by probing around a small HTML document.
    let html = "<!doctype html><html><head></head><body><div><p>hi</p></div></body></html>";

    let mut exact_nodes = 1usize;
    while exact_nodes < 100 {
        let mut opts = RenderOptions::default();
        opts.limits.max_dom_nodes = exact_nodes;
        if engine.render(&RenderInput::from_bytes(html), &opts).is_ok() {
            break;
        }
        exact_nodes += 1;
    }
    let mut opts = RenderOptions::default();
    opts.limits.max_dom_nodes = exact_nodes + 1;
    assert!(engine.render(&RenderInput::from_bytes(html), &opts).is_ok());
    opts.limits.max_dom_nodes = exact_nodes;
    assert!(engine.render(&RenderInput::from_bytes(html), &opts).is_ok());
    opts.limits.max_dom_nodes = exact_nodes - 1;
    assert_limit_exceeded(
        engine.render(&RenderInput::from_bytes(html), &opts),
        "max_dom_nodes",
    );

    // Depth: html(1) -> body(2) -> div(3) -> p(4) -> text(5)
    let mut exact_depth = 1usize;
    while exact_depth < 30 {
        let mut opts = RenderOptions::default();
        opts.limits.max_dom_depth = exact_depth;
        if engine.render(&RenderInput::from_bytes(html), &opts).is_ok() {
            break;
        }
        exact_depth += 1;
    }
    let mut opts = RenderOptions::default();
    opts.limits.max_dom_depth = exact_depth + 1;
    assert!(engine.render(&RenderInput::from_bytes(html), &opts).is_ok());
    opts.limits.max_dom_depth = exact_depth;
    assert!(engine.render(&RenderInput::from_bytes(html), &opts).is_ok());
    opts.limits.max_dom_depth = exact_depth - 1;
    assert_limit_exceeded(
        engine.render(&RenderInput::from_bytes(html), &opts),
        "max_dom_depth",
    );
}

#[test]
fn boundary_max_css_bytes() {
    let engine = Engine::default();
    let css = "p { color: #112233; }";
    let html = format!(
        "<!doctype html><html><head><style>{css}</style></head><body><p>X</p></body></html>"
    );
    let exact = css.len();

    let mut opts = RenderOptions::default();
    opts.limits.max_css_bytes = exact + 1;
    assert!(
        engine
            .render(&RenderInput::from_bytes(html.as_bytes()), &opts)
            .is_ok()
    );
    opts.limits.max_css_bytes = exact;
    assert!(
        engine
            .render(&RenderInput::from_bytes(html.as_bytes()), &opts)
            .is_ok()
    );
    opts.limits.max_css_bytes = exact - 1;
    assert_limit_exceeded(
        engine.render(&RenderInput::from_bytes(html.as_bytes()), &opts),
        "max_css_bytes",
    );
}

#[test]
fn boundary_max_pages_glyphs_and_pdf_bytes() {
    let engine = Engine::default();
    let two_page_html = r#"<!doctype html><html><body><p>AB</p><div style="break-before: page">CD</div></body></html>"#;

    // max_pages: below (3), exact (2), above (1)
    let mut opts = RenderOptions::default();
    opts.limits.max_pages = 3;
    assert!(
        engine
            .render(&RenderInput::from_bytes(two_page_html), &opts)
            .is_ok()
    );
    opts.limits.max_pages = 2;
    assert!(
        engine
            .render(&RenderInput::from_bytes(two_page_html), &opts)
            .is_ok()
    );
    opts.limits.max_pages = 1;
    assert_limit_exceeded(
        engine.render(&RenderInput::from_bytes(two_page_html), &opts),
        "max_pages",
    );

    // max_glyphs: "Hello" = 5 glyphs
    let glyph_html = "<!doctype html><html><body><p>Hello</p></body></html>";
    let mut opts = RenderOptions::default();
    opts.limits.max_glyphs = 6;
    assert!(
        engine
            .render(&RenderInput::from_bytes(glyph_html), &opts)
            .is_ok()
    );
    opts.limits.max_glyphs = 5;
    assert!(
        engine
            .render(&RenderInput::from_bytes(glyph_html), &opts)
            .is_ok()
    );
    opts.limits.max_glyphs = 4;
    assert_limit_exceeded(
        engine.render(&RenderInput::from_bytes(glyph_html), &opts),
        "max_glyphs",
    );

    // max_pdf_bytes
    let baseline = engine
        .render(
            &RenderInput::from_bytes(glyph_html),
            &RenderOptions::default(),
        )
        .unwrap();
    let exact_pdf = baseline.pdf.as_bytes().len();
    let mut opts = RenderOptions::default();
    opts.limits.max_pdf_bytes = exact_pdf + 1;
    assert!(
        engine
            .render(&RenderInput::from_bytes(glyph_html), &opts)
            .is_ok()
    );
    opts.limits.max_pdf_bytes = exact_pdf;
    assert!(
        engine
            .render(&RenderInput::from_bytes(glyph_html), &opts)
            .is_ok()
    );
    opts.limits.max_pdf_bytes = exact_pdf - 1;
    assert_limit_exceeded(
        engine.render(&RenderInput::from_bytes(glyph_html), &opts),
        "max_pdf_bytes",
    );
}

#[test]
fn boundary_max_resource_bytes_images_pixels_decoded_and_fonts() {
    let engine = Engine::default();

    // 1x1 RGBA PNG = 1 pixel, 4 decoded bytes, VALID_PNG_1X1.len() resource bytes.
    let mut entries = BTreeMap::new();
    entries.insert("a.png".to_string(), VALID_PNG_1X1.to_vec());
    entries.insert("b.png".to_string(), VALID_PNG_1X1.to_vec());
    entries.insert("font.ttf".to_string(), bundled_sans_ttf());
    let resolver = Arc::new(MemoryResolver::new(entries));

    let one_img_html =
        r#"<!doctype html><html><body><img src="a.png" width="10" height="10"/></body></html>"#;

    // max_resource_bytes
    let mut opts = RenderOptions {
        resolver: resolver.clone(),
        tenant_id: Some("limits-res".to_string()),
        ..RenderOptions::default()
    };
    opts.limits.max_resource_bytes = VALID_PNG_1X1.len() + 1;
    assert!(
        engine
            .render(&RenderInput::from_bytes(one_img_html), &opts)
            .is_ok()
    );
    opts.limits.max_resource_bytes = VALID_PNG_1X1.len();
    assert!(
        engine
            .render(&RenderInput::from_bytes(one_img_html), &opts)
            .is_ok()
    );
    opts.limits.max_resource_bytes = VALID_PNG_1X1.len() - 1;
    assert_limit_exceeded(
        engine.render(&RenderInput::from_bytes(one_img_html), &opts),
        "max_resource_bytes",
    );

    // max_image_pixels (1x1 = 1 pixel)
    let mut opts = RenderOptions {
        resolver: resolver.clone(),
        tenant_id: Some("limits-px".to_string()),
        ..RenderOptions::default()
    };
    opts.limits.max_image_pixels = 2;
    assert!(
        engine
            .render(&RenderInput::from_bytes(one_img_html), &opts)
            .is_ok()
    );
    opts.limits.max_image_pixels = 1;
    assert!(
        engine
            .render(&RenderInput::from_bytes(one_img_html), &opts)
            .is_ok()
    );
    opts.limits.max_image_pixels = 0;
    assert_limit_exceeded(
        engine.render(&RenderInput::from_bytes(one_img_html), &opts),
        "max_image_pixels",
    );

    // max_decoded_image_bytes (1x1 RGBA = 4 bytes)
    let mut opts = RenderOptions {
        resolver: resolver.clone(),
        tenant_id: Some("limits-dec".to_string()),
        ..RenderOptions::default()
    };
    opts.limits.max_decoded_image_bytes = 5;
    assert!(
        engine
            .render(&RenderInput::from_bytes(one_img_html), &opts)
            .is_ok()
    );
    opts.limits.max_decoded_image_bytes = 4;
    assert!(
        engine
            .render(&RenderInput::from_bytes(one_img_html), &opts)
            .is_ok()
    );
    opts.limits.max_decoded_image_bytes = 3;
    assert_limit_exceeded(
        engine.render(&RenderInput::from_bytes(one_img_html), &opts),
        "max_decoded_image_bytes",
    );

    // max_images (2 images)
    let two_img_html = r#"<!doctype html><html><body><img src="a.png" width="10" height="10"/><img src="b.png" width="10" height="10"/></body></html>"#;
    let mut opts = RenderOptions {
        resolver: resolver.clone(),
        tenant_id: Some("limits-cnt".to_string()),
        ..RenderOptions::default()
    };
    opts.limits.max_images = 3;
    assert!(
        engine
            .render(&RenderInput::from_bytes(two_img_html), &opts)
            .is_ok()
    );
    opts.limits.max_images = 2;
    assert!(
        engine
            .render(&RenderInput::from_bytes(two_img_html), &opts)
            .is_ok()
    );
    opts.limits.max_images = 1;
    assert_limit_exceeded(
        engine.render(&RenderInput::from_bytes(two_img_html), &opts),
        "max_images",
    );

    // max_fonts (1 @font-face)
    let font_html = r#"<!doctype html><html><head><style>
        @font-face { font-family: 'CustomSans'; src: url('font.ttf'); }
        body { font-family: 'CustomSans'; }
    </style></head><body><p>Font test</p></body></html>"#;
    let mut opts = RenderOptions {
        resolver,
        tenant_id: Some("limits-fonts".to_string()),
        ..RenderOptions::default()
    };
    opts.limits.max_fonts = 2;
    assert!(
        engine
            .render(&RenderInput::from_bytes(font_html), &opts)
            .is_ok()
    );
    opts.limits.max_fonts = 1;
    assert!(
        engine
            .render(&RenderInput::from_bytes(font_html), &opts)
            .is_ok()
    );
    opts.limits.max_fonts = 0;
    assert_limit_exceeded(
        engine.render(&RenderInput::from_bytes(font_html), &opts),
        "max_fonts",
    );
}

#[test]
fn boundary_max_svg_nodes_and_bombs() {
    let engine = Engine::default();
    let svg_html = r#"<!doctype html><html><body><svg width="20" height="20" viewBox="0 0 20 20"><rect x="0" y="0" width="10" height="10"/><circle cx="5" cy="5" r="2"/></svg></body></html>"#;

    // svg root + rect + circle = 3 nodes
    let mut opts = RenderOptions::default();
    opts.limits.max_svg_nodes = 4;
    assert!(
        engine
            .render(&RenderInput::from_bytes(svg_html), &opts)
            .is_ok()
    );
    opts.limits.max_svg_nodes = 3;
    assert!(
        engine
            .render(&RenderInput::from_bytes(svg_html), &opts)
            .is_ok()
    );
    opts.limits.max_svg_nodes = 2;
    assert_limit_exceeded(
        engine.render(&RenderInput::from_bytes(svg_html), &opts),
        "max_svg_nodes",
    );

    // SVG <use> billion-laughs expansion bomb (2^18 = 262,144 expansions > 50,000)
    let mut defs = String::from(r#"<g id="g0"><rect width="1" height="1"/></g>"#);
    for i in 1..=18 {
        defs.push_str(&format!(
            r##"<g id="g{i}"><use href="#g{prev}"/><use href="#g{prev}"/></g>"##,
            prev = i - 1
        ));
    }
    let bomb_svg = format!(
        r##"<!doctype html><html><body><svg width="20" height="20"><defs>{defs}</defs><use href="#g18"/></svg></body></html>"##
    );
    assert_limit_exceeded(
        engine.render(
            &RenderInput::from_bytes(bomb_svg.as_bytes()),
            &RenderOptions::default(),
        ),
        "svg_use_expansion_bomb",
    );

    // PNG decompression bomb: fake IHDR claiming 10000 x 10000 pixels (400MB RGBA)
    let mut ihdr_bomb = vec![
        0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, // PNG sig
        0x00, 0x00, 0x00, 0x0D, // IHDR len
        b'I', b'H', b'D', b'R', // IHDR
        0x00, 0x00, 0x27, 0x10, // width = 10000
        0x00, 0x00, 0x27, 0x10, // height = 10000
        0x08, 0x06, 0x00, 0x00, 0x00, // 8-bit RGBA
        0xba, 0x4e, 0x62, 0x27, // IHDR CRC32
    ];
    ihdr_bomb.extend_from_slice(&[
        0x00, 0x00, 0x00, 0x0A, b'I', b'D', b'A', b'T', 0x78, 0x9C, 0x63, 0x00, 0x01, 0x00, 0x00,
        0x05, 0x00, 0x01, 0x0D, 0x0A, 0x2D, 0xB4,
    ]);
    ihdr_bomb.extend_from_slice(&[
        0x00, 0x00, 0x00, 0x00, b'I', b'E', b'N', b'D', 0xAE, 0x42, 0x60, 0x82,
    ]);
    let mut entries = BTreeMap::new();
    entries.insert("bomb.png".to_string(), ihdr_bomb);
    let bomb_opts = RenderOptions {
        resolver: Arc::new(MemoryResolver::new(entries)),
        limits: RenderLimits {
            max_image_pixels: 1_000_000,
            ..RenderLimits::default()
        },
        ..RenderOptions::default()
    };
    let bomb_html =
        r#"<!doctype html><html><body><img src="bomb.png" width="10" height="10"/></body></html>"#;
    assert_limit_exceeded(
        engine.render(&RenderInput::from_bytes(bomb_html), &bomb_opts),
        "png_decompression_bomb",
    );
}

#[test]
fn cancellation_and_deadline_abort_rendering() {
    let engine = Engine::default();
    let html = "<!doctype html><html><body><p>Hello</p></body></html>";

    let token = CancelToken::new();
    token.cancel();
    let opts = RenderOptions {
        cancel_token: Some(token),
        ..RenderOptions::default()
    };
    let err = engine
        .render(&RenderInput::from_bytes(html), &opts)
        .unwrap_err();
    assert_eq!(err.code, ErrorCode::Cancelled);
    let err = engine
        .inspect_layout(&RenderInput::from_bytes(html), &opts)
        .unwrap_err();
    assert_eq!(err.code, ErrorCode::Cancelled);

    let mut expired_opts = RenderOptions::default();
    expired_opts.limits.deadline_ms = Some(0);
    let err = engine
        .render(&RenderInput::from_bytes(html), &expired_opts)
        .unwrap_err();
    assert_eq!(err.code, ErrorCode::DeadlineExceeded);
    let err = engine
        .inspect_layout(&RenderInput::from_bytes(html), &expired_opts)
        .unwrap_err();
    assert_eq!(err.code, ErrorCode::DeadlineExceeded);
}

#[test]
fn boundary_max_table_cells_and_span_and_jpeg_bombs() {
    let engine = Engine::default();

    // 2 rows x 3 cols = 6 cells
    let table_html = "<!doctype html><html><body><table><tr><td>1</td><td>2</td><td>3</td></tr><tr><td>4</td><td>5</td><td>6</td></tr></table></body></html>";

    let mut opts = RenderOptions::default();
    opts.limits.max_table_cells = 7;
    assert!(
        engine
            .render(&RenderInput::from_bytes(table_html), &opts)
            .is_ok()
    );
    opts.limits.max_table_cells = 6;
    assert!(
        engine
            .render(&RenderInput::from_bytes(table_html), &opts)
            .is_ok()
    );
    opts.limits.max_table_cells = 5;
    assert_limit_exceeded(
        engine.render(&RenderInput::from_bytes(table_html), &opts),
        "max_table_cells",
    );

    // Multiple colspan="1000" cells across rows must fail closed before allocating huge grid.
    let mut bomb_rows = String::new();
    for _ in 0..4 {
        bomb_rows.push_str("<tr>");
        for _ in 0..60 {
            bomb_rows.push_str(r#"<td colspan="1000">x</td>"#);
        }
        bomb_rows.push_str("</tr>");
    }
    let span_bomb = format!("<!doctype html><html><body><table>{bomb_rows}</table></body></html>");
    assert_limit_exceeded(
        engine.render(
            &RenderInput::from_bytes(span_bomb.as_bytes()),
            &RenderOptions::default(),
        ),
        "colspan_grid_bomb",
    );

    // JPEG decompression bomb: SOF0 header claiming 10000 x 10000 pixels.
    let jpeg_bomb = vec![
        0xFF, 0xD8, // SOI
        0xFF, 0xC0, 0x00, 0x0B, 0x08, // SOF0, len=11, precision=8
        0x27, 0x10, // height = 10000
        0x27, 0x10, // width = 10000
        0x01, 0x01, 0x11, 0x00, // 1 component
        0xFF, 0xD9, // EOI
    ];
    let mut entries = BTreeMap::new();
    entries.insert("bomb.jpg".to_string(), jpeg_bomb);
    let mut jpeg_opts = RenderOptions {
        resolver: Arc::new(MemoryResolver::new(entries)),
        ..RenderOptions::default()
    };
    jpeg_opts.limits.max_image_pixels = 1_000_000;
    let jpeg_html =
        r#"<!doctype html><html><body><img src="bomb.jpg" width="10" height="10"/></body></html>"#;
    assert_limit_exceeded(
        engine.render(&RenderInput::from_bytes(jpeg_html), &jpeg_opts),
        "jpeg_decompression_bomb",
    );
}
