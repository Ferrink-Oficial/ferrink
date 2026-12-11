//! Micro tests for the ISO 32000 structural validator (M7 first slice).
//!
//! Positive fixtures are assembled byte-by-byte so offsets are exact;
//! each negative fixture mutates exactly one invariant and asserts the
//! stable finding code for it. A corrupted fixture that unexpectedly
//! passes must fail the suite.

use render_core::{RenderInput, RenderOptions, StructureSeverity, validate_pdf_iso32000};

const HEADER: &[u8] = b"%PDF-1.7\n%\xE2\xE3\xCF\xD3\n";

fn codes(report: &render_core::Iso32000Report) -> Vec<&str> {
    report.findings.iter().map(|f| f.code.as_str()).collect()
}

fn has_code(report: &render_core::Iso32000Report, code: &str) -> bool {
    report.findings.iter().any(|f| f.code == code)
}

/// Assemble a single-revision PDF with a classic xref table.
/// `corrupt_offset_for` shifts one object's xref offset by five bytes.
fn assemble(objects: &[(u32, &str)], root: u32, corrupt_offset_for: Option<u32>) -> Vec<u8> {
    let mut pdf = HEADER.to_vec();
    let mut offsets: Vec<(u32, usize)> = Vec::new();
    for (id, body) in objects {
        offsets.push((*id, pdf.len()));
        pdf.extend_from_slice(format!("{id} 0 obj\n{body}\nendobj\n").as_bytes());
    }
    let max_id = objects.iter().map(|(id, _)| *id).max().unwrap_or(0);
    let xref_offset = pdf.len();
    pdf.extend_from_slice(format!("xref\n0 {}\n", max_id + 1).as_bytes());
    pdf.extend_from_slice(b"0000000000 65535 f \n");
    for id in 1..=max_id {
        match offsets.iter().find(|(entry_id, _)| *entry_id == id) {
            Some((_, offset)) => {
                let recorded = if corrupt_offset_for == Some(id) {
                    offset + 5
                } else {
                    *offset
                };
                pdf.extend_from_slice(format!("{recorded:010} 00000 n \n").as_bytes());
            }
            None => pdf.extend_from_slice(b"0000000000 65535 f \n"),
        }
    }
    pdf.extend_from_slice(
        format!(
            "trailer\n<< /Size {} /Root {root} 0 R >>\nstartxref\n{xref_offset}\n%%EOF\n",
            max_id + 1
        )
        .as_bytes(),
    );
    pdf
}

fn minimal_objects() -> Vec<(u32, &'static str)> {
    vec![
        (1, "<< /Type /Catalog /Pages 2 0 R >>"),
        (2, "<< /Type /Pages /Kids [3 0 R] /Count 1 >>"),
        (3, "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] >>"),
    ]
}

