use std::fs;
use std::io::Read;
use std::path::PathBuf;

use flate2::read::ZlibDecoder;
use render_core::draw::DrawOp;
use render_core::fragment::LinkTarget;
use render_core::{
    CompatibilityMode, DebugRenderOutput, Engine, ErrorCode, PageOptions, RenderInput,
    RenderOptions,
};

fn render_with(
    html: &str,
    opts: RenderOptions,
) -> Result<DebugRenderOutput, render_core::RenderError> {
    Engine::default().render_debug(&RenderInput::from_bytes(html.as_bytes()), &opts)
}

fn inflate_streams(pdf_bytes: &[u8]) -> Vec<String> {
    let marker = b"/Filter /FlateDecode >>\nstream\n";
    let end_marker = b"\nendstream";
    let mut out = Vec::new();
    let mut i = 0usize;
    while let Some(pos) = pdf_bytes[i..]
        .windows(marker.len())
        .position(|w| w == marker)
    {
        let start = i + pos + marker.len();
        if let Some(end_rel) = pdf_bytes[start..]
            .windows(end_marker.len())
            .position(|w| w == end_marker)
        {
            let compressed = &pdf_bytes[start..start + end_rel];
            let mut dec = ZlibDecoder::new(compressed);
            let mut s = String::new();
            if dec.read_to_string(&mut s).is_ok() {
                out.push(s);
            }
            i = start + end_rel + end_marker.len();
        } else {
            break;
        }
    }
    out
}

#[test]
fn internal_and_external_links_and_destinations() {
    let html = r##"<!doctype html><html><head><style>
        @page { size: 420pt 260pt; margin: 20pt; }
        .p2 { break-before: page; }
    </style></head><body>
      <p><a href="#target-sec">Go to Target</a></p>
      <p><a href="https://example.org/docs">External Site</a> and <a href="mailto:team@example.org">Email Us</a></p>
      <section id="target-sec" class="p2">
        <h2 id="target-heading">Target Heading</h2>
        <p>Arrived cleanly.</p>
      </section>
    </body></html>"##;

    let out =
        render_with(html, RenderOptions::default()).expect("links render under DenyAllResolver");
    assert_eq!(out.artifacts.paginated.pages.len(), 2);
    assert!(
        out.artifacts
            .paginated
            .destinations
            .iter()
            .any(|d| d.id == "target-sec" && d.page_index == 1)
    );
    assert!(
        out.artifacts
            .paginated
            .destinations
            .iter()
            .any(|d| d.id == "target-heading" && d.page_index == 1)
    );
    let links = &out.artifacts.paginated.pages[0].links;
    assert!(
        links
            .iter()
            .any(|l| l.target == LinkTarget::Internal("target-sec".to_string()))
    );
    assert!(
        links
            .iter()
            .any(|l| l.target == LinkTarget::Uri("https://example.org/docs".to_string()))
    );
    assert!(
        links
            .iter()
            .any(|l| l.target == LinkTarget::Uri("mailto:team@example.org".to_string()))
    );

    let pdf_str = String::from_utf8_lossy(out.pdf.as_bytes());
    assert!(pdf_str.contains("/Subtype /Link"));
    assert!(pdf_str.contains("/URI (https://example.org/docs)"));
    assert!(pdf_str.contains("/URI (mailto:team@example.org)"));
    assert!(pdf_str.contains("/Dests "));
    assert!(pdf_str.contains("/Names ["));
    assert!(pdf_str.contains("/XYZ null"));
}

#[test]
fn broken_internal_links_and_disallowed_schemes_fail_strict() {
    let broken_html =
        r##"<!doctype html><html><body><p><a href="#missing">Broken</a></p></body></html>"##;
    let err = render_with(broken_html, RenderOptions::default()).unwrap_err();
    assert_eq!(err.code, ErrorCode::UnsupportedFeature);
    assert!(
        err.diagnostics
            .iter()
            .any(|d| d.code == "broken-internal-link")
    );

    let best = render_with(
        broken_html,
        RenderOptions {
            mode: CompatibilityMode::BestEffort,
            ..Default::default()
        },
    )
    .expect("BestEffort drops broken internal annotation");
    assert!(
        best.diagnostics
            .iter()
            .any(|d| d.code == "broken-internal-link")
    );
    assert!(best.artifacts.paginated.pages[0].links.is_empty());

    let js_html =
        r#"<!doctype html><html><body><p><a href="javascript:alert(1)">XSS</a></p></body></html>"#;
    let js_err = render_with(js_html, RenderOptions::default()).unwrap_err();
    assert_eq!(js_err.code, ErrorCode::ResourceDenied);
    assert!(
        js_err
            .diagnostics
            .iter()
            .any(|d| d.code == "disallowed-link-scheme")
    );

    let js_best = render_with(
        js_html,
        RenderOptions {
            mode: CompatibilityMode::BestEffort,
            ..Default::default()
        },
    )
    .expect("BestEffort ignores disallowed href");
    assert!(js_best.artifacts.paginated.pages[0].links.is_empty());
    assert!(!String::from_utf8_lossy(js_best.pdf.as_bytes()).contains("javascript:"));
}

