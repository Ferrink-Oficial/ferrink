//! Micro tests for bit-reproducible deterministic PDF mode, TrueType subsetting,
//! canonical object ordering, and LGPD/GDPR privacy-by-design redaction.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use render_core::assets::sha256;
use render_core::font_subset::subset_truetype_deterministic;
use render_core::security::{sanitize_for_log, sanitize_uri_for_log};
use render_core::{
    AuthorizedFileResolver, CompatibilityMode, DenyAllResolver, Engine, FontCatalog,
    MemoryResolver, PageOptions, PdfTimestamp, RenderInput, RenderOptions, ResourceResolver,
    validate_pdf_iso32000,
};

const VALID_PNG_A: &[u8] = &[
    0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44, 0x52,
    0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1F, 0x15, 0xC4,
    0x89, 0x00, 0x00, 0x00, 0x0A, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9C, 0x63, 0x00, 0x01, 0x00, 0x00,
    0x05, 0x00, 0x01, 0x0D, 0x0A, 0x2D, 0xB4, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4E, 0x44, 0xAE,
    0x42, 0x60, 0x82,
];

fn contains_subslice(haystack: &[u8], needle: &[u8]) -> bool {
    haystack.windows(needle.len()).any(|w| w == needle)
}

#[test]
fn deterministic_mode_strips_volatile_metadata_and_normalizes_producer_and_creator() {
    let engine = Engine::default();
    let html = "<!doctype html><html><head><title>Det</title><meta name=\"author\" content=\"Tester\"></head><body><p>Hello deterministic PDF!</p></body></html>";

    let opts_a = RenderOptions {
        deterministic: true,
        clock: PdfTimestamp {
            year: 2024,
            month: 3,
            day: 14,
            hour: 9,
            minute: 26,
            second: 53,
        },
        page: PageOptions {
            creator: "Creator-A".to_string(),
            ..PageOptions::default()
        },
        ..RenderOptions::default()
    };
    let opts_b = RenderOptions {
        deterministic: true,
        clock: PdfTimestamp {
            year: 2029,
            month: 11,
            day: 22,
            hour: 18,
            minute: 45,
            second: 1,
        },
        page: PageOptions {
            creator: "Creator-B".to_string(),
            ..PageOptions::default()
        },
        ..RenderOptions::default()
    };

    let pdf_a = engine
        .render(&RenderInput::from_bytes(html), &opts_a)
        .unwrap()
        .pdf;
    let pdf_b = engine
        .render(&RenderInput::from_bytes(html), &opts_b)
        .unwrap()
        .pdf;

    assert_eq!(sha256(pdf_a.as_bytes()), sha256(pdf_b.as_bytes()));
    assert_eq!(pdf_a.as_bytes(), pdf_b.as_bytes());
    assert!(!contains_subslice(pdf_a.as_bytes(), b"/CreationDate"));
    assert!(!contains_subslice(pdf_a.as_bytes(), b"/ModDate"));
    assert!(contains_subslice(pdf_a.as_bytes(), b"/Producer (Ferrink)"));
    assert!(contains_subslice(pdf_a.as_bytes(), b"/Creator (Ferrink)"));
    assert!(contains_subslice(pdf_a.as_bytes(), b"/Title (Det)"));
    assert!(contains_subslice(pdf_a.as_bytes(), b"/Author (Tester)"));

    let iso = validate_pdf_iso32000(pdf_a.as_bytes());
    assert!(iso.valid, "ISO 32000 findings: {:?}", iso.findings);

    // Non-deterministic default retains `/CreationDate` and `/ModDate` for compatibility.
    let non_det = engine
        .render(&RenderInput::from_bytes(html), &RenderOptions::default())
        .unwrap()
        .pdf;
    assert!(contains_subslice(non_det.as_bytes(), b"/CreationDate"));
    assert!(contains_subslice(non_det.as_bytes(), b"/ModDate"));
}