/// Assemble a PDF whose cross-reference information lives in an xref
/// stream (object `max_id + 1`), optionally with compressed objects.
fn assemble_with_xref_stream(
    plain_objects: &[(u32, &str)],
    compressed: &[(u32, u32, usize)],
    root: u32,
) -> Vec<u8> {
    let mut pdf = HEADER.to_vec();
    let mut offsets: Vec<(u32, usize)> = Vec::new();
    for (id, body) in plain_objects {
        offsets.push((*id, pdf.len()));
        pdf.extend_from_slice(format!("{id} 0 obj\n{body}\nendobj\n").as_bytes());
    }
    let max_id = plain_objects
        .iter()
        .map(|(id, _)| *id)
        .chain(compressed.iter().map(|(id, _, _)| *id))
        .max()
        .unwrap_or(0);
    let xref_id = max_id + 1;
    let xref_offset = pdf.len();
    // Entry layout: [type:1, field2:4 BE, field3:2 BE], /W [1 4 2].
    let mut data: Vec<u8> = Vec::new();
    for id in 0..=xref_id {
        if id == 0 {
            data.extend_from_slice(&[0, 0, 0, 0, 0, 0, 0]);
        } else if id == xref_id {
            data.push(1);
            data.extend_from_slice(&(xref_offset as u32).to_be_bytes());
            data.extend_from_slice(&0u16.to_be_bytes());
        } else if let Some((_, objstm, index)) = compressed.iter().find(|(cid, _, _)| *cid == id) {
            data.push(2);
            data.extend_from_slice(&objstm.to_be_bytes());
            data.extend_from_slice(&(*index as u16).to_be_bytes());
        } else if let Some((_, offset)) = offsets.iter().find(|(oid, _)| *oid == id) {
            data.push(1);
            data.extend_from_slice(&(*offset as u32).to_be_bytes());
            data.extend_from_slice(&0u16.to_be_bytes());
        } else {
            data.extend_from_slice(&[0, 0, 0, 0, 0, 0, 0]);
        }
    }
    pdf.extend_from_slice(
        format!(
            "{xref_id} 0 obj\n<< /Type /XRef /Size {} /Root {root} 0 R /W [1 4 2] /Length {} >>\nstream\n",
            xref_id + 1,
            data.len()
        )
        .as_bytes(),
    );
    pdf.extend_from_slice(&data);
    pdf.extend_from_slice(
        format!("\nendstream\nendobj\nstartxref\n{xref_offset}\n%%EOF\n").as_bytes(),
    );
    pdf
}

#[test]
fn minimal_valid_classic_xref_passes() {
    let pdf = assemble(&minimal_objects(), 1, None);
    let report = validate_pdf_iso32000(&pdf);
    assert!(report.valid, "findings: {:?}", report.findings);
    assert_eq!(report.page_count, Some(1));
    assert_eq!(report.object_count, 3);
    assert_eq!(report.pdf_version.as_deref(), Some("1.7"));
}

#[test]
fn bad_xref_offset_is_detected() {
    let pdf = assemble(&minimal_objects(), 1, Some(3));
    let report = validate_pdf_iso32000(&pdf);
    assert!(!report.valid);
    assert!(has_code(&report, "xref-offset"), "{:?}", codes(&report));
}

#[test]
fn stream_length_mismatch_is_detected_and_correct_length_passes() {
    let mut objects = minimal_objects();
    objects.push((4, "<< /Length 5 >>\nstream\nBT ET\nendstream"));
    // "BT ET" is five bytes; the EOL before endstream is not data.
    let good = assemble(&objects, 1, None);
    let report = validate_pdf_iso32000(&good);
    assert!(report.valid, "findings: {:?}", report.findings);
    assert_eq!(report.stream_count, 1);

    let mut objects = minimal_objects();
    objects.push((4, "<< /Length 999 >>\nstream\nBT ET\nendstream"));
    let bad = assemble(&objects, 1, None);
    let report = validate_pdf_iso32000(&bad);
    assert!(!report.valid);
    assert!(
        has_code(&report, "stream-length-mismatch"),
        "{:?}",
        codes(&report)
    );
}

#[test]
fn dangling_reference_severity_depends_on_position() {
    // ISO 32000 treats a reference to an undefined object inside an
    // ordinary object as null: warning, not an error.
    let objects = vec![
        (1, "<< /Type /Catalog /Pages 2 0 R >>"),
        (2, "<< /Type /Pages /Kids [3 0 R] /Count 1 >>"),
        (
            3,
            "<< /Type /Page /Parent 99 0 R /MediaBox [0 0 612 792] >>",
        ),
    ];
    let report = validate_pdf_iso32000(&assemble(&objects, 1, None));
    assert!(report.valid, "findings: {:?}", report.findings);
    assert!(
        report
            .findings
            .iter()
            .any(|f| f.code == "dangling-reference" && f.severity == StructureSeverity::Warning),
        "{:?}",
        report.findings
    );

    // A dangling trailer /Root is structural: error.
    let mut pdf = assemble(&minimal_objects(), 1, None);
    let pos = pdf
        .windows(b"/Root 1 0 R".len())
        .position(|w| w == b"/Root 1 0 R")
        .expect("trailer /Root present");
    pdf[pos + 6] = b'9';
    pdf.insert(pos + 7, b'9');
    let report = validate_pdf_iso32000(&pdf);
    assert!(!report.valid);
    assert!(
        report
            .findings
            .iter()
            .any(|f| f.code == "dangling-reference" && f.severity == StructureSeverity::Error),
        "{:?}",
        report.findings
    );
}

