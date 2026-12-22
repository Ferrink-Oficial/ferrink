use std::io::Write;
use std::process::{Command, Output, Stdio};

fn render(html: &str) -> Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_ferrink"))
        .args(["render", "-", "-o", "-", "--strict", "--pdfua1-candidate"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(html.as_bytes())
        .unwrap();
    child.wait_with_output().unwrap()
}

#[test]
fn direct_text_headings_and_paragraphs_render_as_candidate() {
    let result = render(
        "<html lang='en'><head><title>Example</title></head><body><h1>Heading</h1><p>Paragraph</p></body></html>",
    );
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    assert!(result.stdout.starts_with(b"%PDF-"));
}

#[test]
fn unsupported_or_incomplete_structure_fails_closed() {
    for html in [
        "<html lang=fr><title>Report</title><p aria-hidden=true>Invisible</p></html>",
        "<html lang=en><title>Report</title><p style='display:none'>Hidden</p><p>Visible</p></html>",
        "<html lang=en><title>Report</title><style>@page {@top-left {content:counter(page)}}</style><p>Body</p></html>",
        "<html lang='en'><body><h1>Heading</h1></body></html>",
        "<html><head><title>Example</title></head><body><h1>Heading</h1></body></html>",
        "<html lang='en'><head><title>Example</title></head><body><ul><li>Item</li></ul></body></html>",
        "<html lang='en'><head><title>Example</title></head><body><p><a href='https://example.com'>Link</a></p></body></html>",
        "<html lang='en'><head><title>Example</title></head><body><img alt='Image' src='missing.png'></body></html>",
        "<html lang='en'><head><title>Example</title></head><body><h1>One</h1><h3>Three</h3></body></html>",
    ] {
        let result = render(html);
        assert!(!result.status.success(), "{html}");
        assert!(result.stdout.is_empty(), "{html}");
    }
}

#[test]
fn candidate_flag_is_render_only() {
    let result = Command::new(env!("CARGO_BIN_EXE_ferrink"))
        .args(["inspect", "-", "--pdfua1-candidate"])
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert!(!result.status.success());
}

#[test]
fn invisible_and_unverifiable_paint_fails_closed() {
    for style in [
        "color:white",
        "color:red;background:red",
        "color:inherit",
        "opacity:0",
        "visibility:hidden",
        "color:transparent",
    ] {
        let html = format!(
            "<html lang='en' style='color:white'><title>Example</title><body style='color:white'><p style='{style}'>hidden text</p></body></html>"
        );
        let out = render(&html);
        assert!(!out.status.success(), "{style}");
    }
    let visible = render(
        "<html lang='en'><title>Example</title><body><p style='color:black'>Visible text</p></body></html>",
    );
    assert!(
        visible.status.success(),
        "{}",
        String::from_utf8_lossy(&visible.stderr)
    );
}

#[test]
fn candidate_rejects_small_and_off_page_text() {
    for size in ["0.001pt", "5.99pt"] {
        let html = format!(
            "<html lang='en'><title>Test</title><p style='font-size:{size}'>Text</p></html>"
        );
        assert!(!render(&html).status.success(), "{size}");
    }
    assert!(
        render("<html lang='en'><title>Test</title><p style='font-size:6pt'>Text</p></html>")
            .status
            .success()
    );
    assert!(!render("<html lang='en'><title>Test</title><p style='position:relative;left:1000pt'>Text</p></html>").status.success());
}

#[test]
fn blocks_without_visible_ink_are_rejected() {
    for text in [
        "\u{200b}",
        "\u{00ad}",
        "\u{034f}",
        "\u{200b}\u{00ad}\u{034f}",
        "\u{fe0f}",
        "\u{200d}",
    ] {
        let html =
            format!("<html lang='en'><title>Example</title><body><p>{text}</p></body></html>");
        assert!(!render(&html).status.success(), "{text:?}");
    }
    for text in ["Visible", "A\u{200d}B"] {
        let html =
            format!("<html lang='en'><title>Example</title><body><p>{text}</p></body></html>");
        assert!(render(&html).status.success(), "{text:?}");
    }
}
