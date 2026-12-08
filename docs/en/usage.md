# Current engine usage

The **engine** is the rendering motor; the **library** exposes it to Rust programs; the **worker** is a process using a framed input/output protocol. This guide describes the existing prototype, not planned [roadmap](../roadmap.md) features.

## Rust library

Within the workspace, `render-core` exposes `native::render_html` and `native::NativeRenderer`. With the local `render-core` dependency:

```rust
use render_core::native::render_html;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let pdf = render_html("<p>Olá, mundo!</p>")?;
    std::fs::write("saida.pdf", pdf.as_bytes())?;
    Ok(())
}
```

The crate is not published and its API is experimental. `NativeRenderer` also implements `Renderer` for a file path. The prototype does not implement CSS, attributes, tables, images or scripts; it rejects text outside Windows-1252. Whitespace and line wrapping are simplified and Helvetica is not embedded. It is unsuitable for production or the current corpus. `NativeRenderer` reads the supplied path directly: there is no sandbox or input, CPU or memory limit yet. Do not use untrusted paths or content without suitable external isolation.

### Native text measurement and limits

The available line width is 511 pt on a 595 pt page with 42 pt margins and 10 pt Helvetica. Wrapping sums fixed standard Helvetica advances in 1/1000 em units, without kerning; oversized words are split by Windows-1252 byte. Consecutive ASCII whitespace collapses to a single space, leading and trailing spaces on lines are dropped, and blank line breaks are not preserved. Non-ASCII spaces are not break opportunities. The width table uses `WX` metrics from [Adobe Core 14 AFM Helvetica 002.000](https://github.com/foliojs/pdfkit/blob/master/lib/font/data/Helvetica.afm) mapped to WinAnsiEncoding; the [Adobe AFM specification](https://adobe-type-tools.github.io/font-tech-notes/pdfs/5004.AFM_Spec.pdf) defines these units. The font is not embedded: PDF readers may substitute it with visual differences, and advances do not guarantee ink bounds.

There is no font selection, shaping, kerning, bidi or general Unicode support. Characters outside Windows-1252 and unsupported control characters are rejected, and special characters may render or extract differently across readers. The PDF uses WinAnsiEncoding without a ToUnicode map: text extraction depends on the reader and is not guaranteed for all characters. M1 remains open.

For a limited independent check, install `pypdf==7.3.1` and `reportlab==5.1.3` in an isolated environment, run `cargo build --locked --release -p pdf-worker`, and run `python tests/native_pdf_validation.py`. The check uses `pypdf` for structure and extraction and ReportLab to verify line widths; it is not the M1 visual or two-reader gate.

## Persistent worker

Build with `cargo build --locked -p pdf-worker`, then start `target/debug/pdf-worker --native`. Send JSON lines with absolute paths and read the decimal length and PDF bytes as specified in the [protocol](worker-protocol.md). Standard output contains framed binary data, not a PDF file directly. An input or rendering failure terminates the process. `--delegate` integrates another process and is not native rendering.

## Other languages

Bindings for Python, JavaScript/TypeScript, C, Java, Go and .NET are planned and unavailable. Any language that can start subprocesses can implement the documented protocol; this is not an official SDK. Language-specific examples will be added and tested with each integration.