#[test]
fn pages_count_mismatch_is_detected() {
    let objects = vec![
        (1, "<< /Type /Catalog /Pages 2 0 R >>"),
        (2, "<< /Type /Pages /Kids [3 0 R] /Count 2 >>"),
        (3, "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] >>"),
    ];
    let report = validate_pdf_iso32000(&assemble(&objects, 1, None));
    assert!(!report.valid);
    assert!(
        has_code(&report, "pages-count-mismatch"),
        "{:?}",
        codes(&report)
    );
}

fn font_objects(descriptor_body: &str, with_font_file: bool) -> Vec<(u32, String)> {
    let mut objects: Vec<(u32, String)> = vec![
        (1, "<< /Type /Catalog /Pages 2 0 R >>".to_string()),
        (2, "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_string()),
        (
            3,
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] \
             /Resources << /Font << /F1 4 0 R >> >> >>"
                .to_string(),
        ),
        (
            4,
            "<< /Type /Font /Subtype /Type0 /BaseFont /Fake /Encoding /Identity-H \
             /DescendantFonts [5 0 R] /ToUnicode 7 0 R >>"
                .to_string(),
        ),
        (
            5,
            "<< /Type /Font /Subtype /CIDFontType2 /BaseFont /Fake \
             /CIDSystemInfo << /Registry (Adobe) /Ordering (Identity) /Supplement 0 >> \
             /FontDescriptor 6 0 R >>"
                .to_string(),
        ),
        (6, descriptor_body.to_string()),
        (7, "<< /Length 3 >>\nstream\nabc\nendstream".to_string()),
    ];
    if with_font_file {
        objects.push((8, "<< /Length 3 >>\nstream\nxyz\nendstream".to_string()));
    }
    objects
}

#[test]
fn font_descriptor_missing_fields_are_detected() {
    let incomplete = font_objects(
        "<< /Type /FontDescriptor /FontName /Fake /Flags 32 >>",
        false,
    );
    let refs: Vec<(u32, &str)> = incomplete
        .iter()
        .map(|(id, body)| (*id, body.as_str()))
        .collect();
    let report = validate_pdf_iso32000(&assemble(&refs, 1, None));
    assert!(!report.valid);
    assert!(
        has_code(&report, "font-descriptor-missing-field"),
        "{:?}",
        codes(&report)
    );
    assert!(
        has_code(&report, "font-file-missing"),
        "{:?}",
        codes(&report)
    );

    let complete = font_objects(
        "<< /Type /FontDescriptor /FontName /Fake /Flags 32 /FontBBox [0 0 1000 1000] \
         /ItalicAngle 0 /Ascent 800 /Descent -200 /CapHeight 700 /StemV 80 \
         /FontFile2 8 0 R >>",
        true,
    );
    let refs: Vec<(u32, &str)> = complete
        .iter()
        .map(|(id, body)| (*id, body.as_str()))
        .collect();
    let report = validate_pdf_iso32000(&assemble(&refs, 1, None));
    assert!(report.valid, "findings: {:?}", report.findings);
}

#[test]
fn invalid_colorspace_is_detected() {
    let objects = vec![
        (1, "<< /Type /Catalog /Pages 2 0 R >>"),
        (2, "<< /Type /Pages /Kids [3 0 R] /Count 1 >>"),
        (
            3,
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] \
             /Resources << /ColorSpace << /CS1 /BogusSpace >> >> >>",
        ),
    ];
    let report = validate_pdf_iso32000(&assemble(&objects, 1, None));
    assert!(!report.valid);
    assert!(
        has_code(&report, "colorspace-invalid"),
        "{:?}",
        codes(&report)
    );

    let objects = vec![
        (1, "<< /Type /Catalog /Pages 2 0 R >>"),
        (2, "<< /Type /Pages /Kids [3 0 R] /Count 1 >>"),
        (
            3,
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] \
             /Resources << /ColorSpace << /CS1 /DeviceRGB >> >> >>",
        ),
    ];
    let report = validate_pdf_iso32000(&assemble(&objects, 1, None));
    assert!(report.valid, "findings: {:?}", report.findings);
}

