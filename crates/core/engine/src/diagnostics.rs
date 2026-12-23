//! Structured diagnostics, error codes, and the M1 capability coverage matrix.

use std::error::Error;
use std::fmt;

use serde::{Deserialize, Serialize};

/// Pipeline stages in execution order.
#[derive(Debug, Clone, Copy, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum PipelineStage {
    Input,
    Parsing,
    Normalization,
    Styles,
    Layout,
    Fragmentation,
    Drawing,
    Serialization,
}

impl PipelineStage {
    pub const ALL: [PipelineStage; 8] = [
        PipelineStage::Input,
        PipelineStage::Parsing,
        PipelineStage::Normalization,
        PipelineStage::Styles,
        PipelineStage::Layout,
        PipelineStage::Fragmentation,
        PipelineStage::Drawing,
        PipelineStage::Serialization,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Input => "input",
            Self::Parsing => "parsing",
            Self::Normalization => "normalization",
            Self::Styles => "styles",
            Self::Layout => "layout",
            Self::Fragmentation => "fragmentation",
            Self::Drawing => "drawing",
            Self::Serialization => "serialization",
        }
    }
}

impl fmt::Display for PipelineStage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Classification of a feature or input condition encountered during rendering.
#[derive(Debug, Clone, Copy, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum DiagnosticKind {
    /// Feature is supported and active in M1.
    Supported,
    /// Invalid or unknown CSS ignored per W3C CSS specification rules.
    IgnoredByStandard,
    /// Valid web-platform feature or input not yet implemented in M1.
    Unsupported,
    /// Hard input, encoding, resource, limit, or structural failure.
    Error,
}

impl fmt::Display for DiagnosticKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let label = match self {
            Self::Supported => "supported",
            Self::IgnoredByStandard => "ignored-by-standard",
            Self::Unsupported => "unsupported",
            Self::Error => "error",
        };
        f.write_str(label)
    }
}

/// Optional source location for diagnostics.
#[derive(Debug, Clone, Eq, PartialEq, Serialize, Deserialize)]
pub struct SourceLocation {
    pub line: usize,
    pub column: usize,
    pub byte_offset: Option<usize>,
    pub source: Option<String>,
}

impl SourceLocation {
    pub fn new(line: usize, column: usize) -> Self {
        Self {
            line,
            column,
            byte_offset: None,
            source: None,
        }
    }

    pub fn with_source(mut self, source: impl Into<String>) -> Self {
        self.source = Some(source.into());
        self
    }

    pub fn with_offset(mut self, byte_offset: usize) -> Self {
        self.byte_offset = Some(byte_offset);
        self
    }
}

impl fmt::Display for SourceLocation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if let Some(source) = &self.source {
            write!(f, "{source}:{}:{}", self.line, self.column)
        } else {
            write!(f, "{}:{}", self.line, self.column)
        }
    }
}

/// Diagnostic emitted by a pipeline stage.
#[derive(Debug, Clone, Eq, PartialEq, Serialize, Deserialize)]
pub struct Diagnostic {
    pub kind: DiagnosticKind,
    pub code: String,
    pub stage: PipelineStage,
    pub feature: String,
    pub message: String,
    pub location: Option<SourceLocation>,
    pub affects_layout: bool,
}

impl Diagnostic {
    pub fn new(
        kind: DiagnosticKind,
        code: impl Into<String>,
        stage: PipelineStage,
        feature: impl Into<String>,
        message: impl Into<String>,
    ) -> Self {
        Self {
            kind,
            code: code.into(),
            stage,
            feature: feature.into(),
            message: message.into(),
            location: None,
            affects_layout: matches!(kind, DiagnosticKind::Unsupported | DiagnosticKind::Error),
        }
    }

    pub fn with_location(mut self, location: Option<SourceLocation>) -> Self {
        self.location = location;
        self
    }

    pub fn with_affects_layout(mut self, affects_layout: bool) -> Self {
        self.affects_layout = affects_layout;
        self
    }
}

