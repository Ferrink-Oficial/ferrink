//! Input representation, page geometry, limits, deterministic clock, and resource security.

use std::collections::BTreeMap;
use std::error::Error;
use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use crate::diagnostics::{CompatibilityMode, ErrorCode, PipelineStage, RenderError};

/// Explicit or automatic character encoding for HTML inputs.
#[derive(Debug, Clone, Copy, Default, Eq, PartialEq)]
pub enum InputEncoding {
    /// Detect BOM, `<meta charset>`, or validate strict UTF-8.
    #[default]
    Auto,
    Utf8,
    Utf16Le,
    Utf16Be,
    Windows1252,
    Iso88591,
}

/// Caller-supplied HTML document input.
#[derive(Debug, Clone, Eq, PartialEq)]
pub enum RenderInput {
    HtmlBytes {
        bytes: Vec<u8>,
        encoding: Option<InputEncoding>,
        base_uri: Option<String>,
    },
    /// File explicitly authorized by the caller.
    HtmlFile {
        path: PathBuf,
        encoding: Option<InputEncoding>,
    },
}

impl RenderInput {
    pub fn from_bytes(bytes: impl Into<Vec<u8>>) -> Self {
        Self::HtmlBytes {
            bytes: bytes.into(),
            encoding: None,
            base_uri: None,
        }
    }

    pub fn from_file(path: impl Into<PathBuf>) -> Self {
        Self::HtmlFile {
            path: path.into(),
            encoding: None,
        }
    }

    pub fn with_encoding(mut self, enc: InputEncoding) -> Self {
        match &mut self {
            Self::HtmlBytes { encoding, .. } | Self::HtmlFile { encoding, .. } => {
                *encoding = Some(enc);
            }
        }
        self
    }

    pub fn with_base_uri(mut self, uri: impl Into<String>) -> Self {
        if let Self::HtmlBytes { base_uri, .. } = &mut self {
            *base_uri = Some(uri.into());
        }
        self
    }
}

/// Physical page dimensions in PostScript points (1 pt = 1/72 in).
///
/// `@page size: auto` uses this configured size; `portrait` and `landscape`
/// orient it. Explicit CSS page sizes override it for the document.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PageSize {
    pub width_pt: f32,
    pub height_pt: f32,
}

impl PageSize {
    pub const A4: Self = Self {
        width_pt: 595.0,
        height_pt: 842.0,
    };

    pub const LETTER: Self = Self {
        width_pt: 612.0,
        height_pt: 792.0,
    };

    pub const fn custom(width_pt: f32, height_pt: f32) -> Self {
        Self {
            width_pt,
            height_pt,
        }
    }
}

impl Default for PageSize {
    fn default() -> Self {
        Self::A4
    }
}

/// Page margins in points.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Margins {
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
    pub left: f32,
}

impl Margins {
    pub const fn uniform(pt: f32) -> Self {
        Self {
            top: pt,
            right: pt,
            bottom: pt,
            left: pt,
        }
    }
}

impl Default for Margins {
    fn default() -> Self {
        Self::uniform(42.0)
    }
}

/// Optional PDF print geometry in points. Artwork is not extended into the bleed area.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct PrintOptions {
    /// Uniform bleed around the trim edge, from 0 to 144 points inclusive.
    pub bleed_pt: f32,
    /// Draw black crop marks outside the bleed area on every page.
    pub crop_marks: bool,
}

/// Page configuration and initial document metadata.
#[derive(Debug, Clone, PartialEq)]
pub struct PageOptions {
    pub size: PageSize,
    pub print: PrintOptions,
    pub margins: Margins,
    pub default_font_family: Vec<String>,
    pub default_font_size_pt: f32,
    pub default_line_height: Option<f32>,
    pub title: Option<String>,
    pub author: Option<String>,
    pub subject: Option<String>,
    pub keywords: Vec<String>,
    pub generate_bookmarks: bool,
    pub creator: String,
}

impl Default for PageOptions {
    fn default() -> Self {
        Self {
            size: PageSize::A4,
            print: PrintOptions::default(),
            margins: Margins::default(),
            default_font_family: vec!["sans-serif".to_string()],
            default_font_size_pt: 10.0,
            default_line_height: Some(1.4),
            title: None,
            author: None,
            subject: None,
            keywords: Vec::new(),
            generate_bookmarks: true,
            creator: "Ferrink (render-core)".to_string(),
        }
    }
}