#[test]
fn xref_stream_document_passes() {
    let objects = vec![
        (1, "<< /Type /Catalog /Pages 2 0 R >>"),
        (2, "<< /Type /Pages /Kids [3 0 R] /Count 1 >>"),
        (3, "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] >>"),
    ];
    let pdf = assemble_with_xref_stream(&objects, &[], 1);
    let report = validate_pdf_iso32000(&pdf);
    assert!(report.valid, "findings: {:?}", report.findings);
    assert_eq!(report.page_count, Some(1));
    // The xref stream object itself is materialised as a stream object.
    assert_eq!(report.stream_count, 1);
}

#[test]
fn object_stream_member_passes() {
    // Object 4 (the catalog) lives inside object stream 3.
    let member = "<< /Type /Catalog /Pages 1 0 R >>";
    let header = "4 0 ";
    let objstm_data = format!("{header}{member}");
    let objstm_body = format!(
        "<< /Type /ObjStm /N 1 /First {} /Length {} >>\nstream\n{objstm_data}\nendstream",
        header.len(),
        objstm_data.len()
    );
    let objects: Vec<(u32, &str)> = vec![
        (1, "<< /Type /Pages /Kids [2 0 R] /Count 1 >>"),
        (2, "<< /Type /Page /Parent 1 0 R /MediaBox [0 0 612 792] >>"),
        (3, &objstm_body),
    ];
    let pdf = assemble_with_xref_stream(&objects, &[(4, 3, 0)], 4);
    let report = validate_pdf_iso32000(&pdf);
    assert!(report.valid, "findings: {:?}", report.findings);
    assert_eq!(report.page_count, Some(1));
}

#[test]
fn truncated_document_is_detected() {
    let pdf = assemble(&minimal_objects(), 1, None);
    let truncated = &pdf[..pdf.len() / 2];
    let report = validate_pdf_iso32000(truncated);
    assert!(!report.valid);
    assert!(
        report
            .findings
            .iter()
            .any(|f| f.severity == StructureSeverity::Error),
        "{:?}",
        report.findings
    );
}

#[test]
fn rendered_document_passes_structural_validation() {
    let engine = render_core::Engine::default();
    let html = "<html><head><style>\
                table { border-collapse: collapse; } \
                td { border: 1pt solid #000000; padding: 4pt; } \
                </style></head><body><h1>Report</h1><p>Body text.</p>\
                <table><tr><td>A1</td><td>B1</td></tr>\
                <tr><td>A2</td><td>B2</td></tr></table></body></html>";
    let input = RenderInput::from_bytes(html.as_bytes());
    let output = engine
        .render(&input, &RenderOptions::default())
        .expect("native render succeeds");
    let report = validate_pdf_iso32000(output.pdf.as_bytes());
    let errors: Vec<_> = report
        .findings
        .iter()
        .filter(|f| f.severity == StructureSeverity::Error)
        .collect();
    assert!(errors.is_empty(), "structural errors: {errors:?}");
    assert_eq!(report.page_count, Some(1));
}

// ---------------------------------------------------------------------------
// Adversarial regressions (independent review findings C1-C11)
// ---------------------------------------------------------------------------

