//! Experimental text-only HTML renderer. Unsupported markup fails closed.
use std::{fs, io, path::Path};

use encoding_rs::WINDOWS_1252;
use html5ever::{parse_document, tendril::TendrilSink};
use markup5ever_rcdom::{Handle, NodeData, RcDom};

use crate::{Pdf, Renderer};

/// Experimental renderer for unstyled paragraphs in Windows-1252.
#[derive(Default)]
pub struct NativeRenderer;

fn invalid(message: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message.into())
}

impl Renderer for NativeRenderer {
    type Error = io::Error;

    fn render_pdf(&mut self, source: &Path) -> io::Result<Pdf> {
        let html = fs::read_to_string(source)?;
        render_html(&html)
    }
}

/// Render a deliberately small HTML subset. CSS, assets, tables and scripts
/// are rejected until their layout can be implemented correctly.
pub fn render_html(html: &str) -> io::Result<Pdf> {
    let dom = parse_document(RcDom::default(), Default::default()).one(html);
    let mut text = String::new();
    visit(&dom.document, &mut text)?;
    let (encoded, _, errors) = WINDOWS_1252.encode(&text);
    if errors {
        return Err(invalid("text contains characters outside Windows-1252"));
    }
    let lines = wrap(&encoded);
    let bytes = make_pdf(&lines);
    Pdf::from_bytes(bytes).map_err(|e| invalid(e.to_string()))
}

fn visit(node: &Handle, output: &mut String) -> io::Result<()> {
    let mut block = false;
    match &node.data {
        NodeData::Document | NodeData::Doctype { .. } | NodeData::Comment { .. } => {}
        NodeData::Text { contents } => output.push_str(&contents.borrow()),
        NodeData::Element { name, attrs, .. } => {
            let tag = name.local.as_ref();
            if !attrs.borrow().is_empty() {
                return Err(invalid(format!("attributes are not supported on <{tag}>")));
            }
            match tag {
                "html" | "head" | "body" => {}
                "title" => return Ok(()),
                "p" | "div" => block = true,
                "br" => {
                    output.push('\n');
                    return Ok(());
                }
                _ => return Err(invalid(format!("unsupported HTML element <{tag}>"))),
            }
        }
        _ => return Err(invalid("unsupported HTML node")),
    }
    if block && !output.is_empty() {
        output.push('\n');
    }
    for child in node.children.borrow().iter() {
        visit(child, output)?;
    }
    if block {
        output.push('\n');
    }
    Ok(())
}

// 80 characters is conservative for 10pt Helvetica within A4 margins.
fn wrap(text: &[u8]) -> Vec<Vec<u8>> {
    let mut lines = Vec::new();
    for paragraph in text.split(|b| *b == b'\n') {
        let mut line = Vec::new();
        for word in paragraph
            .split(u8::is_ascii_whitespace)
            .filter(|w| !w.is_empty())
        {
            for (index, chunk) in word.chunks(80).enumerate() {
                if !line.is_empty() && line.len() + 1 + chunk.len() > 80 {
                    lines.push(std::mem::take(&mut line));
                }
                if !line.is_empty() && index == 0 {
                    line.push(b' ');
                }
                line.extend_from_slice(chunk);
            }
        }
        if !line.is_empty() {
            lines.push(line);
        }
    }
    if lines.is_empty() {
        lines.push(Vec::new());
    }
    lines
}

fn make_pdf(lines: &[Vec<u8>]) -> Vec<u8> {
    let pages: Vec<_> = lines.chunks(50).collect();
    let mut objects = Vec::<Vec<u8>>::new();
    objects.push(b"<< /Type /Catalog /Pages 2 0 R >>".to_vec());
    let kids = (0..pages.len())
        .map(|i| format!("{} 0 R", 4 + i * 2))
        .collect::<Vec<_>>()
        .join(" ");
    objects
        .push(format!("<< /Type /Pages /Count {} /Kids [{}] >>", pages.len(), kids).into_bytes());
    objects.push(
        b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>"
            .to_vec(),
    );
    for (i, page) in pages.iter().enumerate() {
        let content_id = 5 + i * 2;
        objects.push(format!("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] /Resources << /Font << /F1 3 0 R >> >> /Contents {content_id} 0 R >>").into_bytes());
        let mut stream = b"BT /F1 10 Tf 14 TL 42 800 Td\n".to_vec();
        for line in *page {
            stream.push(b'(');
            for &byte in line {
                if matches!(byte, b'(' | b')' | b'\\') {
                    stream.push(b'\\');
                }
                stream.push(byte);
            }
            stream.extend_from_slice(b") Tj T*\n");
        }
        stream.extend_from_slice(b"ET\n");
        let mut object = format!("<< /Length {} >>\nstream\n", stream.len()).into_bytes();
        object.extend_from_slice(&stream);
        object.extend_from_slice(b"endstream");
        objects.push(object);
    }
    let mut pdf = b"%PDF-1.4\n%\xE2\xE3\xCF\xD3\n".to_vec();
    let mut offsets = Vec::new();
    for (i, object) in objects.iter().enumerate() {
        offsets.push(pdf.len());
        pdf.extend_from_slice(format!("{} 0 obj\n", i + 1).as_bytes());
        pdf.extend_from_slice(object);
        pdf.extend_from_slice(b"\nendobj\n");
    }
    let xref = pdf.len();
    pdf.extend_from_slice(
        format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1).as_bytes(),
    );
    for offset in offsets {
        pdf.extend_from_slice(format!("{offset:010} 00000 n \n").as_bytes());
    }
    pdf.extend_from_slice(
        format!(
            "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n",
            objects.len() + 1
        )
        .as_bytes(),
    );
    pdf
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_unsupported_markup_and_characters() {
        for html in [
            "<style>p { color: red }</style><p>x</p>",
            "<table><tr><td>x</td></tr></table>",
            "<p style='color:red'>x</p>",
            "<p>مرحبا</p>",
        ] {
            assert!(render_html(html).is_err(), "{html}");
        }
    }

    #[test]
    fn paginates_and_escapes_text() {
        let html = format!("<p>{}</p>", "ação (teste)\\ ".repeat(400));
        let pdf = render_html(&html).unwrap();
        let bytes = pdf.as_bytes();
        assert!(bytes.windows(7).any(|s| s == b"/Count "));
        assert!(bytes.windows(7).any(|s| s == b"\\(teste"));
        assert!(
            bytes.windows(8).any(|s| s == b"/Count 2")
                || bytes.windows(8).any(|s| s == b"/Count 3")
        );
    }
}
