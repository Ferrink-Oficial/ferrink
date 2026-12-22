//! **Ferrink** — The open-source document engine, built in Rust.
//!
//! This crate provides the narrow, stability-oriented public Rust API for Ferrink's
//! `HTML/CSS → PDF` layout, pagination, inspection, and emission engine without exposing
//! internal pipeline stage representations.
//!
//! # Quick start
//!
//! ```
//! let pdf = ferrink::render_html("<h1>Hello, Ferrink!</h1><p>Built in Rust.</p>").unwrap();
//! assert!(pdf.as_bytes().starts_with(b"%PDF-1.7"));
//! ```

pub mod diagnostics {
    //! Structured diagnostics, compatibility modes, error codes, and coverage matrix types.
    pub use render_core::diagnostics::{
        CompatibilityMode, CoverageEntry, CoverageStatus, Diagnostic, DiagnosticKind, ErrorCode,
        PipelineStage, RenderError, SourceLocation, coverage_matrix,
    };
}

pub mod inspect {
    //! Structured layout sidecar reports and limited PDF screening types.
    pub use render_core::inspect::{
        LayoutBookmark, LayoutDestination, LayoutElementKind, LayoutElementReport,
        LayoutPageReport, LayoutReport, PdfValidationReport, validate_pdf_structure,
    };
}

pub mod structure {
    //! ISO 32000 structural validation report types.
    pub use render_core::pdf_structure::{
        Iso32000Report, StructureFinding, StructureSeverity, validate_pdf_iso32000,
    };
}

pub mod options {
    //! Rendering inputs, page geometry, resource resolvers, font catalog, and resource limits.
    pub use render_core::fonts::{FontCatalog, FontStyle, FontWeight};
    pub use render_core::options::{
        AuthorizedFileResolver, CancelToken, DenyAllResolver, InputEncoding, Margins,
        MemoryResolver, PageOptions, PageSize, PdfTimestamp, PrintOptions, RenderInput,
        RenderLimits, RenderOptions, ResourceError, ResourceResolver, XmlAttachment,
        XmlRelationship,
    };
}

pub use diagnostics::{CompatibilityMode, RenderError, coverage_matrix};
pub use inspect::{LayoutReport, PdfValidationReport};
pub use options::{CancelToken, FontCatalog, RenderInput, RenderOptions};
pub use render_core::security;
pub use render_core::{InvalidPdf, Pdf, RenderOutput};

/// Builder for configuring a reusable [`Engine`] instance.
#[derive(Debug, Clone, Default)]
pub struct EngineBuilder {
    fonts: Option<FontCatalog>,
}

impl EngineBuilder {
    /// Overrides the bundled open-license [`FontCatalog`] with a custom catalog.
    pub fn fonts(mut self, fonts: FontCatalog) -> Self {
        self.fonts = Some(fonts);
        self
    }

    /// Builds an [`Engine`] with an empty bounded asset cache and the configured font catalog.
    pub fn build(self) -> Engine {
        let inner = match self.fonts {
            Some(fonts) => render_core::Engine::new(fonts),
            None => render_core::Engine::default(),
        };
        Engine { inner }
    }
}

/// Reusable `HTML/CSS → PDF` rendering engine holding an immutable [`FontCatalog`] and bounded
/// content-addressed asset cache.
#[derive(Debug, Clone, Default)]
pub struct Engine {
    inner: render_core::Engine,
}

impl Engine {
    /// Creates a new [`Engine`] loaded with Ferrink's pinned bundled fonts.
    pub fn new() -> Self {
        Self::default()
    }

    /// Starts an [`EngineBuilder`] for custom font configurations.
    pub fn builder() -> EngineBuilder {
        EngineBuilder::default()
    }

    /// Renders `input` into a [`RenderOutput`] (`Pdf` + `Vec<Diagnostic>`), dropping intermediate
    /// DOM, style, layout, pagination, and display-list structures as each stage completes.
    pub fn render(
        &self,
        input: &RenderInput,
        options: &RenderOptions,
    ) -> Result<RenderOutput, RenderError> {
        self.inner.render(input, options)
    }

    /// Renders with a fresh asset cache for this job, independent of the shared engine cache.
    pub fn render_isolated(
        &self,
        input: &RenderInput,
        options: &RenderOptions,
    ) -> Result<RenderOutput, RenderError> {
        self.inner.render_isolated(input, options)
    }

    /// Renders `input` into a PDF while also returning a structured [`LayoutReport`] sidecar
    /// and optional approximate per-page SVG previews derived from the display list.
    /// Preview omissions are reported through structured diagnostics.
    pub fn render_with_inspection(
        &self,
        input: &RenderInput,
        options: &RenderOptions,
        emit_svg_previews: bool,
    ) -> Result<(RenderOutput, LayoutReport, Vec<String>), RenderError> {
        self.inner
            .render_with_inspection(input, options, emit_svg_previews)
    }

    /// Computes the paginated [`LayoutReport`] sidecar without serializing PDF bytes.
    pub fn inspect_layout(
        &self,
        input: &RenderInput,
        options: &RenderOptions,
    ) -> Result<LayoutReport, RenderError> {
        self.inner.inspect_layout(input, options)
    }
}

/// Renders an in-memory UTF-8 HTML string into a [`Pdf`] using strict default options
/// (`CompatibilityMode::Strict`, A4 page, and deny-by-default external resources).
pub fn render_html(html: &str) -> Result<Pdf, RenderError> {
    let engine = Engine::new();
    let input = RenderInput::from_bytes(html.as_bytes());
    engine
        .render(&input, &RenderOptions::default())
        .map(|out| out.pdf)
}

/// Screens basic PDF framing and classic xref offsets. A passing report is not proof of
/// structural validity or conformance; xref streams are not supported.
pub fn validate_pdf(bytes: &[u8]) -> PdfValidationReport {
    inspect::validate_pdf_structure(bytes)
}

/// Validates ISO 32000 file-structure invariants (classic xref tables and
/// streams, object streams, stream lengths, references, page tree, font
/// descriptors, and color spaces). A passing report is not proof of full
/// standards conformance; see `validate_pdf` for the limited screening.
pub fn validate_pdf_iso32000(bytes: &[u8]) -> structure::Iso32000Report {
    structure::validate_pdf_iso32000(bytes)
}
