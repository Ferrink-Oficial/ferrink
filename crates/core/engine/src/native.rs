//! Compatibility facade for the native renderer and persistent worker.

use std::path::PathBuf;
use std::sync::{Arc, OnceLock};
use std::{io, path::Path};

use crate::{
    AuthorizedFileResolver, CompatibilityMode, Engine, ErrorCode, Pdf, RenderError, RenderInput,
    RenderOptions, RenderOutput, RenderProfile, Renderer,
};

static DEFAULT_ENGINE: OnceLock<Engine> = OnceLock::new();

fn default_engine() -> &'static Engine {
    DEFAULT_ENGINE.get_or_init(Engine::default)
}

/// Native renderer backed by a shared immutable bundled [`FontCatalog`](crate::FontCatalog)
/// and bounded content-addressed [`AssetCache`](crate::AssetCache), with deny-by-default
/// external resources.
#[derive(Debug, Clone, Copy, Default)]
pub struct NativeRenderer;

impl NativeRenderer {
    /// Render with per-stage instrumentation and the normal width cache enabled.
    pub fn render_profiled(&self, source: &Path) -> io::Result<(Pdf, RenderProfile)> {
        profile(source, &RenderOptions::default())
    }

    /// Render a single job returning structured output or [`RenderError`] without losing typed diagnostics.
    pub fn render_job(
        &self,
        source: &Path,
        mode: CompatibilityMode,
    ) -> Result<RenderOutput, RenderError> {
        let options = RenderOptions {
            mode,
            ..RenderOptions::default()
        };
        default_engine().render(&RenderInput::from_file(source), &options)
    }

    /// Creates a native renderer that permits canonicalized assets within `asset_dir`.
    pub fn with_asset_dir(asset_dir: PathBuf) -> AuthorizedNativeRenderer {
        AuthorizedNativeRenderer { asset_dir }
    }
}

/// Native renderer permitting canonicalized local assets strictly inside `asset_dir`.
#[derive(Debug, Clone)]
pub struct AuthorizedNativeRenderer {
    asset_dir: PathBuf,
}

impl Renderer for NativeRenderer {
    type Error = io::Error;

    /// Renders an explicitly authorized HTML file using strict defaults.
    fn render_pdf(&mut self, source: &Path) -> io::Result<Pdf> {
        let input = RenderInput::from_file(source);
        default_engine()
            .render(&input, &RenderOptions::default())
            .map(|out| out.pdf)
            .map_err(render_error_to_io)
    }
}

impl AuthorizedNativeRenderer {
    fn options(&self) -> RenderOptions {
        RenderOptions {
            resolver: Arc::new(AuthorizedFileResolver::with_directory(
                self.asset_dir.clone(),
            )),
            ..RenderOptions::default()
        }
    }

    /// Render with the authorized asset resolver and per-stage instrumentation.
    pub fn render_profiled(&self, source: &Path) -> io::Result<(Pdf, RenderProfile)> {
        profile(source, &self.options())
    }

    /// Render a single job with authorized assets under `asset_dir` and explicit [`CompatibilityMode`].
    pub fn render_job(
        &self,
        source: &Path,
        mode: CompatibilityMode,
    ) -> Result<RenderOutput, RenderError> {
        let mut options = self.options();
        options.mode = mode;
        default_engine().render(&RenderInput::from_file(source), &options)
    }
}

fn profile(source: &Path, options: &RenderOptions) -> io::Result<(Pdf, RenderProfile)> {
    default_engine()
        .render_profiled(&RenderInput::from_file(source), options, true)
        .map(|(output, profile)| (output.pdf, profile))
        .map_err(render_error_to_io)
}

impl Renderer for AuthorizedNativeRenderer {
    type Error = io::Error;

    /// Renders an explicitly authorized HTML file with local assets under `asset_dir`.
    fn render_pdf(&mut self, source: &Path) -> io::Result<Pdf> {
        let input = RenderInput::from_file(source);
        let options = self.options();
        default_engine()
            .render(&input, &options)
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