/// Deterministic UTC timestamp used for PDF `/CreationDate` and `/ModDate`.
#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub struct PdfTimestamp {
    pub year: u16,
    pub month: u8,
    pub day: u8,
    pub hour: u8,
    pub minute: u8,
    pub second: u8,
}

impl PdfTimestamp {
    pub const FIXED_DEFAULT: Self = Self {
        year: 2026,
        month: 1,
        day: 1,
        hour: 0,
        minute: 0,
        second: 0,
    };

    pub fn format_pdf_date(self) -> String {
        format!(
            "D:{:04}{:02}{:02}{:02}{:02}{:02}Z",
            self.year, self.month, self.day, self.hour, self.minute, self.second
        )
    }
}

impl Default for PdfTimestamp {
    fn default() -> Self {
        Self::FIXED_DEFAULT
    }
}

/// Explicit cooperative resource and complexity limits for every render call.
#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub struct RenderLimits {
    pub max_input_bytes: usize,
    pub max_dom_nodes: usize,
    pub max_dom_depth: usize,
    pub max_css_bytes: usize,
    pub max_pages: usize,
    /// Maximum output glyphs, including repeated table headers and page margin text.
    pub max_glyphs: usize,
    pub max_pdf_bytes: usize,
    pub max_resource_bytes: usize,
    pub max_image_pixels: usize,
    pub max_decoded_image_bytes: usize,
    pub max_images: usize,
    pub max_fonts: usize,
    pub max_svg_nodes: usize,
    /// Maximum cells (`rows * columns`) allocated in a table occupancy grid.
    pub max_table_cells: usize,
    /// Optional cooperative wall-clock deadline in milliseconds.
    pub deadline_ms: Option<u64>,
}

impl Default for RenderLimits {
    fn default() -> Self {
        Self {
            max_input_bytes: 16 * 1024 * 1024,
            max_dom_nodes: 200_000,
            max_dom_depth: 256,
            max_css_bytes: 2 * 1024 * 1024,
            max_pages: 1_000,
            max_glyphs: 2_000_000,
            max_pdf_bytes: 128 * 1024 * 1024,
            max_resource_bytes: 4 * 1024 * 1024,
            max_image_pixels: 25_000_000,
            max_decoded_image_bytes: 64 * 1024 * 1024,
            max_images: 1_000,
            max_fonts: 64,
            max_svg_nodes: 50_000,
            max_table_cells: 200_000,
            deadline_ms: None,
        }
    }
}

/// Cooperative cancellation and wall-clock deadline token for rendering jobs.
#[derive(Debug, Clone, Default)]
pub struct CancelToken {
    cancelled: Arc<AtomicBool>,
    deadline: Option<Instant>,
}

impl CancelToken {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_deadline(duration: Duration) -> Self {
        Self {
            cancelled: Arc::new(AtomicBool::new(false)),
            deadline: Instant::now().checked_add(duration),
        }
    }

    pub fn with_deadline_ms(deadline_ms: Option<u64>) -> Self {
        match deadline_ms {
            Some(ms) => Self::with_deadline(Duration::from_millis(ms)),
            None => Self::new(),
        }
    }

    pub fn with_shared_and_deadline(shared: Option<&Self>, deadline_ms: Option<u64>) -> Self {
        let cancelled = shared
            .map(|token| Arc::clone(&token.cancelled))
            .unwrap_or_else(|| Arc::new(AtomicBool::new(false)));
        let token_deadline = shared.and_then(|token| token.deadline);
        let limit_deadline =
            deadline_ms.and_then(|ms| Instant::now().checked_add(Duration::from_millis(ms)));
        let deadline = match (token_deadline, limit_deadline) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        };
        Self {
            cancelled,
            deadline,
        }
    }

    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::SeqCst);
    }

    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::SeqCst)
    }

    pub fn is_expired(&self) -> bool {
        self.deadline.is_some_and(|d| Instant::now() >= d)
    }

    /// Returns `Err(RenderError)` with `Cancelled` or `DeadlineExceeded` if triggered.
    pub fn check(&self, stage: PipelineStage) -> Result<(), RenderError> {
        if self.is_cancelled() {
            return Err(RenderError::new(
                ErrorCode::Cancelled,
                stage,
                "render cancelled by caller",
                Vec::new(),
            ));
        }
        if self.is_expired() {
            return Err(RenderError::new(
                ErrorCode::DeadlineExceeded,
                stage,
                "render exceeded configured deadline",
                Vec::new(),
            ));
        }
        Ok(())
    }
}

/// Resource resolution error returned by a [`ResourceResolver`].
#[derive(Debug, Clone, Eq, PartialEq)]
pub enum ResourceError {
    Denied(String),
    NotFound(String),
    LimitExceeded(String),
    Io(String),
}

