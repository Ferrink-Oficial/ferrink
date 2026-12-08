//! Rendering boundary and native M1 HTML-to-PDF engine.

pub mod diagnostics;
pub mod draw;
pub mod fonts;
pub mod fragment;
pub mod layout;
pub mod native;
pub mod normalize;
pub mod options;
pub mod parse;
pub mod pdf;
pub mod styles;

use std::error::Error;
use std::fmt;
use std::path::Path;

pub use diagnostics::{
    CompatibilityMode, CoverageEntry, CoverageStatus, Diagnostic, DiagnosticKind, ErrorCode,
    PipelineStage, RenderError, SourceLocation, coverage_matrix,
};
pub use draw::DisplayList;
pub use fonts::{FontCatalog, FontFaceData, FontId, FontStyle, FontWeight};
pub use fragment::PaginatedDocument;
pub use layout::LayoutDocument;
pub use normalize::NormalizedDocument;
pub use options::{
    AuthorizedFileResolver, DenyAllResolver, InputEncoding, Margins, MemoryResolver, PageOptions,
    PageSize, PdfTimestamp, RenderInput, RenderLimits, RenderOptions, ResourceError,
    ResourceResolver,
};
pub use parse::ParsedDom;
pub use styles::{
    BorderCollapse, BorderSide, BorderStyle, BoxSizing, BreakValue, Color, ComputedStyle,
    Dimension, Display, LengthOrPercent, LineHeight, PageMarginBoxStyle, PageMarginContentPart,
    PageStyle, StyledDocument, TableLayout, TextAlign, VerticalAlign, WhiteSpace,
};

/// A rendering engine can keep immutable fonts and other reusable assets
/// loaded between documents.
pub trait Renderer {
    type Error: Error;

    /// The source path identifies the document and the base for relative assets.
    fn render_pdf(&mut self, source: &Path) -> Result<Pdf, Self::Error>;
}

/// An in-memory PDF with basic framing checks. Structural and visual
/// validation is performed by independent readers and the benchmark.
#[derive(Debug, Clone, Eq, PartialEq)]
pub struct Pdf(Vec<u8>);

impl Pdf {
    pub fn from_bytes(bytes: Vec<u8>) -> Result<Self, InvalidPdf> {
        let end = bytes.iter().rposition(|byte| !byte.is_ascii_whitespace());
        if bytes.starts_with(b"%PDF-") && end.is_some_and(|end| bytes[..=end].ends_with(b"%%EOF")) {
            Ok(Self(bytes))
        } else {
            Err(InvalidPdf)
        }
    }

    pub fn as_bytes(&self) -> &[u8] {
        &self.0
    }
}

#[derive(Debug, Eq, PartialEq)]
pub struct InvalidPdf;

impl fmt::Display for InvalidPdf {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("invalid PDF framing")
    }
}

impl Error for InvalidPdf {}

/// Intermediate representation snapshots captured across all 7 rendering stages.
#[derive(Debug, Clone)]
pub struct PipelineArtifacts {
    pub stages_executed: Vec<PipelineStage>,
    pub parsed: ParsedDom,
    pub normalized: NormalizedDocument,
    pub styled: StyledDocument,
    pub layout: LayoutDocument,
    pub paginated: PaginatedDocument,
    pub display_list: DisplayList,
}

/// Complete rendering output containing the PDF, diagnostics, and stage snapshots.
#[derive(Debug, Clone)]
pub struct RenderOutput {
    pub pdf: Pdf,
    pub diagnostics: Vec<Diagnostic>,
    pub artifacts: PipelineArtifacts,
}

/// Deterministic M1 HTML-to-PDF rendering engine holding an immutable pinned [`FontCatalog`].
///
/// ```
/// use render_core::{Engine, RenderInput, RenderOptions};
///
/// let engine = Engine::default();
/// let input = RenderInput::from_bytes("<p>Olá, mundo!</p>".as_bytes());
/// let output = engine.render(&input, &RenderOptions::default()).unwrap();
/// assert!(output.pdf.as_bytes().starts_with(b"%PDF-1.7"));
/// ```
#[derive(Debug, Clone)]
pub struct Engine {
    fonts: FontCatalog,
}

impl Default for Engine {
    fn default() -> Self {
        Self::new(FontCatalog::bundled())
    }
}

impl Engine {
    pub fn new(fonts: FontCatalog) -> Self {
        Self { fonts }
    }

    pub fn fonts(&self) -> &FontCatalog {
        &self.fonts
    }

    /// Runs the full M1 pipeline on a [`RenderInput`] and returns [`RenderOutput`].
    pub fn render(
        &self,
        input: &RenderInput,
        options: &RenderOptions,
    ) -> Result<RenderOutput, RenderError> {
        let mut diagnostics = Vec::new();
        let mut stages_executed = vec![PipelineStage::Input, PipelineStage::Parsing];

        let parsed = parse::parse_input(input, &options.limits)?;

        stages_executed.push(PipelineStage::Normalization);
        let normalized = normalize::normalize_dom(
            &parsed,
            &options.limits,
            options.resolver.as_ref(),
            &mut diagnostics,
        )?;

        stages_executed.push(PipelineStage::Styles);
        let styled = styles::resolve_styles(
            &normalized,
            &options.page,
            options.mode,
            &options.limits,
            options.resolver.as_ref(),
            &mut diagnostics,
        )?;

        stages_executed.push(PipelineStage::Layout);
        let layout = layout::layout_document(
            &styled,
            &options.page,
            &self.fonts,
            options.mode,
            &options.limits,
            &mut diagnostics,
        )?;

        stages_executed.push(PipelineStage::Fragmentation);
        let paginated = fragment::paginate_document(
            &layout,
            &self.fonts,
            options.mode,
            &options.limits,
            &mut diagnostics,
        )?;

        stages_executed.push(PipelineStage::Drawing);
        let display_list = draw::build_display_list(&paginated, &options.page);

        stages_executed.push(PipelineStage::Serialization);
        let pdf = pdf::serialize_pdf(&display_list, &self.fonts, options.clock, &options.limits)?;

        Ok(RenderOutput {
            pdf,
            diagnostics,
            artifacts: PipelineArtifacts {
                stages_executed,
                parsed,
                normalized,
                styled,
                layout,
                paginated,
                display_list,
            },
        })
    }
}
