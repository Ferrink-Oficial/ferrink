//! Rendering boundary and native M1 HTML-to-PDF engine.

pub mod assets;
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
pub mod security;
pub mod styles;
pub mod svg;

use std::error::Error;
use std::fmt;
use std::path::Path;
use std::time::{Duration, Instant};

pub use assets::{AssetCache, ContentHash, DecodedImage, ImageColorSpace, ImageFormat};

pub use diagnostics::{
    CompatibilityMode, CoverageEntry, CoverageStatus, Diagnostic, DiagnosticKind, ErrorCode,
    PipelineStage, RenderError, SourceLocation, coverage_matrix,
};
pub use draw::DisplayList;
pub use fonts::{FontCatalog, FontFaceData, FontId, FontStyle, FontWeight};
pub use fragment::PaginatedDocument;
pub use layout::{LayoutDocument, TextMetrics};
pub use normalize::NormalizedDocument;
pub use options::{
    AuthorizedFileResolver, CancelToken, DenyAllResolver, InputEncoding, Margins, MemoryResolver,
    PageOptions, PageSize, PdfTimestamp, RenderInput, RenderLimits, RenderOptions, ResourceError,
    ResourceResolver,
};
pub use parse::ParsedDom;
pub use security::{HttpPolicy, UrlSecurityPolicy, ValidatedUrl};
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

/// Wall-clock durations from an instrumented render. Text time is included in Layout.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RenderProfile {
    /// Stages in execution order. Parsing includes input loading and decoding.
    pub stages: Vec<(PipelineStage, Duration)>,
    pub text: TextMetrics,
}

fn timed<T>(
    profile: &mut Option<RenderProfile>,
    stage: PipelineStage,
    run: impl FnOnce() -> T,
) -> T {
    if let Some(profile) = profile {
        let start = Instant::now();
        let result = run();
        profile.stages.push((stage, start.elapsed()));
        result
    } else {
        run()
    }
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
    cache: AssetCache,
}

impl Default for Engine {
    fn default() -> Self {
        Self::new(FontCatalog::bundled())
    }
}

impl Engine {
    pub fn new(fonts: FontCatalog) -> Self {
        Self {
            fonts,
            cache: AssetCache::default(),
        }
    }

    pub fn fonts(&self) -> &FontCatalog {
        &self.fonts
    }

    pub fn asset_cache(&self) -> &AssetCache {
        &self.cache
    }

    /// Runs the full M1 pipeline on a [`RenderInput`] and returns [`RenderOutput`].
    pub fn render(
        &self,
        input: &RenderInput,
        options: &RenderOptions,
    ) -> Result<RenderOutput, RenderError> {
        self.run_pipeline(input, options, true, false, &mut None)
    }

    /// Runs the pipeline with an isolated per-job [`AssetCache`] so no decoded
    /// images or fonts are shared across jobs or tenants.
    pub fn render_isolated(
        &self,
        input: &RenderInput,
        options: &RenderOptions,
    ) -> Result<RenderOutput, RenderError> {
        self.run_pipeline(input, options, true, true, &mut None)
    }

    /// Measures a single render. Disabling the per-document width cache provides a
    /// comparison with identical rendering options and an unchanged PDF contract.
    pub fn render_profiled(
        &self,
        input: &RenderInput,
        options: &RenderOptions,
        measurement_cache: bool,
    ) -> Result<(RenderOutput, RenderProfile), RenderError> {
        let mut profile = Some(RenderProfile::default());
        let output = self.run_pipeline(input, options, measurement_cache, false, &mut profile)?;
        Ok((output, profile.expect("profiling was enabled")))
    }

    fn run_pipeline(
        &self,
        input: &RenderInput,
        options: &RenderOptions,
        measurement_cache: bool,
        force_isolated_cache: bool,
        profile: &mut Option<RenderProfile>,
    ) -> Result<RenderOutput, RenderError> {
        let cancel = CancelToken::with_shared_and_deadline(
            options.cancel_token.as_ref(),
            options.limits.deadline_ms,
        );
        cancel.check(PipelineStage::Input)?;

        let isolated_cache;
        let active_cache = if force_isolated_cache || options.tenant_id.is_some() {
            isolated_cache = AssetCache::default();
            &isolated_cache
        } else {
            &self.cache
        };

        let mut diagnostics = Vec::new();
        let mut stages_executed = vec![PipelineStage::Input, PipelineStage::Parsing];

        cancel.check(PipelineStage::Parsing)?;
        let parsed = timed(profile, PipelineStage::Parsing, || {
            parse::parse_input(input, &options.limits)
        })?;

        cancel.check(PipelineStage::Normalization)?;
        stages_executed.push(PipelineStage::Normalization);
        let normalized = timed(profile, PipelineStage::Normalization, || {
            normalize::normalize_dom_with_cache(
                &parsed,
                &options.limits,
                options.resolver.as_ref(),
                active_cache,
                &mut diagnostics,
            )
        })?;

        cancel.check(PipelineStage::Styles)?;
        stages_executed.push(PipelineStage::Styles);
        let styled = timed(profile, PipelineStage::Styles, || {
            styles::resolve_styles_with_cache(
                &normalized,
                &options.page,
                options.mode,
                &options.limits,
                options.resolver.as_ref(),
                active_cache,
                &mut diagnostics,
            )
        })?;

        let effective_fonts = if styled.custom_fonts.is_empty() {
            self.fonts.clone()
        } else {
            self.fonts.with_extra_faces(styled.custom_fonts.clone())
        };

        cancel.check(PipelineStage::Layout)?;
        stages_executed.push(PipelineStage::Layout);
        let mut text_work =
            layout::TextWork::new(&effective_fonts, measurement_cache, profile.is_some());
        let layout = timed(profile, PipelineStage::Layout, || {
            layout::layout_with_text_work(
                &styled,
                &options.page,
                options.mode,
                &options.limits,
                &mut diagnostics,
                &mut text_work,
            )
        })?;
        if let Some(profile) = profile {
            profile.text = text_work.metrics;
        }
        drop(text_work);

        cancel.check(PipelineStage::Fragmentation)?;
        stages_executed.push(PipelineStage::Fragmentation);
        let paginated = timed(profile, PipelineStage::Fragmentation, || {
            fragment::paginate_document(
                &layout,
                &effective_fonts,
                options.mode,
                &options.limits,
                &mut diagnostics,
            )
        })?;

        cancel.check(PipelineStage::Drawing)?;
        stages_executed.push(PipelineStage::Drawing);
        let display_list = timed(profile, PipelineStage::Drawing, || {
            draw::build_display_list(&paginated, &options.page)
        });

        cancel.check(PipelineStage::Serialization)?;
        stages_executed.push(PipelineStage::Serialization);
        let pdf = timed(profile, PipelineStage::Serialization, || {
            pdf::serialize_pdf(
                &display_list,
                &effective_fonts,
                options.clock,
                &options.limits,
            )
        })?;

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