#[test]
fn deterministic_font_subsetting_reduces_size_preserves_composites_and_changes_tag() {
    let engine = Engine::default();
    let html_small =
        "<!doctype html><html><body><p>Ação, coração, áéíóúçãõÁÉÍÓÚ.</p></body></html>";
    let html_diff =
        "<!doctype html><html><body><p>Ação, coração, áéíóúçãõÁÉÍÓÚ Z.</p></body></html>";

    let full_pdf = engine
        .render(
            &RenderInput::from_bytes(html_small),
            &RenderOptions {
                deterministic: false,
                subset_fonts: false,
                ..RenderOptions::default()
            },
        )
        .unwrap()
        .pdf;
    let default_sub_pdf = engine
        .render(
            &RenderInput::from_bytes(html_small),
            &RenderOptions::default(),
        )
        .unwrap()
        .pdf;
    let sub_pdf_1 = engine
        .render(
            &RenderInput::from_bytes(html_small),
            &RenderOptions {
                deterministic: true,
                subset_fonts: false, // deterministic forces subsetting
                ..RenderOptions::default()
            },
        )
        .unwrap()
        .pdf;
    let sub_pdf_2 = engine
        .render(
            &RenderInput::from_bytes(html_small),
            &RenderOptions {
                deterministic: true,
                ..RenderOptions::default()
            },
        )
        .unwrap()
        .pdf;
    let sub_pdf_diff = engine
        .render(
            &RenderInput::from_bytes(html_diff),
            &RenderOptions {
                deterministic: true,
                ..RenderOptions::default()
            },
        )
        .unwrap()
        .pdf;

    assert_eq!(sub_pdf_1.as_bytes(), sub_pdf_2.as_bytes());
    assert!(
        default_sub_pdf.as_bytes().len() < full_pdf.as_bytes().len() / 5,
        "default subset PDF ({}) should be much smaller than full-font PDF ({})",
        default_sub_pdf.as_bytes().len(),
        full_pdf.as_bytes().len()
    );
    assert!(
        sub_pdf_1.as_bytes().len() < full_pdf.as_bytes().len(),
        "subset PDF ({}) should be smaller than full-font PDF ({})",
        sub_pdf_1.as_bytes().len(),
        full_pdf.as_bytes().len()
    );
    assert_ne!(
        sha256(sub_pdf_1.as_bytes()),
        sha256(sub_pdf_diff.as_bytes())
    );

    // Verify ISO 32000-1 §9.6.4 `[A-Z]{6}+PostScriptName` subset prefix on default and deterministic PDFs.
    for (label, pdf) in [("default", &default_sub_pdf), ("deterministic", &sub_pdf_1)] {
        let raw = String::from_utf8_lossy(pdf.as_bytes());
        let base_font_pos = raw.find("/BaseFont /").expect("missing /BaseFont");
        let after = &raw[base_font_pos + "/BaseFont /".len()..];
        let prefix = &after[..7];
        assert_eq!(
            prefix.as_bytes()[6],
            b'+',
            "{label}: expected subset tag+: {prefix}"
        );
        assert!(
            prefix.as_bytes()[..6]
                .iter()
                .all(|b| b.is_ascii_uppercase()),
            "{label}: subset tag must be 6 uppercase ASCII letters: {prefix}"
        );
    }

    // Opting out of subsetting embeds the full font without a subset prefix.
    let full_raw = String::from_utf8_lossy(full_pdf.as_bytes());
    let full_base_pos = full_raw.find("/BaseFont /").expect("missing /BaseFont");
    let full_after = &full_raw[full_base_pos + "/BaseFont /".len()..];
    assert!(
        !full_after.starts_with(|c: char| c.is_ascii_uppercase())
            || full_after.as_bytes().get(6) != Some(&b'+'),
        "subset_fonts=false should not emit a subset tag prefix"
    );

    // Direct subsetter check: valid TrueType succeeds deterministically and rejects malformed bytes.
    let catalog = FontCatalog::bundled();
    let face = &catalog.faces()[0];
    let gids: BTreeSet<u16> = [0, 3, 36, 37].into_iter().collect();
    let s1 = subset_truetype_deterministic(face, &gids).expect("bundled font must subset");
    let s2 = subset_truetype_deterministic(face, &gids).expect("bundled font must subset");
    assert_eq!(s1, s2);
    assert!(s1.bytes.len() < face.bytes.len());

    let iso_default = validate_pdf_iso32000(default_sub_pdf.as_bytes());
    assert!(
        iso_default.valid,
        "default subset ISO 32000 findings: {:?}",
        iso_default.findings
    );
    let iso = validate_pdf_iso32000(sub_pdf_1.as_bytes());
    assert!(iso.valid, "ISO 32000 findings: {:?}", iso.findings);
}