impl fmt::Display for Diagnostic {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "[{}][{}][{}] {}",
            self.stage, self.kind, self.code, self.message
        )?;
        if let Some(loc) = &self.location {
            write!(f, " ({loc})")?;
        }
        Ok(())
    }
}

/// Typed error codes returned by the rendering facade.
#[derive(Debug, Clone, Copy, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum ErrorCode {
    InvalidEncoding,
    IoError,
    ResourceDenied,
    LimitExceeded,
    DeadlineExceeded,
    Cancelled,
    UnsupportedFeature,
    MissingGlyph,
    InvalidInput,
    InvalidPdf,
}

impl ErrorCode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::InvalidEncoding => "invalid_encoding",
            Self::IoError => "io_error",
            Self::ResourceDenied => "resource_denied",
            Self::LimitExceeded => "limit_exceeded",
            Self::DeadlineExceeded => "deadline_exceeded",
            Self::Cancelled => "cancelled",
            Self::UnsupportedFeature => "unsupported_feature",
            Self::MissingGlyph => "missing_glyph",
            Self::InvalidInput => "invalid_input",
            Self::InvalidPdf => "invalid_pdf",
        }
    }
}

impl fmt::Display for ErrorCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Policy controlling whether unimplemented layout-affecting features fail closed.
#[derive(Debug, Clone, Copy, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CompatibilityMode {
    /// Fail closed on any Error or layout-affecting Unsupported diagnostic.
    #[default]
    Strict,
    /// Controlled recovery and degradation with structured Unsupported warnings.
    Compatible,
    /// Legacy alias equivalent to [`CompatibilityMode::Compatible`].
    BestEffort,
}

impl CompatibilityMode {
    pub fn is_strict(self) -> bool {
        matches!(self, Self::Strict)
    }
}

/// Structured rendering failure with stage, error code, optional location, and diagnostics.
#[derive(Debug, Clone, Eq, PartialEq, Serialize, Deserialize)]
pub struct RenderError {
    pub code: ErrorCode,
    pub stage: PipelineStage,
    pub message: String,
    pub location: Option<SourceLocation>,
    pub diagnostics: Vec<Diagnostic>,
}

impl RenderError {
    pub fn new(
        code: ErrorCode,
        stage: PipelineStage,
        message: impl Into<String>,
        diagnostics: Vec<Diagnostic>,
    ) -> Self {
        let location = diagnostics.iter().find_map(|d| d.location.clone());
        Self {
            code,
            stage,
            message: message.into(),
            location,
            diagnostics,
        }
    }

    pub fn with_location(mut self, location: Option<SourceLocation>) -> Self {
        self.location = location;
        self
    }
}

impl fmt::Display for RenderError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "[{}:{}] {}", self.stage, self.code, self.message)?;
        if let Some(loc) = &self.location {
            write!(f, " at {loc}")?;
        }
        Ok(())
    }
}

impl Error for RenderError {}

/// Support status for an entry in the documented coverage matrix.
#[derive(Debug, Clone, Copy, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CoverageStatus {
    Supported,
    Partial,
    IgnoredByStandard,
    PlannedLaterMilestone,
}

/// Machine-readable row in the engine coverage matrix.
#[derive(Debug, Clone, Copy, Eq, PartialEq, Serialize)]
pub struct CoverageEntry {
    pub category: &'static str,
    pub feature: &'static str,
    pub status: CoverageStatus,
    pub milestone: &'static str,
    pub notes: &'static str,
}

