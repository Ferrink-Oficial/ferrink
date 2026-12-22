use render_core::{
    Engine, ErrorCode, RenderInput, RenderOptions, XmlAttachment, XmlRelationship,
    validate_pdf_iso32000,
};

fn options() -> RenderOptions {
    RenderOptions {
        xml_attachment: Some(XmlAttachment {
            filename: "invoice.xml".into(),
            bytes: b"<invoice>example</invoice>".to_vec(),
            relationship: XmlRelationship::Alternative,
        }),
        ..Default::default()
    }
}

#[test]
fn embeds_xml_and_preserves_named_destinations() {
    let input = RenderInput::from_bytes(b"<h1 id='invoice'>Invoice</h1><a href='#invoice'>Go</a>");
    let out = Engine::default().render(&input, &options()).unwrap();
    let bytes = out.pdf.as_bytes();
    let text = String::from_utf8_lossy(bytes);
    for part in [
        "/EmbeddedFiles",
        "/AF [",
        "/AFRelationship /Alternative",
        "/Subtype /application#2Fxml",
        "<invoice>example</invoice>",
        "/Dests",
    ] {
        assert!(text.contains(part), "missing {part}");
    }
    assert!(
        validate_pdf_iso32000(bytes)
            .findings
            .iter()
            .all(|f| f.severity != render_core::StructureSeverity::Error)
    );
}

#[test]
fn rejects_invalid_names_empty_and_oversize() {
    let engine = Engine::default();
    let input = RenderInput::from_bytes(b"<p>Invoice</p>");
    for name in ["../invoice.xml", "invoice.pdf", ".xml", "invoice\n.xml"] {
        let mut opts = options();
        opts.xml_attachment.as_mut().unwrap().filename = name.into();
        assert_eq!(
            engine.render(&input, &opts).unwrap_err().code,
            ErrorCode::InvalidInput
        );
    }
    let mut opts = options();
    opts.xml_attachment.as_mut().unwrap().bytes.clear();
    assert_eq!(
        engine.render(&input, &opts).unwrap_err().code,
        ErrorCode::InvalidInput
    );
    let mut opts = options();
    opts.limits.max_resource_bytes = opts.xml_attachment.as_ref().unwrap().bytes.len() - 1;
    assert_eq!(
        engine.render(&input, &opts).unwrap_err().code,
        ErrorCode::LimitExceeded
    );
    opts.limits.max_resource_bytes += 1;
    assert!(engine.render(&input, &opts).is_ok());
}

#[test]
fn candidate_checks_icc_header_and_size() {
    let engine = Engine::default();
    let input = RenderInput::from_bytes(b"<p>Invoice</p>");
    let mut opts = options();
    opts.pdfa3b_rgb_icc = Some(vec![0; 128]);
    assert_eq!(
        engine.render(&input, &opts).unwrap_err().code,
        ErrorCode::InvalidInput
    );
    let icc = opts.pdfa3b_rgb_icc.as_mut().unwrap();
    icc[0..4].copy_from_slice(&128u32.to_be_bytes());
    icc[16..20].copy_from_slice(b"RGB ");
    icc[36..40].copy_from_slice(b"acsp");
    let out = engine.render(&input, &opts).unwrap();
    let text = String::from_utf8_lossy(out.pdf.as_bytes());
    for part in [
        "/OutputIntents",
        "/DestOutputProfile",
        "/Metadata",
        "<xmp:CreatorTool>Ferrink</xmp:CreatorTool>",
    ] {
        assert!(text.contains(part));
    }
    assert!(!text.contains("pdfaid:"));
    opts.limits.max_resource_bytes = 127;
    assert_eq!(
        engine.render(&input, &opts).unwrap_err().code,
        ErrorCode::LimitExceeded
    );
}

#[test]
fn identification_requires_a_profile_with_bounded_tags() {
    let engine = Engine::default();
    let input = RenderInput::from_bytes(b"<p>Archive</p>");
    let mut opts = options();
    opts.pdfa3b_identification = true;
    assert_eq!(
        engine.render(&input, &opts).unwrap_err().code,
        ErrorCode::InvalidInput
    );
    let mut profile = vec![0; 144];
    profile[..4].copy_from_slice(&144u32.to_be_bytes());
    profile[8] = 2;
    profile[16..20].copy_from_slice(b"RGB ");
    profile[36..40].copy_from_slice(b"acsp");
    profile[128..132].copy_from_slice(&1u32.to_be_bytes());
    profile[136..140].copy_from_slice(&144u32.to_be_bytes());
    profile[140..].copy_from_slice(&8u32.to_be_bytes());
    opts.pdfa3b_rgb_icc = Some(profile);
    assert_eq!(
        engine.render(&input, &opts).unwrap_err().code,
        ErrorCode::InvalidInput
    );
}
