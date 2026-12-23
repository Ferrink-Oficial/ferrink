use render_core::{
    CompatibilityMode, DiagnosticKind, Engine, ErrorCode, LayoutElementKind, RenderInput,
    RenderOptions, validate_pdf_structure,
};

#[test]
fn css_comments_inside_strings_and_unclosed_multibyte_comments_do_not_corrupt_or_panic() {
    let engine = Engine::default();

    // 1. `/* ... */` inside quoted CSS string in `@page` margin box must be preserved verbatim.
    let quoted_comment_html = r#"<!doctype html><html><head><style>
        @page {
            size: A4;
            margin: 15mm;
            @top-center { content: "Relatório /* interno */ confidencial"; }
            @bottom-center { content: 'Rodapé \'/* literal */\' fim'; }
        }
        p { color: #112233; /* real comment */ }
    </style></head><body><p>Corpo</p></body></html>"#;

    let (_, report, svgs) = engine
        .render_with_inspection(
            &RenderInput::from_bytes(quoted_comment_html.as_bytes()),
            &RenderOptions::default(),
            true,
        )
        .expect("quoted /* ... */ inside CSS strings must succeed");

    let all_text: String = report.pages[0]
        .elements
        .iter()
        .filter_map(|e| e.text.as_deref())
        .collect::<Vec<_>>()
        .join(" ");
    assert!(
        all_text.contains("Relatório /* interno */ confidencial"),
        "expected literal comment marker preserved inside double-quoted CSS string, got: {all_text:?}"
    );
    assert!(
        all_text.contains("/* literal */"),
        "expected literal comment marker preserved inside single-quoted CSS string, got: {all_text:?}"
    );
    assert_eq!(svgs.len(), 1);
    assert!(svgs[0].contains("/* interno */"));

    // 2. Unclosed CSS comment ending with 2-, 3-, and 4-byte UTF-8 characters must never panic.
    for trailing in ["ç", "€", "😀", "ç\n", "*ç"] {
        let html = format!("<style>body {{ color: red; }} /* {trailing}</style><p>Safe</p>");
        let out = engine
            .render(
                &RenderInput::from_bytes(html.as_bytes()),
                &RenderOptions::default(),
            )
            .expect("unclosed multibyte CSS comment must not panic");
        assert!(validate_pdf_structure(out.pdf.as_bytes()).valid);
    }
}

#[test]
fn render_and_render_debug_are_byte_identical_and_compatible_mode_emits_warnings() {
    let engine = Engine::default();
    let html = r##"<!doctype html><html lang="pt-BR"><head><title>Audit</title><style>
        .card { display: flex; background: #f3f4f6; padding: 8pt; }
    </style></head><body>
        <h1 id="sec1">Resumo</h1>
        <div class="card"><p>Total: R$ 1.250,00</p></div>
        <p><a href="#sec1">Topo</a></p>
    </body></html>"##;
    let input = RenderInput::from_bytes(html.as_bytes());

    // Strict mode fails closed on `display: flex`.
    let strict_err = engine
        .render(&input, &RenderOptions::default())
        .expect_err("Strict mode must reject display: flex");
    assert_eq!(strict_err.code, ErrorCode::UnsupportedFeature);

    // Compatible mode degrades gracefully while recording structured Unsupported diagnostics.
    let compat_opts = RenderOptions {
        mode: CompatibilityMode::Compatible,
        ..RenderOptions::default()
    };
    let prod = engine.render(&input, &compat_opts).unwrap();
    let dbg = engine.render_debug(&input, &compat_opts).unwrap();
    assert_eq!(prod.pdf.as_bytes(), dbg.pdf.as_bytes());
    assert_eq!(prod.diagnostics, dbg.diagnostics);
    assert!(
        prod.diagnostics
            .iter()
            .any(|d| d.kind == DiagnosticKind::Unsupported && d.feature == "display")
    );

    // Layout sidecar and limited PDF screening checks.
    let (inspected_out, layout_report, svgs) = engine
        .render_with_inspection(&input, &compat_opts, true)
        .unwrap();
    assert_eq!(inspected_out.pdf.as_bytes(), prod.pdf.as_bytes());
    assert_eq!(layout_report.page_count, 1);
    assert_eq!(layout_report.title.as_deref(), Some("Audit"));
    assert_eq!(layout_report.lang.as_deref(), Some("pt-BR"));
    assert_eq!(layout_report.destinations.len(), 1);
    assert_eq!(layout_report.destinations[0].id, "sec1");
    assert_eq!(layout_report.bookmarks.len(), 1);
    assert!(layout_report.pages[0].elements.iter().any(|e| {
        e.kind == LayoutElementKind::TextRun
            && e.text
                .as_deref()
                .is_some_and(|t| t.contains("Total: R$ 1.250,00"))
            && e.bbox_pt[2] > 0.0
            && e.bbox_pt[3] > 0.0
    }));
    assert_eq!(svgs.len(), 1);
    assert!(svgs[0].starts_with("<svg "));

    // inspect_layout without PDF serialization matches render_with_inspection report.
    let dry_report = engine.inspect_layout(&input, &compat_opts).unwrap();
    assert_eq!(dry_report, layout_report);

    // The PDF screen accepts this emitted file and rejects a corrupted xref and truncated EOF.
    let valid_check = validate_pdf_structure(prod.pdf.as_bytes());
    assert!(valid_check.valid, "errors: {:?}", valid_check.errors);
    assert_eq!(valid_check.pdf_version.as_deref(), Some("1.7"));
    assert_eq!(valid_check.page_count, Some(1));
    assert!(valid_check.object_count >= 5);

    let mut bad_eof = prod.pdf.as_bytes().to_vec();
    bad_eof.truncate(bad_eof.len() - 4);
    assert!(!validate_pdf_structure(&bad_eof).valid);

    let mut bad_xref = prod.pdf.as_bytes().to_vec();
    let n_pos = bad_xref
        .windows(8)
        .rposition(|w| w == b" 00000 n")
        .expect("expected in-use xref entry");
    bad_xref[n_pos - 1] = if bad_xref[n_pos - 1] == b'0' {
        b'1'
    } else {
        b'0'
    };
    assert!(!validate_pdf_structure(&bad_xref).valid);
}

#[test]
fn deterministic_fuzz_smoke_never_panics_on_adversarial_inputs() {
    let engine = Engine::default();
    let seeds: &[&[u8]] = &[
        b"<style>/* \xc3\xa7",
        b"<style>p { content: \"/*\"; } /* \xf0\x9f\x98\x80",
        b"<style>@import url('data:text/css;base64,==invalid==');</style>",
        b"<svg viewBox='0 0 0 0'><path d='M 0 0 C 1 2'/></svg>",
        b"<table><tr><td colspan='999999'>x</td></tr></table>",
        b"<table><thead><tr><th>H</th></tr></thead><tbody><tr><td>A</td></tr></tbody></table>",
        b"<img src='data:image/png;base64,AAAA'>",
        b"\xff\xfe<\0p\0>\0O\0K\0<\0/\0p\0>",
        "<p>e\u{0301}\u{0302}\u{200d}x</p>".as_bytes(),
    ];

    for mode in [CompatibilityMode::Strict, CompatibilityMode::Compatible] {
        let opts = RenderOptions {
            mode,
            ..RenderOptions::default()
        };
        for &seed in seeds {
            let _ = engine.render(&RenderInput::from_bytes(seed), &opts);
        }
    }
}

#[test]
fn pdf_screen_rejects_unsupported_streams_invalid_flags_and_object_number_overflow() {
    fn pdf_with_xref(table: &str) -> Vec<u8> {
        let prefix = b"%PDF-1.7\n/Root\n";
        let mut bytes = prefix.to_vec();
        bytes.extend_from_slice(table.as_bytes());
        bytes.extend_from_slice(format!("\nstartxref\n{}\n%%EOF\n", prefix.len()).as_bytes());
        bytes
    }
    let stream = pdf_with_xref("1 0 obj << /Type /XRef >> endobj");
    assert!(!validate_pdf_structure(&stream).valid);
    let invalid_flag = pdf_with_xref("xref\n0 1\n0000000000 65535 z\ntrailer\n<< /Root 1 0 R >>");
    assert!(!validate_pdf_structure(&invalid_flag).valid);
    let overflow = pdf_with_xref(&format!(
        "xref\n{} 2\n0000000000 65535 f\n0000000000 00000 n\ntrailer\n<< /Root 1 0 R >>",
        usize::MAX
    ));
    assert!(!validate_pdf_structure(&overflow).valid);
}

#[test]
fn svg_preview_restores_nested_transform_and_opacity_before_following_content() {
    use render_core::draw::{DisplayList, DrawOp, PageDisplayList};
    use render_core::{Color, FontCatalog, export_display_list_svgs};
    let page = PageDisplayList {
        width_pt: 100.0,
        height_pt: 100.0,
        ops: vec![
            DrawOp::SaveState,
            DrawOp::ConcatMatrix([1.0, 0.0, 0.0, 1.0, 10.0, 0.0]),
            DrawOp::SetExtGState {
                fill_alpha: 0.5,
                stroke_alpha: 0.5,
            },
            DrawOp::FillRect {
                x_pt: 1.0,
                y_pt: 1.0,
                width_pt: 2.0,
                height_pt: 2.0,
                color: Color::BLACK,
            },
            DrawOp::RestoreState,
            DrawOp::FillRect {
                x_pt: 30.0,
                y_pt: 1.0,
                width_pt: 2.0,
                height_pt: 2.0,
                color: Color::BLACK,
            },
        ],
        links: vec![],
    };
    let list = DisplayList {
        page_labels: None,
        title: None,
        author: None,
        subject: None,
        keywords: vec![],
        creator: String::new(),
        lang: None,
        generate_bookmarks: false,
        destinations: vec![],
        bookmarks: vec![],
        pages: vec![page],
    };
    let svg = &export_display_list_svgs(&list, &FontCatalog::bundled())[0];
    let after_first = svg.split("x=\"1.00\"").nth(1).unwrap();
    let before_second = after_first.split("x=\"30.00\"").next().unwrap();
    assert_eq!(before_second.matches("</g>").count(), 3, "{svg}");
}

#[test]
fn svg_preview_omitted_clipping_is_reported_in_output_and_layout_report() {
    let engine = Engine::default();
    let html = r#"<svg width="20" height="20"><rect width="10" height="10"/></svg>"#;
    let input = RenderInput::from_bytes(html);
    let options = RenderOptions::default();
    let (output, report, previews) = engine
        .render_with_inspection(&input, &options, true)
        .unwrap();
    assert_eq!(previews.len(), 1);
    assert!(
        output
            .diagnostics
            .iter()
            .any(|d| d.code == "svg-preview-clipping" && !d.affects_layout)
    );
    assert!(
        report
            .diagnostics
            .iter()
            .any(|d| d.code == "svg-preview-clipping")
    );
    let normal = engine.render(&input, &options).unwrap();
    assert!(
        !normal
            .diagnostics
            .iter()
            .any(|d| d.code == "svg-preview-clipping")
    );
}

#[test]
fn svg_preview_reports_raster_and_gradient_approximations() {
    use render_core::MemoryResolver;
    use std::{collections::BTreeMap, sync::Arc};
    let png = vec![
        0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48, 0x44,
        0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1f,
        0x15, 0xc4, 0x89, 0x00, 0x00, 0x00, 0x0a, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9c, 0x63, 0x00,
        0x01, 0x00, 0x00, 0x05, 0x00, 0x01, 0x0d, 0x0a, 0x2d, 0xb4, 0x00, 0x00, 0x00, 0x00, 0x49,
        0x45, 0x4e, 0x44, 0xae, 0x42, 0x60, 0x82,
    ];
    let resolver = MemoryResolver::new(BTreeMap::from([("pixel.png".to_string(), png)]));
    let options = RenderOptions {
        resolver: Arc::new(resolver),
        ..RenderOptions::default()
    };
    let html = r##"<img src="pixel.png"><svg width="20" height="20"><defs><linearGradient id="g"><stop offset="0%" stop-color="red"/><stop offset="100%" stop-color="blue"/></linearGradient></defs><rect width="10" height="10" fill="url(#g)"/></svg>"##;
    let (out, report, _) = Engine::default()
        .render_with_inspection(&RenderInput::from_bytes(html), &options, true)
        .unwrap();
    for code in ["svg-preview-raster", "svg-preview-gradient"] {
        assert!(
            out.diagnostics.iter().any(|d| d.code == code),
            "missing {code}"
        );
        assert!(
            report.diagnostics.iter().any(|d| d.code == code),
            "missing {code}"
        );
    }
}