#[test]
fn default_font_subsetting_preserves_multipage_pagination_glyphs() {
    let engine = Engine::default();
    let html = "<!doctype html><html><body>\
        <p>Page one: Ação 0123456789.</p>\
        <p style=\"page-break-before: always;\">Page two: <b>Bold</b> <i>Italic</i> Ω Ж.</p>\
        </body></html>";
    let pdf = engine
        .render(&RenderInput::from_bytes(html), &RenderOptions::default())
        .unwrap()
        .pdf;
    let iso = validate_pdf_iso32000(pdf.as_bytes());
    assert!(iso.valid, "ISO 32000 findings: {:?}", iso.findings);
    let raw = String::from_utf8_lossy(pdf.as_bytes());
    assert!(raw.contains("/Count 2"), "expected 2-page PDF");
    let mut base_fonts = 0usize;
    for chunk in raw.split("/BaseFont /").skip(1) {
        let prefix = &chunk[..7];
        assert_eq!(
            prefix.as_bytes()[6],
            b'+',
            "expected subset tag+ in /BaseFont /{prefix}"
        );
        assert!(
            prefix.as_bytes()[..6]
                .iter()
                .all(|b| b.is_ascii_uppercase()),
            "subset tag must be 6 uppercase ASCII letters: {prefix}"
        );
        base_fonts += 1;
    }
    assert!(
        base_fonts >= 4,
        "expected Type0 and CIDFontType2 entries for multiple faces, got {base_fonts}"
    );
}

#[test]
fn canonical_resource_ordering_is_independent_of_encounter_order() {
    let engine = Engine::default();
    let mut entries = BTreeMap::new();
    entries.insert("a.png".to_string(), VALID_PNG_A.to_vec());
    let resolver = Arc::new(MemoryResolver::new(entries));

    let html_bold_first = "<!doctype html><html><body><p><b>Bold</b> <span>Normal</span> <img src=\"a.png\" width=\"4\" height=\"4\"/></p></body></html>";
    let html_normal_first = "<!doctype html><html><body><p><span>Normal</span> <b>Bold</b> <img src=\"a.png\" width=\"4\" height=\"4\"/></p></body></html>";

    let opts = RenderOptions {
        deterministic: true,
        resolver,
        ..RenderOptions::default()
    };
    let p1 = engine
        .render(&RenderInput::from_bytes(html_bold_first), &opts)
        .unwrap()
        .pdf;
    let p2 = engine
        .render(&RenderInput::from_bytes(html_normal_first), &opts)
        .unwrap()
        .pdf;

    // Both PDFs assign F0/F1 strictly by sorted FontId in BTreeMap order.
    assert!(validate_pdf_iso32000(p1.as_bytes()).valid);
    assert!(validate_pdf_iso32000(p2.as_bytes()).valid);
    let s1 = String::from_utf8_lossy(p1.as_bytes());
    let s2 = String::from_utf8_lossy(p2.as_bytes());
    let f_res_1 = s1.find("/Font << ").map(|i| &s1[i..i + 30]);
    let f_res_2 = s2.find("/Font << ").map(|i| &s2[i..i + 30]);
    assert_eq!(f_res_1, f_res_2);
}