impl fmt::Display for ResourceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Denied(msg) => write!(f, "resource denied: {msg}"),
            Self::NotFound(msg) => write!(f, "resource not found: {msg}"),
            Self::LimitExceeded(msg) => write!(f, "resource limit exceeded: {msg}"),
            Self::Io(msg) => write!(f, "resource I/O error: {msg}"),
        }
    }
}

impl Error for ResourceError {}

/// Controlled resolver for secondary resources referenced by HTML/CSS.
pub trait ResourceResolver: Send + Sync {
    fn resolve(&self, uri: &str, max_bytes: usize) -> Result<Vec<u8>, ResourceError>;
}

/// Default resolver that denies every external resource without accessing disk or network.
#[derive(Debug, Default, Clone, Copy)]
pub struct DenyAllResolver;

impl ResourceResolver for DenyAllResolver {
    fn resolve(&self, uri: &str, _max_bytes: usize) -> Result<Vec<u8>, ResourceError> {
        Err(ResourceError::Denied(format!(
            "external resource access is denied by default: {}",
            crate::security::sanitize_uri_for_log(uri)
        )))
    }
}

/// Resolver that permits only caller-authorized canonical file paths or directories.
#[derive(Debug, Default, Clone)]
pub struct AuthorizedFileResolver {
    allowed_files: Vec<PathBuf>,
    base_dir: Option<PathBuf>,
    allow_directory: bool,
}

impl AuthorizedFileResolver {
    pub fn new(base_dir: Option<PathBuf>, allowed_files: Vec<PathBuf>) -> Self {
        let canonical_base = base_dir.and_then(|p| fs::canonicalize(p).ok());
        let canonical_files = allowed_files
            .into_iter()
            .filter_map(|p| fs::canonicalize(p).ok())
            .collect();
        Self {
            allowed_files: canonical_files,
            base_dir: canonical_base,
            allow_directory: false,
        }
    }

    /// Permits canonicalized regular files strictly contained within `base_dir`,
    /// blocking directory traversal (`..`) and symlinks that escape `base_dir`.
    pub fn with_directory(base_dir: PathBuf) -> Self {
        let canonical_base = fs::canonicalize(base_dir).ok();
        Self {
            allowed_files: Vec::new(),
            base_dir: canonical_base,
            allow_directory: true,
        }
    }
}

impl ResourceResolver for AuthorizedFileResolver {
    fn resolve(&self, uri: &str, max_bytes: usize) -> Result<Vec<u8>, ResourceError> {
        let safe_uri = crate::security::sanitize_uri_for_log(uri);
        let rel = crate::security::validate_file_uri_input(uri)?;
        let candidate = Path::new(rel);
        let joined = if candidate.is_absolute() {
            candidate.to_path_buf()
        } else if let Some(base) = &self.base_dir {
            base.join(candidate)
        } else {
            return Err(ResourceError::Denied(format!(
                "relative path without authorized base directory: {safe_uri}"
            )));
        };
        let canonical = fs::canonicalize(&joined)
            .map_err(|e| ResourceError::NotFound(format!("{safe_uri}: {e}")))?;
        let in_allowed_file = self
            .allowed_files
            .iter()
            .any(|allowed| allowed == &canonical);
        let in_allowed_dir = self.allow_directory
            && self
                .base_dir
                .as_ref()
                .is_some_and(|base| canonical.starts_with(base));
        if !in_allowed_file && !in_allowed_dir {
            return Err(ResourceError::Denied(format!(
                "path is not in caller allowlist: {safe_uri}"
            )));
        }
        use std::io::Read;
        let file = fs::File::open(&canonical)
            .map_err(|e| ResourceError::Io(format!("{safe_uri}: {e}")))?;
        let meta = file
            .metadata()
            .map_err(|e| ResourceError::Io(format!("{safe_uri}: {e}")))?;
        if !meta.is_file() {
            return Err(ResourceError::Denied(format!(
                "authorized resource must be a regular file: {safe_uri}"
            )));
        }
        if meta.len() > max_bytes as u64 {
            return Err(ResourceError::LimitExceeded(format!(
                "{safe_uri} exceeds {max_bytes} bytes"
            )));
        }
        let mut buf = Vec::new();
        file.take((max_bytes as u64).saturating_add(1))
            .read_to_end(&mut buf)
            .map_err(|e| ResourceError::Io(format!("{safe_uri}: {e}")))?;
        if buf.len() > max_bytes {
            return Err(ResourceError::LimitExceeded(format!(
                "{safe_uri} exceeds {max_bytes} bytes"
            )));
        }
        Ok(buf)
    }
}

