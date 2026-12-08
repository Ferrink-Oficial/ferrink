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

The crate is not published and its API is experimental. `NativeRenderer` also implements `Renderer` for a file path. The prototype does not implement CSS, attributes, tables, images or scripts; it rejects text outside Windows-1252. Whitespace and line wrapping are simplified, Helvetica is not embedded and widths are approximated. It is unsuitable for production or the current corpus. `NativeRenderer` reads the supplied path directly: there is no sandbox or input, CPU or memory limit yet. Do not use untrusted paths or content without suitable external isolation.

## Persistent worker

Build with `cargo build --locked -p pdf-worker`, then start `target/debug/pdf-worker --native`. Send JSON lines with absolute paths and read the decimal length and PDF bytes as specified in the [protocol](worker-protocol.md). Standard output contains framed binary data, not a PDF file directly. An input or rendering failure terminates the process. `--delegate` integrates another process and is not native rendering.

## Other languages

Bindings for Python, JavaScript/TypeScript, C, Java, Go and .NET are planned and unavailable. Any language that can start subprocesses can implement the documented protocol; this is not an official SDK. Language-specific examples will be added and tested with each integration.