#[test]
fn hierarchical_pdf_outlines_and_metadata() {
    let html = r#"<!doctype html><html><head>
        <title>HTML Title</title>
        <meta name="author" content="Meta Author" />
        <meta name="subject" content="PDF Engine Navigation" />
        <meta name="keywords" content="html, pdf, outlines, navigation" />
        <style>.p2 { break-before: page; }</style>
    </head><body>
      <h1>Chapter One</h1>
      <h2>Section 1.1</h2>
      <h3>Sub 1.1.1</h3>
      <h2 class="p2">Section 1.2</h2>
    </body></html>"#;

    let out = render_with(html, RenderOptions::default()).expect("outlines and meta succeed");
    assert_eq!(out.artifacts.paginated.bookmarks.len(), 4);
    let pdf_str = String::from_utf8_lossy(out.pdf.as_bytes());
    assert!(pdf_str.contains("/Type /Outlines"));
    assert!(pdf_str.contains("/PageMode /UseOutlines"));
    assert!(pdf_str.contains("/Title (HTML Title)"));
    assert!(pdf_str.contains("/Author (Meta Author)"));
    assert!(pdf_str.contains("/Subject (PDF Engine Navigation)"));
    assert!(pdf_str.contains("/Keywords (html, pdf, outlines, navigation)"));
    assert!(pdf_str.contains("/Title (Chapter One)"));
    assert!(pdf_str.contains("/Title (Sub 1.1.1)"));

    // PageOptions override takes precedence and generate_bookmarks: false disables outlines.
    let custom_opts = RenderOptions {
        page: PageOptions {
            title: Some("Override Title".to_string()),
            author: Some("Override Author".to_string()),
            subject: Some("Override Subject".to_string()),
            keywords: vec!["rust".to_string(), "pdf".to_string()],
            generate_bookmarks: false,
            ..Default::default()
        },
        ..Default::default()
    };
    let custom_out = render_with(html, custom_opts).expect("custom metadata succeeds");
    let custom_pdf = String::from_utf8_lossy(custom_out.pdf.as_bytes());
    assert!(custom_pdf.contains("/Title (Override Title)"));
    assert!(custom_pdf.contains("/Author (Override Author)"));
    assert!(custom_pdf.contains("/Subject (Override Subject)"));
    assert!(custom_pdf.contains("/Keywords (rust, pdf)"));
    assert!(!custom_pdf.contains("/Type /Outlines"));
}

#[test]
fn synthetic_oblique_italic_applies_skew_matrix_when_italic_face_absent() {
    let font_path =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../assets/fonts/DejaVuSans.ttf");
    let font_bytes = fs::read(&font_path).expect("shipped DejaVuSans.ttf present");
    let b64 = encode_base64(&font_bytes);

    let html = format!(
        r#"<!doctype html><html><head><style>
        @font-face {{
            font-family: "RegularOnly";
            font-style: normal;
            font-weight: 400;
            src: url("data:font/ttf;base64,{b64}");
        }}
        body {{ font-family: "RegularOnly", sans-serif; }}
        .oblique {{ font-style: italic; }}
    </style></head><body>
      <p>Normal text</p>
      <p class="oblique">Synthetic italic text</p>
    </body></html>"#
    );

    let out = render_with(&html, RenderOptions::default()).expect("synthetic oblique renders");
    let has_oblique_run = out.artifacts.display_list.pages[0].ops.iter().any(|op| {
        matches!(
            op,
            DrawOp::TextRun {
                synthetic_oblique: true,
                ..
            }
        )
    });
    assert!(has_oblique_run, "expected synthetic_oblique TextRun");

    let streams = inflate_streams(out.pdf.as_bytes());
    assert!(
        streams.iter().any(|s| s.contains("1 0 0.2126 1 ")),
        "expected PDF shear matrix `1 0 0.2126 1 ... Tm` in content stream"
    );
}

#[test]
fn container_table_respects_glyph_limit_and_uri_uses_byte_string() {
    // 1. Table inside a bordered container must still count repeated headers against max_glyphs.
    let rows: String = (0..30)
        .map(|i| format!("<tr><td>Row {i}</td></tr>"))
        .collect();
    let html_table = format!(
        r#"<!doctype html><html><head><style>
        @page {{ size: 220pt 150pt; margin: 12pt; }}
        .box {{ border: 1pt solid #000; padding: 4pt; }}
        thead {{ display: table-header-group; }}
    </style></head><body><div class="box"><table><thead><tr><th>HEADERCELL</th></tr></thead><tbody>{rows}</tbody></table></div></body></html>"#
    );
    let mut opts = RenderOptions::default();
    opts.limits.max_glyphs = 175;
    let err = render_with(&html_table, opts).expect_err("expected glyph budget overflow");
    assert_eq!(err.code, ErrorCode::LimitExceeded);

    // 2. Non-ASCII URI action must be emitted as a PDF byte string (not UTF-16BE <FEFF...>).
    let html_uri = r#"<!doctype html><html><body><p><a href="https://example.org/café">Café</a></p></body></html>"#;
    let out = render_with(html_uri, RenderOptions::default()).unwrap();
    let pdf_str = String::from_utf8_lossy(out.pdf.as_bytes());
    assert!(pdf_str.contains("/URI (https://example.org/caf"));
    assert!(!pdf_str.contains("/URI <FEFF"));
}

fn encode_base64(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b0 = chunk[0];
        let b1 = *chunk.get(1).unwrap_or(&0);
        let b2 = *chunk.get(2).unwrap_or(&0);
        out.push(TABLE[(b0 >> 2) as usize] as char);
        out.push(TABLE[(((b0 & 0x03) << 4) | (b1 >> 4)) as usize] as char);
        out.push(if chunk.len() > 1 {
            TABLE[(((b1 & 0x0F) << 2) | (b2 >> 6)) as usize] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            TABLE[(b2 & 0x3F) as usize] as char
        } else {
            '='
        });
    }
    out
}
