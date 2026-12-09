//! Structured diagnostics, error codes, and the M1 capability coverage matrix.

use std::error::Error;
use std::fmt;

/// Pipeline stages in execution order.
#[derive(Debug, Clone, Copy, Eq, PartialEq, Ord, PartialOrd, Hash)]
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
#[derive(Debug, Clone, Copy, Eq, PartialEq, Ord, PartialOrd, Hash)]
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
#[derive(Debug, Clone, Eq, PartialEq)]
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
#[derive(Debug, Clone, Eq, PartialEq)]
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
#[derive(Debug, Clone, Copy, Eq, PartialEq, Ord, PartialOrd, Hash)]
pub enum ErrorCode {
    InvalidEncoding,
    IoError,
    ResourceDenied,
    LimitExceeded,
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
#[derive(Debug, Clone, Copy, Default, Eq, PartialEq)]
pub enum CompatibilityMode {
    /// Fail closed on any Error or layout-affecting Unsupported diagnostic.
    #[default]
    Strict,
    /// Record Unsupported diagnostics and continue rendering when safe.
    BestEffort,
}

/// Structured rendering failure with stage, error code, optional location, and diagnostics.
#[derive(Debug, Clone, Eq, PartialEq)]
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
#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub enum CoverageStatus {
    Supported,
    Partial,
    IgnoredByStandard,
    PlannedLaterMilestone,
}

/// Machine-readable row in the engine coverage matrix.
#[derive(Debug, Clone, Copy, Eq, PartialEq)]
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
            milestone: "M1",
            notes: "html, head, meta[charset], title, style, body, p, div, h1-h6, span, strong, b, em, i, code, pre, br, section, article, main, header, footer",
        },
        CoverageEntry {
            category: "html",
            feature: "tables-structural-inventory",
            status: CoverageStatus::Supported,
            milestone: "M2",
            notes: "table, colgroup, col, thead, tbody, tfoot, tr, th, td with style/class/id; colspan/rowspan>1 and caption remain planned",
        },
        CoverageEntry {
            category: "html",
            feature: "images-svg-forms-scripts",
            status: CoverageStatus::PlannedLaterMilestone,
            milestone: "M4/M8",
            notes: "Classified as Unsupported; rejected in Strict mode",
        },
        CoverageEntry {
            category: "css",
            feature: "typography-and-block-margins",
            status: CoverageStatus::Supported,
            milestone: "M1/M2",
            notes: "font shorthand, font-family, font-size, font-weight, font-style, line-height, white-space, text-align, color, margin*, direction:ltr",
        },
        CoverageEntry {
            category: "css",
            feature: "box-model-tables-and-paged-media",
            status: CoverageStatus::Supported,
            milestone: "M2",
            notes: "box-sizing, width, height, padding*, background/background-color, solid borders, border-collapse, table-layout, vertical-align, break-after/inside:auto|avoid, @page size/margin/@top-*/@bottom-* with counter(page)/counter(pages)",
        },
        CoverageEntry {
            category: "css",
            feature: "selectors-universal-type-class-id",
            status: CoverageStatus::Supported,
            milestone: "M1",
            notes: "*, type, .class, #id, selector lists, inline style, cascade specificity and inheritance",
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
            feature: "page-break-boundaries-and-adjacent-selector",
            status: CoverageStatus::Supported,
            milestone: "M3",
            notes: "Forced and avoided page boundaries between blocks and body rows, break-inside avoidance for blocks and tables, legacy page-break aliases, and one adjacent sibling combinator",
        },
        CoverageEntry {
            category: "css",
            feature: "multipage-fixed-layout-tables",
            status: CoverageStatus::Supported,
            milestone: "M3",
            notes: "Table headers repeat and oversized body rows split between cell lines. Headers or indivisible lines that cannot fit return an error. The long-table fidelity gate compares both fixtures with WeasyPrint",
        },
        CoverageEntry {
            category: "css",
            feature: "orphans-widows-flex-grid-columns",
            status: CoverageStatus::PlannedLaterMilestone,
            milestone: "After M3",
            notes: "Orphans/widows, flex, grid and columns are unsupported",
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
            status: CoverageStatus::PlannedLaterMilestone,
            milestone: "M8",
            notes: "RTL scripts and bidi controls diagnosed as Unsupported referencing M8",
        },
        CoverageEntry {
            category: "pdf",
            feature: "embedded-truetype-and-tounicode",
            status: CoverageStatus::Supported,
            milestone: "M1/M2",
            notes: "PDF 1.7, vector fills/strokes (re f, m l S), Type0/CIDFontType2 Identity-H, FlateDecode FontFile2 and content streams, ToUnicode CMap",
        },
        CoverageEntry {
            category: "security",
            feature: "deny-external-resources-and-limits",
            status: CoverageStatus::Supported,
            milestone: "M1",
            notes: "DenyAllResolver default, AuthorizedFileResolver allowlist, bounded input/DOM/CSS/pages/glyphs/PDF, fixed clock",
        },
    ]
}
