//! Compatibility facade for the native renderer and persistent worker.

use std::sync::OnceLock;
use std::{io, path::Path};

use crate::{Engine, ErrorCode, Pdf, RenderError, RenderInput, RenderOptions, Renderer};

static DEFAULT_ENGINE: OnceLock<Engine> = OnceLock::new();

fn default_engine() -> &'static Engine {
    DEFAULT_ENGINE.get_or_init(Engine::default)
}

/// Native M1 renderer backed by a shared immutable bundled [`FontCatalog`](crate::FontCatalog)
/// reusable across documents with zero shared mutable state between jobs.
#[derive(Debug, Clone, Copy, Default)]
pub struct NativeRenderer;

impl Renderer for NativeRenderer {
    type Error = io::Error;

    /// Renders an explicitly authorized HTML file using strict M1 defaults.
    fn render_pdf(&mut self, source: &Path) -> io::Result<Pdf> {
        let input = RenderInput::from_file(source);
        default_engine()
            .render(&input, &RenderOptions::default())
            .map(|out| out.pdf)
            .map_err(render_error_to_io)
    }
}

/// Renders an in-memory UTF-8 HTML string with strict M1 defaults.
pub fn render_html(html: &str) -> io::Result<Pdf> {
    let input = RenderInput::from_bytes(html.as_bytes());
    default_engine()
        .render(&input, &RenderOptions::default())
        .map(|out| out.pdf)
        .map_err(render_error_to_io)
}

fn render_error_to_io(err: RenderError) -> io::Error {
    let kind = match err.code {
        ErrorCode::IoError => io::ErrorKind::NotFound,
        ErrorCode::ResourceDenied => io::ErrorKind::PermissionDenied,
        _ => io::ErrorKind::InvalidData,
    };
    io::Error::new(kind, err.to_string())
}
