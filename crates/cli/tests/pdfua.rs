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
