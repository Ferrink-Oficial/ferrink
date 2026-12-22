use std::io::Read;

use flate2::read::ZlibDecoder;
use render_core::{Engine, PrintOptions, RenderInput, RenderOptions};

fn render(print: PrintOptions) -> Result<Vec<u8>, render_core::RenderError> {
    let mut options = RenderOptions::default();
    options.page.print = print;
    let html = r#"<style>@page { size: 200pt 300pt; } .next { break-before: page; }</style><p>First</p><p class="next">Second</p>"#;
    Ok(Engine::default()
        .render(&RenderInput::from_bytes(html), &options)?
        .pdf
        .as_bytes()
        .to_vec())
}

fn streams(pdf: &[u8]) -> Vec<String> {
    let mut result = Vec::new();
    let mut start = 0;
    while let Some(offset) = pdf[start..].windows(7).position(|w| w == b"stream\n") {
        let data = start + offset + 7;
        let Some(end) = pdf[data..].windows(10).position(|w| w == b"\nendstream") else {
            break;
        };
        let mut text = String::new();
        if ZlibDecoder::new(&pdf[data..data + end])
            .read_to_string(&mut text)
            .is_ok()
        {
            result.push(text);
        }
        start = data + end + 10;
    }
    result
}

#[test]
fn bleed_and_marks_apply_to_every_page_without_changing_trim() {
    let pdf = render(PrintOptions {
        bleed_pt: 9.0,
        crop_marks: true,
    })
    .unwrap();
    let raw = String::from_utf8_lossy(&pdf);
    assert_eq!(
        raw.matches("/MediaBox [-27.125 -27.125 227.125 327.125] /TrimBox [0 0 200 300] /BleedBox [-9 -9 209 309]")
            .count(),
        2
    );
    let marked: Vec<_> = streams(&pdf)
        .into_iter()
        .filter(|s| s.contains("0.25 w"))
        .collect();
    assert_eq!(marked.len(), 2);
    for stream in marked {
        assert_eq!(stream.matches(" l S").count(), 8);
        assert!(stream.contains("-27 0 m -15 0 l S"));
        assert!(stream.contains("200 315 m 200 327 l S"));
    }
    assert!(render_core::validate_pdf_iso32000(&pdf).valid);
}

#[test]
fn defaults_and_bleed_only_have_expected_boxes() {
    let default = render(PrintOptions::default()).unwrap();
    let default = String::from_utf8_lossy(&default);
    assert_eq!(default.matches("/MediaBox [0 0 200 300]").count(), 2);
    assert!(!default.contains("/TrimBox"));
    let bleed = render(PrintOptions {
        bleed_pt: 144.0,
        crop_marks: false,
    })
    .unwrap();
    assert!(String::from_utf8_lossy(&bleed).contains(
        "/MediaBox [-144 -144 344 444] /TrimBox [0 0 200 300] /BleedBox [-144 -144 344 444]"
    ));
    assert!(streams(&bleed).iter().all(|s| !s.contains("0.25 w")));
}

#[test]
fn rejects_invalid_bleed() {
    for bleed_pt in [-1.0, 144.001, f32::NAN, f32::INFINITY] {
        assert!(
            render(PrintOptions {
                bleed_pt,
                crop_marks: false
            })
            .is_err()
        );
    }
}