/// Returns the versioned coverage matrix implemented by `render-core`.
pub fn coverage_matrix() -> &'static [CoverageEntry] {
    &[
        CoverageEntry {
            category: "input",
            feature: "html-bytes-and-file",
            status: CoverageStatus::Supported,
            milestone: "M1",
            notes: "UTF-8, UTF-16LE/BE, Windows-1252, ISO-8859-1, BOM and <meta charset>",
        },
        CoverageEntry {
            category: "html",
            feature: "document-and-text-blocks",
            status: CoverageStatus::Supported,
            milestone: "Native engine",
            notes: "html, head, meta[charset|author|subject|description|keywords], title, style, link[rel=stylesheet], body, p, div, h1-h6, span, strong, b, em, i, code, pre, br, section, article, main, header, footer, aside, nav, address, blockquote, hr, small, sub, sup, u, s, del, mark, ul, ol, li, dl, dt, dd, figure, figcaption, a",
        },
        CoverageEntry {
            category: "html",
            feature: "tables-structural-inventory",
            status: CoverageStatus::Supported,
            milestone: "Native engine",
            notes: "table, caption, colgroup, col, thead, tbody, tfoot, tr, th, td with style/class/id, colspan/rowspan>1 and border-spacing",
        },
        CoverageEntry {
            category: "html",
            feature: "images-and-assets",
            status: CoverageStatus::Supported,
            milestone: "Native engine",
            notes: "<img> PNG/JPEG/SVG decoding, /SMask alpha transparency, intrinsic dimensions and aspect ratio, relative paths under AuthorizedFileResolver, content-addressed AssetCache, @font-face rules, DenyAllResolver default",
        },
        CoverageEntry {
            category: "html",
            feature: "vector-svg",
            status: CoverageStatus::Supported,
            milestone: "Native engine",
            notes: "Inline <svg> and external SVG images: shapes (rect, circle, ellipse, line, polyline, polygon), paths (M/L/H/V/C/S/Q/T/A/Z), transforms, clipPath, linearGradient/radialGradient, <use>, and vector text/tspan",
        },
        CoverageEntry {
            category: "html",
            feature: "forms-canvas-media-scripts",
            status: CoverageStatus::PlannedLaterMilestone,
            milestone: "Planned",
            notes: "Classified as Unsupported; interactive forms, canvas, video/audio and scripts are rejected in default Strict mode. Trusted inline classic scripts require the javascript feature and explicit opt-in",
        },
        CoverageEntry {
            category: "css",
            feature: "typography-and-block-margins",
            status: CoverageStatus::Supported,
            milestone: "Native engine",
            notes: "font shorthand, font-family, font-size, font-weight, font-style (native italic and synthetic oblique), text-decoration, text-transform, letter-spacing, text-indent, vertical-align: sub|super, line-height, white-space, text-align (left|center|right|justify|start|end), color, margin*, opacity, direction: ltr|rtl",
        },
        CoverageEntry {
            category: "css",
            feature: "box-model-tables-columns-and-paged-media",
            status: CoverageStatus::Supported,
            milestone: "Native engine",
            notes: "box-sizing, display: block|inline|inline-block|list-item|table|none, width, height, padding*, background/background-color, solid/dashed/dotted/double borders, border-radius, border-collapse, border-spacing, table-layout, vertical-align, orphans/widows, column-count/column-width/column-gap/column-rule, break-before/after/inside:auto|avoid|page, @page size/margin/@top-*/@bottom-* with counter(page)/counter(pages) and @page :first counter-reset: page (0..2147483647)",
        },
        CoverageEntry {
            category: "css",
            feature: "selectors-combinators-and-pseudo-classes",
            status: CoverageStatus::Supported,
            milestone: "Native engine",
            notes: "*, type, .class, #id, selector lists, combinators (descendant, >, +, ~), attribute selectors (=, ~=, |=, ^=, $=, *=), :first-child, :last-child, :only-child, :nth-child, :empty, inline style, cascade specificity and inheritance",
        },
        CoverageEntry {
            category: "css",
            feature: "unknown-properties-and-invalid-values",
            status: CoverageStatus::IgnoredByStandard,
            milestone: "M1",
            notes: "Diagnosed as IgnoredByStandard without failing Strict mode",
        },
        CoverageEntry {
            category: "css",
            feature: "facing-page-margins",
            status: CoverageStatus::Supported,
            milestone: "M9",
            notes: "@page :left (even) and :right (odd) with explicit absolute margin-left and margin-right preserving the base width, LTR page progression only",
        },
        CoverageEntry {
            category: "css",
            feature: "page-break-boundaries-and-adjacent-selector",
            status: CoverageStatus::Supported,
            milestone: "Native engine",
            notes: "Forced and avoided page boundaries between blocks and body rows, orphans/widows line preservation, break-inside avoidance for blocks, containers and tables, legacy page-break aliases, and CSS combinators",
        },
        CoverageEntry {
            category: "css",
            feature: "multipage-fixed-layout-tables",
            status: CoverageStatus::Supported,
            milestone: "Native engine",
            notes: "Table headers repeat, caption stays with table, rowspan/colspan grid sections and oversized body rows split between cell lines. Headers or indivisible lines that cannot fit return an error",
        },
        CoverageEntry {
            category: "css",
            feature: "relative-body-blocks",
            status: CoverageStatus::Supported,
            milestone: "M8",
            notes: "Direct body blocks with inline content only. Physical auto or absolute-length offsets translate each fragment without reflow. Nested blocks, columns and absolute positioning remain unsupported. Fixed positioning supports only undecorated direct body div text with explicit left and top, fitting one content-area line.",
        },
        CoverageEntry {
            category: "css",
            feature: "flex-row-fixed",
            status: CoverageStatus::Supported,
            milestone: "M8",
            notes: "Explicit row direction, fixed text blocks, optional wrapping and atomic lines",
        },
        CoverageEntry {
            category: "css",
            feature: "flex-column",
            status: CoverageStatus::Supported,
            milestone: "M8",
            notes: "Explicit display:flex and flex-direction:column in one rule, auto-sized leaf block items, absolute gap and page breaks",
        },
        CoverageEntry {
            category: "css",
            feature: "grid-equal-tracks",
            status: CoverageStatus::Supported,
            milestone: "M8",
            notes: "Two to eight literal 1fr tracks, auto-sized leaf blocks and atomic rows",
        },
        CoverageEntry {
            category: "css",
            feature: "flex-and-grid-layout",
            status: CoverageStatus::PlannedLaterMilestone,
            milestone: "Planned",
            notes: "Flexible sizing, column wrapping and general Grid placement remain unsupported and fail closed in Strict mode",
        },
        CoverageEntry {
            category: "text",
            feature: "shaping-kerning-ligatures-linebreak",
            status: CoverageStatus::Supported,
            milestone: "M1",
            notes: "harfrust OpenType shaping, UAX #14 line breaking, NFC/NFD combining, multi-font glyph fallback",
        },
        CoverageEntry {
            category: "text",
            feature: "bidi-rtl-scripts",
            status: CoverageStatus::Supported,
            milestone: "M4",
            notes: "UAX #9 visual run reordering via unicode-bidi, harfrust RTL shaping (Arabic contextual joining/ligatures), HTML dir=\"ltr|rtl|auto\", CSS direction: ltr|rtl, RTL default right alignment, and logical text-align start/end resolved per paragraph; unicode-bidi CSS property and logical box properties remain planned",
        },
        CoverageEntry {
            category: "pdf",
            feature: "embedded-truetype-tounicode-links-outlines-metadata",
            status: CoverageStatus::Supported,
            milestone: "Native engine",
            notes: "PDF 1.7, vector paths/clip/shading/ExtGState, images with /SMask, Type0/CIDFontType2 Identity-H, FlateDecode, ToUnicode CMap, internal #id /Dest and external /URI /Annots, hierarchical /Outlines bookmarks, /Info metadata",
        },
        CoverageEntry {
            category: "pdf",
            feature: "archival-and-accessible-profiles",
            status: CoverageStatus::PlannedLaterMilestone,
            milestone: "Planned",
            notes: "PDF/A and PDF/UA conformance profiles remain planned later",
        },
        CoverageEntry {
            category: "security",
            feature: "deny-external-resources-and-limits",
            status: CoverageStatus::Supported,
            milestone: "Native engine",
            notes: "DenyAllResolver default, AuthorizedFileResolver allowlist and directory scoping, allowed link schemes (#id, https, http, mailto), bounded input/DOM/CSS/SVG/decompressed images/pages/glyphs/PDF, fixed clock",
        },
    ]
}