fn zlib_stored(data: &[u8]) -> Vec<u8> {
    let mut out = vec![0x78, 0x01];
    if data.is_empty() {
        out.extend_from_slice(&[0x01, 0, 0, 0xFF, 0xFF]);
    }
    let chunks: Vec<&[u8]> = data.chunks(u16::MAX as usize).collect();
    let last_idx = chunks.len().saturating_sub(1);
    for (idx, chunk) in chunks.iter().enumerate() {
        out.push(if idx == last_idx { 0x01 } else { 0x00 });
        out.extend((chunk.len() as u16).to_le_bytes());
        out.extend((!(chunk.len() as u16)).to_le_bytes());
        out.extend_from_slice(chunk);
    }
    let (mut a, mut b) = (1u32, 0u32);
    for byte in data {
        a = (a + u32::from(*byte)) % 65521;
        b = (b + a) % 65521;
    }
    out.extend(((b << 16) | a).to_be_bytes());
    out
}

fn hex_encode(data: &[u8]) -> String {
    data.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn with_extra_stream(body: String) -> Vec<u8> {
    let mut objects: Vec<(u32, &str)> = vec![
        (1, "<< /Type /Catalog /Pages 2 0 R >>"),
        (2, "<< /Type /Pages /Kids [3 0 R] /Count 1 >>"),
        (3, "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] >>"),
    ];
    objects.push((4, &body));
    assemble(&objects, 1, None)
}

// C1: /Columns near i64::MAX must be a finding, not an overflow/abort.
#[test]
fn predictor_columns_overflow_is_rejected_without_panic() {
    let compressed = hex_encode(&zlib_stored(b"hello predictor"));
    let body = format!(
        "<< /Length {} /Filter [/ASCIIHexDecode /FlateDecode]          /DecodeParms [null << /Predictor 12 /Columns 9223372036854775807 >>] >>\nstream\n{}\nendstream",
        compressed.len(),
        compressed
    );
    let report = validate_pdf_iso32000(&with_extra_stream(body));
    assert!(!report.valid, "findings: {:?}", report.findings);
    assert!(
        has_code(&report, "stream-decode-failed"),
        "{:?}",
        codes(&report)
    );
}

// C11: RunLength repetition must respect the cumulative decoded-size bound.
#[test]
fn runlength_amplification_is_bounded() {
    // Each [129, 'A'] pair repeats 'A' 128 times: ~141 MiB of output
    // from a 2.2 MiB inflated stream (the reviewer's rl-bypass shape).
    let mut rl_bytes = Vec::with_capacity(2_200_000);
    for _ in 0..1_100_000 {
        rl_bytes.extend_from_slice(&[129, b'A']);
    }
    let hex = hex_encode(&zlib_stored(&rl_bytes));
    let body = format!(
        "<< /Length {} /Filter [/ASCIIHexDecode /FlateDecode /RunLengthDecode] >>\nstream\n{}\nendstream",
        hex.len(),
        hex
    );
    let report = validate_pdf_iso32000(&with_extra_stream(body));
    assert!(!report.valid, "findings: {:?}", report.findings);
    assert!(
        has_code(&report, "stream-decode-failed"),
        "{:?}",
        codes(&report)
    );
}

// C2/C3: huge classic xref counts and overflowing subsection starts must
// be rejected promptly, in both profiles.
#[test]
fn classic_xref_huge_count_and_overflow_start_are_rejected() {
    fn pdf_with_xref_header(header_line: &str) -> Vec<u8> {
        let mut pdf = HEADER.to_vec();
        for (id, body) in minimal_objects() {
            pdf.extend_from_slice(format!("{id} 0 obj\n{body}\nendobj\n").as_bytes());
        }
        let xref_offset = pdf.len();
        pdf.extend_from_slice(
            format!(
                "xref\n{header_line}\ntrailer\n<< /Size 4 /Root 1 0 R >>\nstartxref\n{xref_offset}\n%%EOF\n"
            )
            .as_bytes(),
        );
        pdf
    }

    let report = validate_pdf_iso32000(&pdf_with_xref_header("0 4294967295"));
    assert!(!report.valid);
    assert!(
        has_code(&report, "too-many-objects"),
        "{:?}",
        codes(&report)
    );

    let report = validate_pdf_iso32000(&pdf_with_xref_header("4294967295 2"));
    assert!(!report.valid, "findings: {:?}", report.findings);
}

// C4: an overflowing object-stream member offset is an error, never a pass.
#[test]
fn objstm_member_offset_overflow_is_rejected() {
    let member = "<< /Type /Catalog /Pages 1 0 R >>";
    let header = "4 18446744073709551615 ";
    let objstm_data = format!("{header}{member}");
    let objstm_body = format!(
        "<< /Type /ObjStm /N 1 /First {} /Length {} >>\nstream\n{objstm_data}\nendstream",
        header.len(),
        objstm_data.len()
    );
    let objects: Vec<(u32, &str)> = vec![
        (1, "<< /Type /Pages /Kids [2 0 R] /Count 1 >>"),
        (2, "<< /Type /Page /Parent 1 0 R /MediaBox [0 0 612 792] >>"),
        (3, &objstm_body),
    ];
    let pdf = assemble_with_xref_stream(&objects, &[(4, 3, 0)], 4);
    let report = validate_pdf_iso32000(&pdf);
    assert!(!report.valid, "findings: {:?}", report.findings);
    assert!(
        has_code(&report, "object-stream-invalid"),
        "{:?}",
        codes(&report)
    );
}

// C5/C10: "endstream" bytes inside data are data when /Length says so;
// a /Length that swallows the separator EOL is at least a warning.
#[test]
fn endstream_bytes_inside_stream_data_pass() {
    let data = "BT (endstream) Tj ET";
    let body = format!("<< /Length {} >>\nstream\n{data}\nendstream", data.len());
    let report = validate_pdf_iso32000(&with_extra_stream(body));
    assert!(report.valid, "findings: {:?}", report.findings);

    let body = format!(
        "<< /Length {} >>\nstream\n{data}\nendstream",
        data.len() + 1
    );
    let report = validate_pdf_iso32000(&with_extra_stream(body));
    assert!(
        has_code(&report, "stream-eol-missing"),
        "{:?}",
        codes(&report)
    );
}

// C6: trailer /Size is required.
#[test]
fn trailer_size_missing_is_detected() {
    let mut pdf = assemble(&minimal_objects(), 1, None);
    let pos = pdf
        .windows(b"/Size ".len())
        .position(|w| w == b"/Size ")
        .expect("/Size present in fixture");
    pdf[pos + 4] = b'X';
    let report = validate_pdf_iso32000(&pdf);
    assert!(!report.valid);
    assert!(
        has_code(&report, "trailer-size-missing"),
        "{:?}",
        codes(&report)
    );
}

// C7: negative xref-stream /Index pairs are rejected, never dropped.
#[test]
fn xref_stream_negative_index_is_rejected() {
    let pdf = assemble_with_xref_stream(&minimal_objects(), &[], 1);
    let text = String::from_utf8_lossy(&pdf).into_owned();
    let mutated = text.replace("/W [1 4 2]", "/W [1 4 2] /Index [0 5 -1 1]");
    assert_ne!(mutated, text);
    let report = validate_pdf_iso32000(mutated.as_bytes());
    assert!(!report.valid, "findings: {:?}", report.findings);
    assert!(
        has_code(&report, "xref-stream-invalid"),
        "{:?}",
        codes(&report)
    );
}

// C9: a complete descriptor without an embedded program is legal PDF:
// warning only, for every subtype.
#[test]
fn font_file_missing_is_warning_for_complete_descriptor() {
    let objects = font_objects(
        "<< /Type /FontDescriptor /FontName /Fake /Flags 32 /FontBBox [0 0 1000 1000] \
         /ItalicAngle 0 /Ascent 800 /Descent -200 /CapHeight 700 /StemV 80 >>",
        false,
    );
    let refs: Vec<(u32, &str)> = objects
        .iter()
        .map(|(id, body)| (*id, body.as_str()))
        .collect();
    let report = validate_pdf_iso32000(&assemble(&refs, 1, None));
    assert!(report.valid, "findings: {:?}", report.findings);
    assert!(
        report
            .findings
            .iter()
            .any(|f| f.code == "font-file-missing" && f.severity == StructureSeverity::Warning),
        "{:?}",
        report.findings
    );
}
