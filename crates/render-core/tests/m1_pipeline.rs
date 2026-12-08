use std::collections::BTreeMap;
use std::io::Read;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use flate2::read::ZlibDecoder;
use render_core::native::{NativeRenderer, render_html};
use render_core::{
    AuthorizedFileResolver, CompatibilityMode, DenyAllResolver, DiagnosticKind, Engine, ErrorCode,
    FontCatalog, FontStyle, FontWeight, InputEncoding, MemoryResolver, Pdf, PdfTimestamp,
    PipelineStage, RenderInput, RenderLimits, RenderOptions, Renderer, ResourceResolver,
    coverage_matrix,
};

fn temp_dir(prefix: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("{prefix}-{}-{nanos}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn inflate_stream(compressed: &[u8]) -> Vec<u8> {
    let mut decoder = ZlibDecoder::new(compressed);
    let mut out = Vec::new();
    decoder.read_to_end(&mut out).unwrap();
    out
}

#[test]
fn pipeline_stage_ordering_and_ir_snapshots() {
    let engine = Engine::default();
    let html = "<!doctype html><html lang=\"pt-BR\"><head><title>Doc</title><style>p { font-size: 12pt; }</style></head><body><p>Olá, mundo!</p></body></html>";
    let out = engine
        .render(
            &RenderInput::from_bytes(html.as_bytes()),
            &RenderOptions::default(),
        )
        .unwrap();

    assert_eq!(out.artifacts.stages_executed, PipelineStage::ALL);
    assert_eq!(out.artifacts.parsed.detected_encoding, InputEncoding::Utf8);
    assert_eq!(out.artifacts.normalized.title.as_deref(), Some("Doc"));
    assert_eq!(out.artifacts.normalized.lang.as_deref(), Some("pt-BR"));
    assert!(!out.artifacts.styled.nodes.is_empty());
    assert_eq!(out.artifacts.layout.blocks.len(), 1);
    assert_eq!(out.artifacts.paginated.pages.len(), 1);
    assert_eq!(out.artifacts.display_list.pages.len(), 1);
    assert!(!out.artifacts.display_list.pages[0].ops.is_empty());
}

#[test]
fn encodings_bytes_vs_file_and_api_equivalence() {
    let engine = Engine::default();
    let html = "<!doctype html><html><head><meta charset=\"utf-8\"><title>Café</title></head><body><p>Ação, coração &amp; São Paulo.</p></body></html>";

    // UTF-8 bytes
    let from_bytes = engine
        .render(
            &RenderInput::from_bytes(html.as_bytes()),
            &RenderOptions::default(),
        )
        .unwrap();

    // UTF-8 with BOM
    let mut bom_utf8 = vec![0xEF, 0xBB, 0xBF];
    bom_utf8.extend_from_slice(html.as_bytes());
    let from_bom = engine
        .render(
            &RenderInput::from_bytes(bom_utf8),
            &RenderOptions::default(),
        )
        .unwrap();
    assert_eq!(from_bytes.pdf.as_bytes(), from_bom.pdf.as_bytes());

    // UTF-16LE with BOM
    let mut utf16le = vec![0xFF, 0xFE];
    for unit in html.encode_utf16() {
        utf16le.extend_from_slice(&unit.to_le_bytes());
    }
    let from_u16le = engine
        .render(&RenderInput::from_bytes(utf16le), &RenderOptions::default())
        .unwrap();
    assert_eq!(from_bytes.pdf.as_bytes(), from_u16le.pdf.as_bytes());

    // UTF-16BE explicit
    let mut utf16be = Vec::new();
    for unit in html.encode_utf16() {
        utf16be.extend_from_slice(&unit.to_be_bytes());
    }
    let from_u16be = engine
        .render(
            &RenderInput::from_bytes(utf16be).with_encoding(InputEncoding::Utf16Be),
            &RenderOptions::default(),
        )
        .unwrap();
    assert_eq!(from_bytes.pdf.as_bytes(), from_u16be.pdf.as_bytes());

    // Windows-1252 explicit
    let (win_bytes, _, had_errors) = encoding_rs::WINDOWS_1252.encode(html);
    assert!(!had_errors);
    let from_win = engine
        .render(
            &RenderInput::from_bytes(win_bytes.into_owned())
                .with_encoding(InputEncoding::Windows1252),
            &RenderOptions::default(),
        )
        .unwrap();
    assert_eq!(from_bytes.pdf.as_bytes(), from_win.pdf.as_bytes());

    // File input + NativeRenderer + render_html equivalence
    let dir = temp_dir("render-core-eq");
    let file_path = dir.join("doc.html");
    std::fs::write(&file_path, html.as_bytes()).unwrap();
    let from_file = engine
        .render(
            &RenderInput::from_file(&file_path),
            &RenderOptions::default(),
        )
        .unwrap();
    let mut nr = NativeRenderer;
    let from_nr = nr.render_pdf(&file_path).unwrap();
    let from_fn = render_html(html).unwrap();

    assert_eq!(from_bytes.pdf.as_bytes(), from_file.pdf.as_bytes());
    assert_eq!(from_bytes.pdf.as_bytes(), from_nr.as_bytes());
    assert_eq!(from_bytes.pdf.as_bytes(), from_fn.as_bytes());

    // Negative encoding & missing file checks
    let bad_utf8 = engine
        .render(
            &RenderInput::from_bytes(vec![0xFF, 0xFE, 0x80]),
            &RenderOptions::default(),
        )
        .unwrap_err();
    assert_eq!(bad_utf8.code, ErrorCode::InvalidEncoding);

    let odd_u16 = engine
        .render(
            &RenderInput::from_bytes(vec![0x00, 0x41, 0x00]).with_encoding(InputEncoding::Utf16Be),
            &RenderOptions::default(),
        )
        .unwrap_err();
    assert_eq!(odd_u16.code, ErrorCode::InvalidEncoding);

    let missing = engine
        .render(
            &RenderInput::from_file(dir.join("missing.html")),
            &RenderOptions::default(),
        )
        .unwrap_err();
    assert_eq!(missing.code, ErrorCode::IoError);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn diagnostics_distinguish_standard_ignored_from_unsupported_and_unapplied() {
    let engine = Engine::default();
    assert!(!coverage_matrix().is_empty());

    // Unknown property & invalid CSS values are ignored by CSS standard and succeed in Strict mode.
    let ignored_html = r#"<!doctype html><html><head><style>
        p {
            unknown-prop: 123px;
            font-weight: banana;
            font-size: -10px;
            text-align: diagonal;
            color: #123456;
        }
    </style></head><body><p>Valid text</p></body></html>"#;
    let out = engine
        .render(
            &RenderInput::from_bytes(ignored_html.as_bytes()),
            &RenderOptions::default(),
        )
        .unwrap();
    assert!(
        out.diagnostics
            .iter()
            .all(|d| d.kind == DiagnosticKind::IgnoredByStandard)
    );
    assert!(
        out.diagnostics
            .iter()
            .any(|d| d.code == "css-unknown-property")
    );
    assert!(
        out.diagnostics
            .iter()
            .any(|d| d.code == "css-invalid-value")
    );

    // Valid unimplemented CSS property in an UNAPPLIED selector must still fail Strict mode with location!
    let unapplied_html = "<style>\n.never-matched {\n  display: flex;\n}\n</style><p>Hi</p>";
    let err = engine
        .render(
            &RenderInput::from_bytes(unapplied_html.as_bytes()),
            &RenderOptions::default(),
        )
        .unwrap_err();
    assert_eq!(err.code, ErrorCode::UnsupportedFeature);
    assert_eq!(err.stage, PipelineStage::Styles);
    assert!(err.location.is_some());
    assert!(err.diagnostics.iter().any(|d| {
        d.kind == DiagnosticKind::Unsupported
            && d.feature == "display"
            && d.location.as_ref().is_some_and(|l| l.line >= 3)
    }));

    // Same HTML succeeds in BestEffort mode while recording the diagnostic.
    let best_effort = RenderOptions {
        mode: CompatibilityMode::BestEffort,
        ..Default::default()
    };
    let ok_best = engine
        .render(
            &RenderInput::from_bytes(unapplied_html.as_bytes()),
            &best_effort,
        )
        .unwrap();
    assert!(ok_best.diagnostics.iter().any(|d| d.feature == "display"));

    // Unknown HTML element, unimplemented table/script, unknown attribute, and RTL Arabic fail Strict mode.
    for (html, expected_feature) in [
        ("<table><tr><td>x</td></tr></table>", "<table>"),
        ("<foobar>x</foobar>", "<foobar>"),
        ("<p data-x=\"1\">x</p>", "<p data-x>"),
        ("<p>مرحبا</p>", "unicode-bidi"),
        ("<p dir=\"rtl\">hello</p>", "dir"),
        ("<p style=\"direction: rtl\">hello</p>", "direction"),
    ] {
        let err = engine
            .render(
                &RenderInput::from_bytes(html.as_bytes()),
                &RenderOptions::default(),
            )
            .unwrap_err();
        assert_eq!(err.code, ErrorCode::UnsupportedFeature, "for {html}");
        assert!(
            err.diagnostics
                .iter()
                .any(|d| d.feature == expected_feature),
            "expected diagnostic for {expected_feature} in {:?}",
            err.diagnostics
        );
    }
}

#[test]
fn typography_metrics_kerning_ligatures_combining_and_fallback() {
    let engine = Engine::default();

    // Wide 'W' wraps into multiple lines while narrow 'i' of the same count fits on 1 line.
    let wide = format!("<p>{}</p>", "W".repeat(100));
    let narrow = format!("<p>{}</p>", "i".repeat(100));
    let wide_out = engine
        .render(
            &RenderInput::from_bytes(wide.as_bytes()),
            &RenderOptions::default(),
        )
        .unwrap();
    let narrow_out = engine
        .render(
            &RenderInput::from_bytes(narrow.as_bytes()),
            &RenderOptions::default(),
        )
        .unwrap();
    assert!(wide_out.artifacts.layout.blocks[0].lines.len() > 1);
    assert_eq!(narrow_out.artifacts.layout.blocks[0].lines.len(), 1);
    // Verify oversized word breaks without losing or duplicating any character.
    let recovered: String = wide_out.artifacts.layout.blocks[0]
        .lines
        .iter()
        .flat_map(|l| l.runs.iter())
        .flat_map(|r| r.glyphs.iter())
        .map(|g| g.unicode.as_str())
        .collect();
    assert_eq!(recovered, "W".repeat(100));

    // Kerning check: "AV" vs "A" + "V" in DejaVu Sans
    let av_out = engine
        .render(
            &RenderInput::from_bytes(
                b"<p style='font-family: \"DejaVu Sans\"; font-size: 20pt'>AV To Va</p>",
            ),
            &RenderOptions::default(),
        )
        .unwrap();
    let run = &av_out.artifacts.layout.blocks[0].lines[0].runs[0];
    let face = engine.fonts().get(run.font_id).unwrap().ttf_face().unwrap();
    let unkerned_sum: f32 = run
        .glyphs
        .iter()
        .map(|g| {
            f32::from(
                face.glyph_hor_advance(ttf_parser::GlyphId(g.glyph_id))
                    .unwrap(),
            ) * 20.0
                / f32::from(face.units_per_em())
        })
        .sum();
    assert!(
        run.width_pt < unkerned_sum - 0.5,
        "expected negative kerning on 'AV To Va': shaped={} vs unkerned={}",
        run.width_pt,
        unkerned_sum
    );

    // Ligatures check: "fi" in DejaVu Sans collapses into 1 glyph whose ToUnicode string is "fi"
    let lig_out = engine
        .render(
            &RenderInput::from_bytes(b"<p style='font-family: \"DejaVu Sans\"'>fi</p>"),
            &RenderOptions::default(),
        )
        .unwrap();
    let lig_glyphs = &lig_out.artifacts.layout.blocks[0].lines[0].runs[0].glyphs;
    assert_eq!(lig_glyphs.len(), 1);
    assert_eq!(lig_glyphs[0].unicode, "fi");

    // NFC vs NFD combining marks: "café" vs "cafe\u{0301}", plus uncomposed "q\u{0301}"
    let nfc_out = engine
        .render(
            &RenderInput::from_bytes("<p>café</p>".as_bytes()),
            &RenderOptions::default(),
        )
        .unwrap();
    let nfd_out = engine
        .render(
            &RenderInput::from_bytes("<p>cafe\u{0301}</p>".as_bytes()),
            &RenderOptions::default(),
        )
        .unwrap();
    assert_eq!(nfc_out.pdf.as_bytes(), nfd_out.pdf.as_bytes());

    let uncomposed = engine
        .render(
            &RenderInput::from_bytes("<p>q\u{0301}</p>".as_bytes()),
            &RenderOptions::default(),
        )
        .unwrap();
    assert!(
        !uncomposed.artifacts.layout.blocks[0].lines[0]
            .runs
            .is_empty()
    );

    // Font selection: Liberation Sans Italic vs DejaVu Sans Mono
    let styled_out = engine
        .render(
            &RenderInput::from_bytes(b"<p><strong>B</strong> <em>I</em> <code>M</code></p>"),
            &RenderOptions::default(),
        )
        .unwrap();
    let runs = &styled_out.artifacts.layout.blocks[0].lines[0].runs;
    let families_used: Vec<_> = runs
        .iter()
        .map(|r| {
            let f = engine.fonts().get(r.font_id).unwrap();
            (f.family.as_str(), f.weight, f.style)
        })
        .collect();
    assert!(families_used.iter().any(|(_, w, _)| *w == FontWeight::BOLD));
    assert!(
        families_used
            .iter()
            .any(|(_, _, s)| *s == FontStyle::Italic)
    );
    assert!(families_used.iter().any(|(fam, _, _)| fam.contains("Mono")));

    // Missing glyph check with empty FontCatalog
    let empty_engine = Engine::new(FontCatalog::empty());
    let missing_err = empty_engine
        .render(
            &RenderInput::from_bytes(b"<p>Hello</p>"),
            &RenderOptions::default(),
        )
        .unwrap_err();
    assert_eq!(missing_err.code, ErrorCode::MissingGlyph);

    // Missing glyph check with single-font catalog (DejaVu Sans Mono lacks rare CJK char U+4E2D? Let's test Linear B / emoji U+1F600!)
    let mono_only = FontCatalog::empty()
        .with_font_bytes(
            include_bytes!("../../../assets/fonts/DejaVuSansMono.ttf").to_vec(),
            "DejaVu Sans Mono",
            Some("monospace".to_string()),
            FontWeight::NORMAL,
            FontStyle::Normal,
            "DejaVu",
        )
        .unwrap();
    let mono_engine = Engine::new(mono_only);
    let emoji_err = mono_engine
        .render(
            &RenderInput::from_bytes("<p>\u{1F600}</p>".as_bytes()),
            &RenderOptions::default(),
        )
        .unwrap_err();
    assert_eq!(emoji_err.code, ErrorCode::MissingGlyph);
}

#[test]
fn base_pdf_structure_xref_streams_escaping_and_empty_document() {
    let engine = Engine::default();

    // Empty document produces valid 1-page PDF
    let empty_out = engine
        .render(&RenderInput::from_bytes(b""), &RenderOptions::default())
        .unwrap();
    assert_eq!(empty_out.artifacts.paginated.pages.len(), 1);
    let empty_bytes = empty_out.pdf.as_bytes();
    assert!(empty_bytes.starts_with(b"%PDF-1.7\n"));

    // Multi-page + escaping + compressed streams + valid xref offsets
    let body = format!(
        "<!doctype html><html><head><title>Test (1) \\ Title Ação</title></head><body><p>{}</p></body></html>",
        "ação (teste) \\ bloco ".repeat(900)
    );
    let out = engine
        .render(
            &RenderInput::from_bytes(body.as_bytes()),
            &RenderOptions::default(),
        )
        .unwrap();
    let bytes = out.pdf.as_bytes();
    assert!(out.artifacts.paginated.pages.len() >= 2);

    // Verify startxref and every n-entry offset points exactly to "<id> 0 obj"
    let startxref_marker = b"startxref\n";
    let startxref_pos = bytes
        .windows(startxref_marker.len())
        .rposition(|w| w == startxref_marker)
        .unwrap();
    let after = std::str::from_utf8(&bytes[startxref_pos + startxref_marker.len()..]).unwrap();
    let xref_offset: usize = after.lines().next().unwrap().trim().parse().unwrap();
    assert!(bytes[xref_offset..].starts_with(b"xref\n"));

    let xref_section = std::str::from_utf8(&bytes[xref_offset..startxref_pos]).unwrap();
    let mut obj_num = 0usize;
    for line in xref_section.lines().skip(2) {
        if line.starts_with("trailer") {
            break;
        }
        if line.ends_with(" f ") {
            obj_num += 1;
            continue;
        }
        let off: usize = line[..10].parse().unwrap();
        let expected_header = format!("{obj_num} 0 obj\n");
        assert!(
            bytes[off..].starts_with(expected_header.as_bytes()),
            "xref offset {off} for object {obj_num} did not match"
        );
        obj_num += 1;
    }

    // Verify at least one FlateDecode stream decompresses cleanly and contains BT/ET
    let marker = b"/Filter /FlateDecode >>\nstream\n";
    let mut decompressed_any_bt = false;
    let mut search_pos = 0usize;
    while let Some(rel) = bytes[search_pos..]
        .windows(marker.len())
        .position(|w| w == marker)
    {
        let stream_start = search_pos + rel + marker.len();
        let stream_end = stream_start
            + bytes[stream_start..]
                .windows(b"\nendstream".len())
                .position(|w| w == b"\nendstream")
                .unwrap();
        let inflated = inflate_stream(&bytes[stream_start..stream_end]);
        if inflated.windows(2).any(|w| w == b"BT") {
            decompressed_any_bt = true;
        }
        search_pos = stream_end;
    }
    assert!(decompressed_any_bt);

    // Truncated / corrupted PDFs rejected
    assert!(Pdf::from_bytes(bytes[..bytes.len() / 2].to_vec()).is_err());
    assert!(Pdf::from_bytes(b"not a pdf%%EOF".to_vec()).is_err());
}

#[test]
fn security_limits_resolvers_determinism_and_job_isolation() {
    let engine = Engine::default();

    // Default DenyAllResolver blocks external resources
    for html in [
        "<img src=\"/etc/passwd\">",
        "<link href=\"https://example.com/a.css\">",
        "<style>@import url(\"https://example.com/a.css\");</style>",
    ] {
        let err = engine
            .render(
                &RenderInput::from_bytes(html.as_bytes()),
                &RenderOptions::default(),
            )
            .unwrap_err();
        assert_eq!(err.code, ErrorCode::ResourceDenied, "for {html}");
    }

    // AuthorizedFileResolver allows only explicitly whitelisted canonical files and blocks traversal
    let dir = temp_dir("render-core-auth");
    let allowed_file = dir.join("allowed.css");
    let secret_file = dir.join("secret.css");
    std::fs::write(&allowed_file, b"p { color: red; }").unwrap();
    std::fs::write(&secret_file, b"p { color: blue; }").unwrap();

    let resolver = AuthorizedFileResolver::new(Some(dir.clone()), vec![allowed_file.clone()]);
    assert!(resolver.resolve("allowed.css", 1024).is_ok());
    assert!(resolver.resolve("secret.css", 1024).is_err());
    assert!(resolver.resolve("../secret.css", 1024).is_err());
    assert!(resolver.resolve("https://example.com/x.css", 1024).is_err());

    let mem_resolver =
        MemoryResolver::new(BTreeMap::from([("res.txt".to_string(), b"hello".to_vec())]));
    assert_eq!(mem_resolver.resolve("res.txt", 10).unwrap(), b"hello");
    assert!(mem_resolver.resolve("res.txt", 2).is_err());
    let _ = DenyAllResolver.resolve("x", 10).unwrap_err();

    // Limits enforcement
    let tiny_input_opts = RenderOptions {
        limits: RenderLimits {
            max_input_bytes: 10,
            ..Default::default()
        },
        ..Default::default()
    };
    assert_eq!(
        engine
            .render(
                &RenderInput::from_bytes(b"<p>longer than 10 bytes</p>"),
                &tiny_input_opts
            )
            .unwrap_err()
            .code,
        ErrorCode::LimitExceeded
    );

    let tiny_nodes_opts = RenderOptions {
        limits: RenderLimits {
            max_dom_nodes: 4,
            ..Default::default()
        },
        ..Default::default()
    };
    assert_eq!(
        engine
            .render(
                &RenderInput::from_bytes(b"<p>1</p><p>2</p><p>3</p>"),
                &tiny_nodes_opts
            )
            .unwrap_err()
            .code,
        ErrorCode::LimitExceeded
    );

    let tiny_pages_opts = RenderOptions {
        limits: RenderLimits {
            max_pages: 1,
            ..Default::default()
        },
        ..Default::default()
    };
    let two_pages_html = format!("<p>{}</p>", "word ".repeat(1500));
    assert_eq!(
        engine
            .render(
                &RenderInput::from_bytes(two_pages_html.as_bytes()),
                &tiny_pages_opts
            )
            .unwrap_err()
            .code,
        ErrorCode::LimitExceeded
    );

    // Determinism and cross-job isolation
    let opts = RenderOptions {
        clock: PdfTimestamp {
            year: 2026,
            month: 12,
            day: 8,
            hour: 12,
            minute: 30,
            second: 0,
        },
        resolver: Arc::new(DenyAllResolver),
        ..Default::default()
    };
    let doc_a = "<html lang=\"pt-BR\"><head><title>Job A</title></head><body><p>Primeiro documento seguro.</p></body></html>";
    let doc_b = "<html lang=\"es\"><head><title>Secret Job B</title></head><body><p style='font-family: \"DejaVu Serif\"'>CONFIDENTIAL_B_TOKEN</p></body></html>";

    let out_a1 = engine
        .render(&RenderInput::from_bytes(doc_a.as_bytes()), &opts)
        .unwrap();
    let out_b = engine
        .render(&RenderInput::from_bytes(doc_b.as_bytes()), &opts)
        .unwrap();
    let out_a2 = engine
        .render(&RenderInput::from_bytes(doc_a.as_bytes()), &opts)
        .unwrap();

    assert_eq!(out_a1.pdf.as_bytes(), out_a2.pdf.as_bytes());
    assert_ne!(out_a1.pdf.as_bytes(), out_b.pdf.as_bytes());
    assert!(
        !out_a2
            .pdf
            .as_bytes()
            .windows(b"CONFIDENTIAL_B_TOKEN".len())
            .any(|w| w == b"CONFIDENTIAL_B_TOKEN")
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn whitespace_alignment_units_control_chars_and_remaining_limits() {
    use render_core::draw::DrawOp;

    let engine = Engine::default();

    // white-space: pre vs normal, text-align: left/center/right, font-size units, line-height
    let html = r#"<!doctype html><html><head><style>
        .left { text-align: left; font-size: 12pt; }
        .center { text-align: center; font-size: 16px; line-height: 1.5; }
        .right { text-align: right; font-size: 1.2em; }
        .nowrap { white-space: nowrap; }
        .pre { white-space: pre; }
    </style></head><body>
        <p class="left">Alpha</p>
        <p class="center">Alpha</p>
        <p class="right">Alpha</p>
        <p class="nowrap">one two three four five six seven eight nine ten eleven twelve thirteen fourteen fifteen sixteen</p>
        <p class="pre">  indented
next line</p>
    </body></html>"#;
    let out = engine
        .render(
            &RenderInput::from_bytes(html.as_bytes()),
            &RenderOptions::default(),
        )
        .unwrap();
    let ops = &out.artifacts.display_list.pages[0].ops;
    let xs: Vec<f32> = ops
        .iter()
        .map(|op| match op {
            DrawOp::TextRun { x_pt, .. } => *x_pt,
        })
        .collect();
    assert!(
        xs[0] < xs[1] && xs[1] < xs[2],
        "expected left < center < right: {xs:?}"
    );
    // nowrap paragraph stays on 1 line
    assert_eq!(out.artifacts.layout.blocks[3].lines.len(), 1);
    // pre paragraph has 2 explicit lines and preserves leading spaces on line 1
    assert_eq!(out.artifacts.layout.blocks[4].lines.len(), 2);
    assert!(
        out.artifacts.layout.blocks[4].lines[0].runs[0]
            .text
            .starts_with("  ")
    );

    // Control chars rejected
    for bad in [
        "<p>a\0b</p>",
        "<p>\u{0001}</p>",
        "<p>\u{000b}</p>",
        "<p>\u{007f}</p>",
        "<p>\u{0081}</p>",
        "<p>\u{009d}</p>",
    ] {
        assert_eq!(
            engine
                .render(
                    &RenderInput::from_bytes(bad.as_bytes()),
                    &RenderOptions::default()
                )
                .unwrap_err()
                .code,
            ErrorCode::InvalidInput,
            "expected InvalidInput for {bad:?}"
        );
    }

    // Remaining limits: max_dom_depth, max_css_bytes, max_glyphs, max_pdf_bytes
    let depth_opts = RenderOptions {
        limits: RenderLimits {
            max_dom_depth: 3,
            ..Default::default()
        },
        ..Default::default()
    };
    assert_eq!(
        engine
            .render(
                &RenderInput::from_bytes(b"<div><div><div><p>deep</p></div></div></div>"),
                &depth_opts
            )
            .unwrap_err()
            .code,
        ErrorCode::LimitExceeded
    );

    let css_opts = RenderOptions {
        limits: RenderLimits {
            max_css_bytes: 10,
            ..Default::default()
        },
        ..Default::default()
    };
    assert_eq!(
        engine
            .render(
                &RenderInput::from_bytes(b"<style>p { color: red; }</style><p>x</p>"),
                &css_opts
            )
            .unwrap_err()
            .code,
        ErrorCode::LimitExceeded
    );

    let glyph_opts = RenderOptions {
        limits: RenderLimits {
            max_glyphs: 5,
            ..Default::default()
        },
        ..Default::default()
    };
    assert_eq!(
        engine
            .render(&RenderInput::from_bytes(b"<p>abcdefghij</p>"), &glyph_opts)
            .unwrap_err()
            .code,
        ErrorCode::LimitExceeded
    );

    let pdf_opts = RenderOptions {
        limits: RenderLimits {
            max_pdf_bytes: 512,
            ..Default::default()
        },
        ..Default::default()
    };
    assert_eq!(
        engine
            .render(&RenderInput::from_bytes(b"<p>Hello world</p>"), &pdf_opts)
            .unwrap_err()
            .code,
        ErrorCode::LimitExceeded
    );
}