/// Deterministic in-memory resolver for tests and sandboxed callers.
#[derive(Debug, Default, Clone)]
pub struct MemoryResolver {
    entries: BTreeMap<String, Vec<u8>>,
}

impl MemoryResolver {
    pub fn new(entries: BTreeMap<String, Vec<u8>>) -> Self {
        Self { entries }
    }
}

impl ResourceResolver for MemoryResolver {
    fn resolve(&self, uri: &str, max_bytes: usize) -> Result<Vec<u8>, ResourceError> {
        let bytes = self
            .entries
            .get(uri)
            .ok_or_else(|| ResourceError::NotFound(format!("missing resource: {uri}")))?;
        if bytes.len() > max_bytes {
            return Err(ResourceError::LimitExceeded(format!(
                "{uri} exceeds {max_bytes} bytes"
            )));
        }
        Ok(bytes.clone())
    }
}

/// Options governing a single render invocation.
/// Relationship of an embedded XML file to the PDF document.
#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub enum XmlRelationship {
    Source,
    Data,
    Alternative,
    Supplement,
}

/// Opaque XML bytes to embed. The caller must validate the XML and fiscal profile.
#[derive(Debug, Clone)]
pub struct XmlAttachment {
    /// Plain ASCII filename ending in `.xml`, without path separators.
    pub filename: String,
    pub bytes: Vec<u8>,
    pub relationship: XmlRelationship,
}

#[derive(Clone)]
pub struct RenderOptions {
    pub page: PageOptions,
    pub mode: CompatibilityMode,
    pub limits: RenderLimits,
    pub clock: PdfTimestamp,
    pub locale: String,
    pub resolver: Arc<dyn ResourceResolver>,
    /// Optional cooperative cancellation token.
    pub cancel_token: Option<CancelToken>,
    /// Optional tenant/job identifier; when set, asset caching is isolated from shared cache.
    pub tenant_id: Option<String>,
    /// When enabled, strips volatile PDF timestamps, normalizes producer/creator metadata,
    /// embeds deterministic TrueType subsets (even if `subset_fonts` is `false`), and derives
    /// `/ID` from SHA-256 of the body.
    pub deterministic: bool,
    /// Embed deterministic TrueType font subsets containing only used glyphs and composite
    /// dependencies (default: `true`). Non-TrueType or malformed fonts fall back to full embedding.
    pub subset_fonts: bool,
    /// Restricted tagged text candidate requiring external PDF/UA-1 validation.
    pub pdfua1_candidate: bool,
    /// Execute trusted inline classic scripts in a fresh QuickJS runtime.
    #[cfg(feature = "javascript")]
    pub javascript: bool,
    /// Optional XML attachment; does not enable or claim PDF/A or fiscal conformance.
    pub xml_attachment: Option<XmlAttachment>,
    /// Request PDF/A-3b candidate metadata and output intent using caller-supplied ICC bytes.
    /// This does not establish conformance; validate each output independently.
    pub pdfa3b_rgb_icc: Option<Vec<u8>>,
    /// Request PDF/A-3b identification for external validation. Requires an RGB ICC profile.
    pub pdfa3b_identification: bool,
}

impl Default for RenderOptions {
    fn default() -> Self {
        Self {
            page: PageOptions::default(),
            mode: CompatibilityMode::Strict,
            limits: RenderLimits::default(),
            clock: PdfTimestamp::FIXED_DEFAULT,
            locale: "en-US".to_string(),
            resolver: Arc::new(DenyAllResolver),
            cancel_token: None,
            tenant_id: None,
            deterministic: false,
            subset_fonts: true,
            pdfua1_candidate: false,
            #[cfg(feature = "javascript")]
            javascript: false,
            xml_attachment: None,
            pdfa3b_rgb_icc: None,
            pdfa3b_identification: false,
        }
    }
}

impl fmt::Debug for RenderOptions {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RenderOptions")
            .field("page", &self.page)
            .field("mode", &self.mode)
            .field("limits", &self.limits)
            .field("clock", &self.clock)
            .field("locale", &self.locale)
            .field("tenant_id", &self.tenant_id)
            .field("deterministic", &self.deterministic)
            .field("subset_fonts", &self.subset_fonts)
            .field(
                "xml_attachment",
                &self.xml_attachment.as_ref().map(|a| &a.filename),
            )
            .finish_non_exhaustive()
    }
}
