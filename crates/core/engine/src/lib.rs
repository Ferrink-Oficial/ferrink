//! Rendering boundary and native M1 HTML-to-PDF engine.

pub mod assets;
pub mod bidi;
pub mod diagnostics;
pub mod draw;
pub mod font_subset;
pub mod fonts;
pub mod fragment;
pub mod inspect;
#[cfg(feature = "javascript")]
mod javascript;
pub mod layout;
pub mod native;
pub mod normalize;
pub mod options;
pub mod parse;
pub mod pdf;
pub mod pdf_structure;
pub mod security;
pub mod semantics;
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
pub use inspect::{
    LayoutBookmark, LayoutDestination, LayoutElementKind, LayoutElementReport, LayoutPageReport,
    LayoutReport, PdfValidationReport, build_layout_report, export_display_list_svgs,
    validate_pdf_structure,
};
pub use layout::{LayoutDocument, TextMetrics};
pub use normalize::NormalizedDocument;
pub use options::{
    AuthorizedFileResolver, CancelToken, DenyAllResolver, InputEncoding, Margins, MemoryResolver,
    PageOptions, PageSize, PdfTimestamp, PrintOptions, RenderInput, RenderLimits, RenderOptions,
    ResourceError, ResourceResolver, XmlAttachment, XmlRelationship,
};
pub use parse::ParsedDom;
pub use pdf_structure::{
    Iso32000Report, StructureFinding, StructureSeverity, validate_pdf_iso32000,
};
pub use security::{HttpPolicy, UrlSecurityPolicy, ValidatedUrl};
pub use styles::{
    BorderCollapse, BorderSide, BorderStyle, BoxSizing, BreakValue, Color, ComputedStyle,
    Dimension, Display, LengthOrPercent, LineHeight, PageMarginBoxStyle, PageMarginContentPart,
    PageStyle, StyledDocument, TableLayout, TextAlign, TextDirection, VerticalAlign, WhiteSpace,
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

/// Production rendering output containing the emitted PDF and diagnostics without retaining
/// intermediate stage structures in memory.
#[derive(Debug, Clone)]
pub struct RenderOutput {
    pub pdf: Pdf,
    pub diagnostics: Vec<Diagnostic>,
}

/// Debug rendering output retaining intermediate representation snapshots across all stages.
#[derive(Debug, Clone)]
pub struct DebugRenderOutput {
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

    /// Runs the full pipeline on a [`RenderInput`] and returns [`RenderOutput`], freeing each
    /// intermediate representation immediately after its consumer stage completes.
    pub fn render(
        &self,
        input: &RenderInput,
        options: &RenderOptions,
    ) -> Result<RenderOutput, RenderError> {
        let (output, _, _, _) =
            self.run_pipeline(input, options, true, false, false, false, false, &mut None)?;
        Ok(output)
    }

    /// Runs with an isolated per-job asset cache.
    pub fn render_isolated(
        &self,
        input: &RenderInput,
        options: &RenderOptions,
    ) -> Result<RenderOutput, RenderError> {
        let (output, _, _, _) =
            self.run_pipeline(input, options, true, true, false, false, false, &mut None)?;
        Ok(output)
    }

    /// Runs the full pipeline while retaining intermediate stage snapshots in [`DebugRenderOutput`]
    /// for inspection and micro/macro IR tests.
    pub fn render_debug(
        &self,
        input: &RenderInput,
        options: &RenderOptions,
    ) -> Result<DebugRenderOutput, RenderError> {
        let (output, artifacts, _, _) =
            self.run_pipeline(input, options, true, false, true, false, false, &mut None)?;
        Ok(DebugRenderOutput {
            pdf: output.pdf,
            diagnostics: output.diagnostics,
            artifacts: artifacts.expect("debug artifacts were enabled"),
        })
    }

    /// Runs the full pipeline and additionally produces a structured [`LayoutReport`] sidecar
    /// (and optional per-page SVG previews derived from the display list) while still dropping
    /// earlier DOM, CSS, and layout trees between stages.
    pub fn render_with_inspection(
        &self,
        input: &RenderInput,
        options: &RenderOptions,
        emit_svg_previews: bool,
    ) -> Result<(RenderOutput, LayoutReport, Vec<String>), RenderError> {
        let (output, _, report, svgs) = self.run_pipeline(
            input,
            options,
            true,
            false,
            false,
            true,
            emit_svg_previews,
            &mut None,
        )?;
        Ok((output, report.expect("layout report was enabled"), svgs))
    }

    /// Computes the structured [`LayoutReport`] without serializing PDF bytes.
    pub fn inspect_layout(
        &self,
        input: &RenderInput,
        options: &RenderOptions,
    ) -> Result<LayoutReport, RenderError> {
        let cancel = CancelToken::with_shared_and_deadline(
            options.cancel_token.as_ref(),
            options.limits.deadline_ms,
        );
        cancel.check(PipelineStage::Input)?;
        let isolated_cache;
        let active_cache = if options.tenant_id.is_some() {
            isolated_cache = AssetCache::default();
            &isolated_cache
        } else {
            &self.cache
        };
        let mut diagnostics = Vec::new();
        cancel.check(PipelineStage::Parsing)?;
        let parsed = parse_document(input, options, &cancel)?;
        cancel.check(PipelineStage::Normalization)?;
        let normalized = normalize::normalize_dom_with_cache(
            &parsed,
            &options.limits,
            options.resolver.as_ref(),
            active_cache,
            &mut diagnostics,
        )?;
        drop(parsed);

        cancel.check(PipelineStage::Styles)?;
        let styled = styles::resolve_styles_with_cache(
            &normalized,
            &options.page,
            options.mode,
            &options.limits,
            options.resolver.as_ref(),
            active_cache,
            &mut diagnostics,
        )?;
        drop(normalized);

        let effective_fonts = if styled.custom_fonts.is_empty() {
            self.fonts.clone()
        } else {
            self.fonts.with_extra_faces(styled.custom_fonts.clone())
        };

        cancel.check(PipelineStage::Layout)?;
        let mut text_work =
            layout::TextWork::new(&effective_fonts, true, false).with_cancel(cancel.clone());
        let layout_doc = layout::layout_with_text_work(
            &styled,
            &options.page,
            options.mode,
            &options.limits,
            &mut diagnostics,
            &mut text_work,
        )?;
        drop(text_work);
        drop(styled);

        cancel.check(PipelineStage::Fragmentation)?;
        let paginated = fragment::paginate_document_with_cancel(
            &layout_doc,
            &effective_fonts,
            options.mode,
            &options.limits,
            Some(&cancel),
            &mut diagnostics,
        )?;
        drop(layout_doc);

        Ok(inspect::build_layout_report(
            &paginated,
            &effective_fonts,
            &diagnostics,
        ))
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
        let (output, _, _, _) = self.run_pipeline(
            input,
            options,
            measurement_cache,
            false,
            false,
            false,
            false,
            &mut profile,
        )?;
        Ok((output, profile.expect("profiling was enabled")))
    }

    #[allow(clippy::too_many_arguments, clippy::type_complexity)]
    fn run_pipeline(
        &self,
        input: &RenderInput,
        options: &RenderOptions,
        measurement_cache: bool,
        force_isolated_cache: bool,
        capture_artifacts: bool,
        capture_layout_report: bool,
        capture_svg_previews: bool,
        profile: &mut Option<RenderProfile>,
    ) -> Result<
        (
            RenderOutput,
            Option<PipelineArtifacts>,
            Option<LayoutReport>,
            Vec<String>,
        ),
        RenderError,
    > {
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
        let mut stages_executed = if capture_artifacts {
            vec![PipelineStage::Input, PipelineStage::Parsing]
        } else {
            Vec::new()
        };

        cancel.check(PipelineStage::Parsing)?;
        let parsed = timed(profile, PipelineStage::Parsing, || {
            parse_document(input, options, &cancel)
        })?;

        cancel.check(PipelineStage::Normalization)?;
        if capture_artifacts {
            stages_executed.push(PipelineStage::Normalization);
        }
        let normalized = timed(profile, PipelineStage::Normalization, || {
            normalize::normalize_dom_with_cache(
                &parsed,
                &options.limits,
                options.resolver.as_ref(),
                active_cache,
                &mut diagnostics,
            )
        })?;
        let ua_source = options
            .pdfua1_candidate
            .then(|| semantics::tagged_source(&parsed))
            .transpose()?;
        let kept_parsed = if capture_artifacts {
            Some(parsed)
        } else {
            drop(parsed);
            None
        };

        cancel.check(PipelineStage::Styles)?;
        if capture_artifacts {
            stages_executed.push(PipelineStage::Styles);
        }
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
        if options.pdfua1_candidate {
            let p = &styled.page_style;
            if [
                &p.top_left,
                &p.top_center,
                &p.top_right,
                &p.bottom_left,
                &p.bottom_center,
                &p.bottom_right,
            ]
            .iter()
            .any(|b| b.is_some())
                || options.page.print.crop_marks
                || options.pdfa3b_rgb_icc.is_some()
                || options.xml_attachment.is_some()
                || !options.mode.is_strict()
            {
                return Err(RenderError::new(
                    ErrorCode::UnsupportedFeature,
                    PipelineStage::Styles,
                    "Tagged text requires strict mode without generated content or attachments",
                    vec![],
                ));
            }
        }
        let kept_normalized = if capture_artifacts {
            Some(normalized)
        } else {
            drop(normalized);
            None
        };

        let effective_fonts = if styled.custom_fonts.is_empty() {
            self.fonts.clone()
        } else {
            self.fonts.with_extra_faces(styled.custom_fonts.clone())
        };

        cancel.check(PipelineStage::Layout)?;
        if capture_artifacts {
            stages_executed.push(PipelineStage::Layout);
        }
        let mut text_work =
            layout::TextWork::new(&effective_fonts, measurement_cache, profile.is_some())
                .with_cancel(cancel.clone());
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
        let kept_styled = if capture_artifacts {
            Some(styled)
        } else {
            drop(styled);
            None
        };

        cancel.check(PipelineStage::Fragmentation)?;
        if capture_artifacts {
            stages_executed.push(PipelineStage::Fragmentation);
        }
        let paginated = timed(profile, PipelineStage::Fragmentation, || {
            fragment::paginate_document_with_cancel(
                &layout,
                &effective_fonts,
                options.mode,
                &options.limits,
                Some(&cancel),
                &mut diagnostics,
            )
        })?;
        let kept_layout = if capture_artifacts {
            Some(layout)
        } else {
            drop(layout);
            None
        };

        cancel.check(PipelineStage::Drawing)?;
        let mut layout_report = if capture_layout_report {
            Some(inspect::build_layout_report(
                &paginated,
                &effective_fonts,
                &diagnostics,
            ))
        } else {
            None
        };

        if capture_artifacts {
            stages_executed.push(PipelineStage::Drawing);
        }
        let display_list = timed(profile, PipelineStage::Drawing, || {
            draw::build_display_list(&paginated, &options.page)
        });
        let kept_paginated = if capture_artifacts {
            Some(paginated)
        } else {
            drop(paginated);
            None
        };

        cancel.check(PipelineStage::Serialization)?;
        let svg_previews = if capture_svg_previews {
            let preview_diagnostics = inspect::svg_preview_diagnostics(&display_list);
            if let Some(report) = &mut layout_report {
                report
                    .diagnostics
                    .extend(preview_diagnostics.iter().cloned());
            }
            diagnostics.extend(preview_diagnostics);
            inspect::export_display_list_svgs(&display_list, &effective_fonts)
        } else {
            Vec::new()
        };

        if capture_artifacts {
            stages_executed.push(PipelineStage::Serialization);
        }
        let pdf = timed(profile, PipelineStage::Serialization, || {
            pdf::serialize_pdf_with_options(
                &display_list,
                &effective_fonts,
                options.clock,
                &options.limits,
                options.deterministic,
                Some(options),
                ua_source.as_ref(),
            )
        })?;

        let artifacts = if capture_artifacts {
            Some(PipelineArtifacts {
                stages_executed,
                parsed: kept_parsed.expect("parsed retained"),
                normalized: kept_normalized.expect("normalized retained"),
                styled: kept_styled.expect("styled retained"),
                layout: kept_layout.expect("layout retained"),
                paginated: kept_paginated.expect("paginated retained"),
                display_list,
            })
        } else {
            drop(display_list);
            None
        };

        Ok((
            RenderOutput { pdf, diagnostics },
            artifacts,
            layout_report,
            svg_previews,
        ))
    }
}

fn parse_document(
    input: &RenderInput,
    options: &RenderOptions,
    _cancel: &CancelToken,
) -> Result<ParsedDom, RenderError> {
    let parsed = parse::parse_input(input, &options.limits)?;
    #[cfg(feature = "javascript")]
    if options.javascript {
        return javascript::execute(parsed, &options.limits, _cancel);
    }
    Ok(parsed)
}