#[test]
fn lgpd_gdpr_redaction_strips_pii_secrets_data_uris_and_html_fragments() {
    assert!(!sanitize_for_log("contact alice@example.com now").contains("alice@example.com"));
    assert!(sanitize_for_log("contact alice@example.com now").contains("[EMAIL_REDACTED]"));

    assert!(!sanitize_for_log("cpf 123.456.789-01 denied").contains("123.456.789-01"));
    assert!(sanitize_for_log("cpf 123.456.789-01 denied").contains("[CPF_REDACTED]"));

    assert!(!sanitize_for_log("ssn 123-45-6789").contains("123-45-6789"));
    assert!(sanitize_for_log("ssn 123-45-6789").contains("[SSN_REDACTED]"));

    // Valid Luhn test card number
    assert!(!sanitize_for_log("card 4532 0151 1283 0366").contains("0366"));
    assert!(sanitize_for_log("card 4532 0151 1283 0366").contains("[CARD_REDACTED]"));

    let jwt = "eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxMjM0NTY3ODkwIn0.dozjgNryP4J3jVmNHl0w5N_XgL0n3I9PlFUP0THsR8U";
    assert!(!sanitize_for_log(&format!("auth {jwt}")).contains("dozjgNryP4J3jVmNHl0w5N"));
    assert!(sanitize_for_log(&format!("auth {jwt}")).contains("[JWT_REDACTED]"));

    assert!(!sanitize_for_log("data:image/png;base64,iVBORw0KGgoSECRET").contains("SECRET"));

    // Raw HTML/XML fragments remain fully redacted.
    assert_eq!(
        sanitize_for_log("<div data-pii=\"secret"),
        "[HTML/XML_CONTENT_REDACTED]"
    );
    assert_eq!(
        sanitize_for_log("<html><body>Secret</body></html>"),
        "[HTML/XML_CONTENT_REDACTED]"
    );

    // Inline markup with attributes or closing tags is redacted while prose is preserved.
    let denied_diag = sanitize_for_log(
        "external resource denied on <link href=\"https://u:p@x/a?cpf=123.456.789-01\">: resource denied",
    );
    assert!(
        denied_diag.contains("external resource denied"),
        "{denied_diag}"
    );
    assert!(denied_diag.contains("resource denied"), "{denied_diag}");
    assert!(
        denied_diag.contains("[HTML/XML_CONTENT_REDACTED]"),
        "{denied_diag}"
    );
    assert!(!denied_diag.contains("123.456.789-01"), "{denied_diag}");
    assert!(!denied_diag.contains("u:p@"), "{denied_diag}");

    let inline_pair = sanitize_for_log("failed near <p>Alice secret</p> at line 3");
    assert!(inline_pair.contains("failed near"), "{inline_pair}");
    assert!(inline_pair.contains("at line 3"), "{inline_pair}");
    assert!(
        inline_pair.contains("[HTML/XML_CONTENT_REDACTED]"),
        "{inline_pair}"
    );
    assert!(!inline_pair.contains("Alice secret"), "{inline_pair}");

    // Bare element names without attributes or matching closing tags stay readable.
    assert_eq!(
        sanitize_for_log("<script> inside <svg> is not supported"),
        "<script> inside <svg> is not supported"
    );
    assert!(
        sanitize_uri_for_log("https://user:pass@cdn.example.com/a.png?cpf=123.456.789-01#frag")
            .contains("[REDACTED_AUTH]")
    );
    assert!(
        !sanitize_uri_for_log("https://user:pass@cdn.example.com/a.png?cpf=123.456.789-01#frag")
            .contains("123.456.789-01")
    );
    assert!(
        !sanitize_uri_for_log("https://user:pass@cdn.example.com/a.png?cpf=123.456.789-01#frag")
            .contains("frag")
    );

    // Default DenyAllResolver & AuthorizedFileResolver must not echo secrets/PII.
    let denied_uri =
        "https://admin:s3cr3t@api.example.com/avatar?email=alice@example.com&token=abc";
    let err = DenyAllResolver.resolve(denied_uri, 1024).unwrap_err();
    let msg = err.to_string();
    assert!(!msg.contains("s3cr3t"), "leaked password: {msg}");
    assert!(!msg.contains("alice@example.com"), "leaked email: {msg}");
    assert!(!msg.contains("token=abc"), "leaked query token: {msg}");

    let auth = AuthorizedFileResolver::default();
    let err = auth
        .resolve("data:text/plain;base64,U0VDUkVU", 1024)
        .unwrap_err();
    assert!(!err.to_string().contains("U0VDUkVU"));

    // Engine CSS diagnostics must redact PII inside invalid CSS values.
    let engine = Engine::default();
    let html = "<!doctype html><html><head><style>p { color: alice@example.com 123.456.789-01; }</style></head><body><p>OK</p></body></html>";
    let out = engine
        .render(
            &RenderInput::from_bytes(html),
            &RenderOptions {
                mode: CompatibilityMode::Compatible,
                ..RenderOptions::default()
            },
        )
        .unwrap();
    for diag in &out.diagnostics {
        assert!(!diag.message.contains("alice@example.com"));
        assert!(!diag.message.contains("123.456.789-01"));
    }
}

