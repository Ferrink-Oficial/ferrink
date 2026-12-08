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
    if html.contains('\0') {
        return Err(invalid("unsupported NUL character"));
    }
    let dom = parse_document(RcDom::default(), Default::default()).one(html);
    let mut text = String::new();
    visit(&dom.document, &mut text)?;
    if text
        .chars()
        .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t' | '\u{000c}'))
    {
        return Err(invalid("unsupported control character"));
    }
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

// Helvetica standard font advances, in 1/1000 em, indexed by WinAnsi byte.
// Adobe Core 14 AFM Helvetica 002.000, mapped through WinAnsiEncoding;
// see docs/en/usage.md for provenance and substitution limitations.
const HELVETICA_WIDTHS: [u16; 256] = [
    0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
    278, 278, 355, 556, 556, 889, 667, 191, 333, 333, 389, 584, 278, 333, 278, 278, 556, 556, 556,
    556, 556, 556, 556, 556, 556, 556, 278, 278, 584, 584, 584, 556, 1015, 667, 667, 722, 722, 667,
    611, 778, 722, 278, 500, 667, 556, 833, 722, 778, 667, 778, 722, 667, 611, 722, 667, 944, 667,
    667, 611, 278, 278, 278, 469, 556, 333, 556, 556, 500, 556, 556, 278, 556, 556, 222, 222, 500,
    222, 833, 556, 556, 556, 556, 333, 500, 278, 556, 500, 722, 500, 500, 500, 334, 260, 334, 584,
    350, 556, 350, 222, 556, 333, 1000, 556, 556, 333, 1000, 667, 333, 1000, 350, 611, 350, 350,
    222, 222, 333, 333, 350, 556, 1000, 333, 1000, 500, 333, 944, 350, 500, 667, 278, 333, 556,
    556, 556, 556, 260, 556, 333, 737, 370, 556, 584, 333, 737, 333, 400, 584, 333, 333, 333, 556,
    537, 278, 333, 333, 365, 556, 834, 834, 834, 611, 667, 667, 667, 667, 667, 667, 1000, 722, 667,
    667, 667, 667, 278, 278, 278, 278, 722, 722, 778, 778, 778, 778, 778, 584, 778, 722, 722, 722,
    722, 667, 667, 611, 556, 556, 556, 556, 556, 556, 889, 500, 556, 556, 556, 556, 278, 278, 278,
    278, 556, 556, 556, 556, 556, 556, 556, 584, 611, 556, 556, 556, 556, 500, 556, 500,
];

// 595 pt page minus 42 pt margins, at 10 pt: 51,100 units of 1/1000 em.
const LINE_WIDTH: u64 = 51_100;

fn wrap(text: &[u8]) -> Vec<Vec<u8>> {
    let mut lines = Vec::new();
    for paragraph in text.split(|b| *b == b'\n') {
        let mut line = Vec::new();
        let mut width = 0u64;
        for word in paragraph
            .split(u8::is_ascii_whitespace)
            .filter(|w| !w.is_empty())
        {
            let word_width: u64 = word
                .iter()
                .map(|&b| u64::from(HELVETICA_WIDTHS[b as usize]))
                .sum();
            let space = u64::from(HELVETICA_WIDTHS[b' ' as usize]);
            if !line.is_empty() && width + space + word_width > LINE_WIDTH {
                lines.push(std::mem::take(&mut line));
                width = 0;
            }
            if !line.is_empty() {
                line.push(b' ');
                width += space;
            }
            for &byte in word {
                let advance = u64::from(HELVETICA_WIDTHS[byte as usize]);
                if !line.is_empty() && width + advance > LINE_WIDTH {
                    lines.push(std::mem::take(&mut line));
                    width = 0;
                }
                line.push(byte);
                width += advance;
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

    fn width(line: &[u8]) -> u64 {
        line.iter()
            .map(|&b| u64::from(HELVETICA_WIDTHS[b as usize]))
            .sum()
    }

    #[test]
    fn glyph_metrics_and_exact_boundary() {
        assert_eq!(HELVETICA_WIDTHS[b'W' as usize], 944);
        assert_eq!(HELVETICA_WIDTHS[b'i' as usize], 222);
        assert_eq!(HELVETICA_WIDTHS[0xe7], 500); // ç
        let exact = [
            vec![b'W'; 1],
            vec![b'i'; 127],
            vec![b' '; 1],
            vec![b'a'; 39],
        ]
        .concat();
        assert_eq!(width(&exact), LINE_WIDTH);
        assert_eq!(wrap(&exact), vec![exact.clone()]);
        let mut over = exact;
        over.push(b'i');
        let lines = wrap(&over);
        assert_eq!(lines.len(), 2);
        assert!(lines.iter().all(|line| width(line) <= LINE_WIDTH));
        assert_eq!(
            lines.concat(),
            over.into_iter().filter(|&b| b != b' ').collect::<Vec<_>>()
        );
    }

    #[test]
    fn wraps_wide_narrow_long_words_and_normalizes_spaces() {
        let wide = vec![b'W'; 110];
        let narrow = vec![b'i'; 110];
        assert_eq!(
            wrap(&wide).iter().map(Vec::len).collect::<Vec<_>>(),
            [54, 54, 2]
        );
        assert_eq!(wrap(&narrow), vec![narrow]);
        let lines = wrap(b"  ola\t  mundo  \n  acao   final ");
        assert_eq!(lines, [b"ola mundo".to_vec(), b"acao final".to_vec()]);
        let word = vec![0xe7; 220];
        assert_eq!(wrap(&word).concat(), word);
        assert_eq!(
            wrap(&word).iter().map(Vec::len).collect::<Vec<_>>(),
            [102, 102, 16]
        );
        assert!(wrap(&word).iter().all(|line| width(line) <= LINE_WIDTH));
        assert_eq!(wrap(b"  "), vec![Vec::<u8>::new()]);
    }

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
        for input in [
            "<p>a\0b</p>",
            "<p>a&#0;b</p>",
            "<p>\u{0001}</p>",
            "<p>\u{000b}</p>",
            "<p>\u{007f}</p>",
            "<p>\u{0081}</p>",
            "<p>\u{008d}</p>",
            "<p>\u{008f}</p>",
            "<p>\u{0090}</p>",
            "<p>\u{009d}</p>",
            "<p>a\u{0301}</p>",
        ] {
            assert!(render_html(input).is_err(), "{input:?}");
        }
    }

    #[test]
    fn paginates_and_escapes_text() {
        let html = format!("<p>{}</p>", "ação (teste)\\ ".repeat(800));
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
