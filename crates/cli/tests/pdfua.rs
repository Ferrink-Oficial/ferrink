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
        "<html lang='en'><body><h1>Heading</h1></body></html>",
        "<html><head><title>Example</title></head><body><h1>Heading</h1></body></html>",
        "<html lang='en'><head><title>Example</title></head><body><ul><li>Item</li></ul></body></html>",
        "<html lang='en'><head><title>Example</title></head><body><p>See <a href='https://example.com'>Link</a></p></body></html>",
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

#[test]
fn pagination_artifacts_keep_body_marked() {
    let out = render(include_str!(
        "../../../tests/fixtures/profiles/ua-margins.html"
    ));
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(String::from_utf8_lossy(&out.stdout).contains("/PageLabels"));
    assert!(render("<html lang=en><title>Report</title><style>@page {@top-left {content:counter(page)}}</style><p>Body</p></html>").status.success());
}

#[test]
fn margin_text_cannot_supply_body_semantics_or_ink() {
    for body in [
        "",
        "<p>\u{200b}</p>",
        "<p style='display:none'>Report</p>",
        "<p style='color:white'>Report</p>",
        "<p><a href='#end'>Report</a></p>",
        "<div style='position:fixed;left:0;top:0'>Report</div><p>Body</p>",
        "<ul><li>Report</li></ul>",
        "<table><tr><td>Report</td></tr></table>",
        "<p style='position:relative;top:-25pt'>Report</p>",
    ] {
        let html = format!(
            "<html lang=en><title>Report</title><style>@page {{margin:30pt;@top-left {{content:'Report'}}}} p {{margin:0}}</style><body>{body}</body></html>"
        );
        let out = render(&html);
        assert!(!out.status.success() && out.stdout.is_empty(), "{body}");
    }
    for style in ["color:white", "font-size:5pt", "font-size:80pt"] {
        let out = render(&format!(
            "<html lang=en><title>Report</title><style>@page {{margin:30pt;@top-left {{content:'Report';{style}}}}}</style><p>Body</p></html>"
        ));
        assert!(!out.status.success() && out.stdout.is_empty(), "{style}");
    }
}

#[test]
fn paragraph_can_continue_across_repeated_footers() {
    let html = format!(
        "<html lang=en><title>Report</title><style>@page {{size:240pt 160pt;margin:30pt;@bottom-center {{content:counter(page)}}}} p {{margin:0;font-size:12pt;line-height:20pt}}</style><p>{}</p></html>",
        "Orders increased. ".repeat(30)
    );
    let out = render(&html);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(
        String::from_utf8_lossy(&out.stdout)
            .matches("/StructParents")
            .count()
            > 1
    );
}

#[test]
fn tagged_links_and_pagination_coexist() {
    let output = render(include_str!(
        "../../../tests/fixtures/profiles/ua-links.html"
    ));
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let pdf = String::from_utf8_lossy(&output.stdout);
    assert_eq!(pdf.matches("/Type /OBJR").count(), 3);
    assert_eq!(pdf.matches("/StructParent ").count(), 3);
    assert!(pdf.contains("/PageLabels"));
}

#[test]
fn ambiguous_or_unusable_links_are_rejected() {
    for content in [
        "<a>Missing</a>",
        "<a href=''>Empty</a>",
        "<a href='#missing'>Missing</a>",
        "<a href='#'>Empty</a>",
        "<a href='relative'>Relative</a>",
        "<a href='https://'>Incomplete</a>",
        "<a href='https://example.com/%xy'>Malformed</a>",
        "<a href='https://example.com:+80'>Port</a>",
        "<a href='http://example.com'>HTTP</a>",
        "<a href='https://example.com' style='text-decoration:line-through'>Strike</a>",
        "<a href='https://example.com'>  </a>",
        "<a href='https://example.com'>\u{200b}</a>",
        "<a href='https://example.com' lang=''>Missing</a>",
        "<a href='https://example.com' style='display:none'>Hidden</a>",
        "<a href='https://example.com' style='color:white'>Hidden</a>",
        "<a href='https://example.com'><strong>Nested</strong></a>",
        "<a href='#start'>First</a><a href='#start'>Second</a>",
        "See <a href='#start'>Mixed</a>",
        "<a href='#start'>A long link that cannot fit on one line in this small page</a>",
    ] {
        let html = format!(
            "<html lang=en><title>Report</title><style>@page {{size:210pt 300pt;margin:30pt}} a{{color:black;text-decoration:none}}</style><body><h1 id=start>Start</h1><p>{content}</p></body></html>"
        );
        let out = render(&html);
        assert!(!out.status.success() && out.stdout.is_empty(), "{content}");
    }
}

#[test]
fn heading_link_and_repeated_labels_keep_distinct_annotations() {
    let output = render(
        "<html lang=en><title>Index</title><style>a{color:black}</style><body><h1><a href='#info'>Index</a></h1><p id=info><a href='https://example.com/info'>Index</a></p></body></html>",
    );
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout)
            .matches("/StructParent ")
            .count(),
        2
    );
}

#[test]
fn link_destination_must_be_unique() {
    let output = render(
        "<html lang=en><title>Index</title><style>a{color:black}</style><body><p><a href='#info'>Index</a></p><p id=info>First</p><p id=info>Second</p></body></html>",
    );
    assert!(!output.status.success() && output.stdout.is_empty());
}