#[test]
fn compact_gid_remapping_shrinks_sfnt_tables_and_remaps_composites() {
    let catalog = FontCatalog::bundled();
    let face = &catalog.faces()[0];
    let gids: BTreeSet<u16> = [0, 3, 36, 37, 100].into_iter().collect();
    let subset = subset_truetype_deterministic(face, &gids).expect("bundled font must subset");

    // Dense mapping: 0 stays 0, values form 0..len without gaps.
    assert_eq!(subset.gid_map.get(&0), Some(&0));
    let mut mapped: Vec<u16> = subset.gid_map.values().copied().collect();
    mapped.sort_unstable();
    let expected: Vec<u16> = (0..mapped.len() as u16).collect();
    assert_eq!(mapped, expected, "gid_map values must be dense 0..N");

    // Verify SFNT directory tables are compacted.
    let bytes = &subset.bytes;
    let num_tables = u16::from_be_bytes([bytes[4], bytes[5]]) as usize;
    let mut tables = BTreeMap::new();
    for i in 0..num_tables {
        let off = 12 + i * 16;
        let tag = [bytes[off], bytes[off + 1], bytes[off + 2], bytes[off + 3]];
        let t_off = u32::from_be_bytes(bytes[off + 8..off + 12].try_into().unwrap()) as usize;
        let t_len = u32::from_be_bytes(bytes[off + 12..off + 16].try_into().unwrap()) as usize;
        tables.insert(tag, &bytes[t_off..t_off + t_len]);
    }

    let maxp = tables.get(b"maxp").expect("missing maxp");
    let num_glyphs = u16::from_be_bytes([maxp[4], maxp[5]]) as usize;
    assert_eq!(num_glyphs, subset.gid_map.len());

    let hhea = tables.get(b"hhea").expect("missing hhea");
    let num_hmetrics = u16::from_be_bytes([hhea[34], hhea[35]]) as usize;
    assert_eq!(num_hmetrics, num_glyphs);

    let hmtx = tables.get(b"hmtx").expect("missing hmtx");
    assert_eq!(hmtx.len(), num_glyphs * 4);

    let post = tables.get(b"post").expect("missing post");
    assert_eq!(
        u32::from_be_bytes(post[0..4].try_into().unwrap()),
        0x0003_0000
    );
    assert_eq!(post.len(), 32);

    let head = tables.get(b"head").expect("missing head");
    let loca_fmt = i16::from_be_bytes([head[50], head[51]]);
    let loca = tables.get(b"loca").expect("missing loca");
    assert_eq!(loca_fmt, 0, "small subset should use short 16-bit loca");
    assert_eq!(loca.len(), (num_glyphs + 1) * 2);

    let cmap = tables.get(b"cmap").expect("missing cmap");
    assert_eq!(cmap.len(), 36);
    assert_eq!(u16::from_be_bytes([cmap[14], cmap[15]]), 24);
}

