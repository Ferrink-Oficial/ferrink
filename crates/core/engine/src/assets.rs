//! Safe asset resolution, content-addressed SHA-256 caching, data URIs, and PNG/JPEG decoding.

use std::collections::{HashMap, VecDeque};
use std::fmt;
use std::io::Cursor;
use std::path::Path;
use std::sync::{Arc, Mutex};

use base64::Engine as _;
use sha2::{Digest, Sha256};

use crate::diagnostics::{ErrorCode, PipelineStage, RenderError};
use crate::fonts::FontFaceData;
use crate::options::{RenderLimits, ResourceError, ResourceResolver};

/// 256-bit SHA-256 digest used for content-addressed asset deduplication and caching.
#[derive(Clone, Copy, Eq, PartialEq, Ord, PartialOrd, Hash)]
pub struct ContentHash(pub [u8; 32]);

impl ContentHash {
    pub fn as_bytes(&self) -> &[u8; 32] {
        &self.0
    }
}

impl fmt::Debug for ContentHash {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "ContentHash({self})")
    }
}

impl fmt::Display for ContentHash {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for byte in self.0 {
            write!(f, "{byte:02x}")?;
        }
        Ok(())
    }
}

/// Computes the FIPS 180-4 SHA-256 digest of `data` without copying input bytes.
pub fn sha256(data: &[u8]) -> ContentHash {
    ContentHash(Sha256::digest(data).into())
}

/// Decoded inline `data:` URI payload.
#[derive(Debug, Clone, Eq, PartialEq)]
pub struct DataUri {
    pub mime: String,
    pub bytes: Vec<u8>,
}

/// Parses an RFC 2397 `data:` URI while enforcing `max_bytes`.
pub fn parse_data_uri(uri: &str, max_bytes: usize) -> Result<DataUri, ResourceError> {
    let trimmed = uri.trim();
    let Some(rest) = trimmed
        .strip_prefix("data:")
        .or_else(|| trimmed.strip_prefix("DATA:"))
        .or_else(|| {
            if trimmed
                .as_bytes()
                .get(..5)
                .is_some_and(|p| p.eq_ignore_ascii_case(b"data:"))
            {
                Some(&trimmed[5..])
            } else {
                None
            }
        })
    else {
        return Err(ResourceError::Io("invalid data URI scheme".to_string()));
    };

    let Some((header, payload)) = rest.split_once(',') else {
        return Err(ResourceError::Io(
            "malformed data URI without comma".to_string(),
        ));
    };

    let mut parts = header.split(';').map(str::trim);
    let first = parts.next().unwrap_or("");
    let mut is_base64 = false;
    let mime = if first.is_empty() {
        "text/plain".to_string()
    } else if first.eq_ignore_ascii_case("base64") {
        is_base64 = true;
        "text/plain".to_string()
    } else {
        first.to_ascii_lowercase()
    };
    for part in parts {
        if part.eq_ignore_ascii_case("base64") {
            is_base64 = true;
        }
    }

    let bytes = if is_base64 {
        decode_base64(payload, max_bytes)?
    } else {
        percent_decode(payload, max_bytes)?
    };
    Ok(DataUri { mime, bytes })
}

fn decode_base64(input: &str, max_bytes: usize) -> Result<Vec<u8>, ResourceError> {
    let max_b64_chars = (max_bytes / 3 + 2).saturating_mul(4);
    let mut cleaned = Vec::with_capacity(input.len().min(max_b64_chars));
    let mut padding = 0usize;

    for &b in input.as_bytes() {
        if b.is_ascii_whitespace() {
            continue;
        }
        if b == b'=' {
            padding += 1;
            if padding > 2 {
                return Err(ResourceError::Io("invalid base64 padding".to_string()));
            }
            continue;
        }
        if padding > 0 {
            return Err(ResourceError::Io(
                "unexpected character after base64 padding".to_string(),
            ));
        }
        let normalized = match b {
            b'-' => b'+',
            b'_' => b'/',
            other => other,
        };
        if cleaned.len() >= max_b64_chars {
            return Err(ResourceError::LimitExceeded(format!(
                "data URI exceeds max_resource_bytes ({max_bytes})"
            )));
        }
        cleaned.push(normalized);
    }

    let rem = cleaned.len() % 4;
    if rem == 1 {
        return Err(ResourceError::Io("invalid base64 length".to_string()));
    }
    if padding > 0 && !(cleaned.len() + padding).is_multiple_of(4) {
        return Err(ResourceError::Io("invalid base64 padding".to_string()));
    }

    let engine = base64::engine::GeneralPurpose::new(
        &base64::alphabet::STANDARD,
        base64::engine::GeneralPurposeConfig::new()
            .with_decode_padding_mode(base64::engine::DecodePaddingMode::Indifferent)
            .with_decode_allow_trailing_bits(true),
    );
    let out = engine
        .decode(&cleaned)
        .map_err(|_| ResourceError::Io("invalid base64 character".to_string()))?;
    if out.len() > max_bytes {
        return Err(ResourceError::LimitExceeded(format!(
            "data URI exceeds max_resource_bytes ({max_bytes})"
        )));
    }
    Ok(out)
}

fn percent_decode(input: &str, max_bytes: usize) -> Result<Vec<u8>, ResourceError> {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len().min(max_bytes));
    let mut i = 0;
    while i < bytes.len() {
        let b = if bytes[i] == b'%' && i + 2 < bytes.len() {
            let hi = hex_val(bytes[i + 1]);
            let lo = hex_val(bytes[i + 2]);
            if let (Some(h), Some(l)) = (hi, lo) {
                i += 3;
                (h << 4) | l
            } else {
                i += 1;
                bytes[i - 1]
            }
        } else {
            i += 1;
            bytes[i - 1]
        };
        if out.len() >= max_bytes {
            return Err(ResourceError::LimitExceeded(format!(
                "data URI exceeds max_resource_bytes ({max_bytes})"
            )));
        }
        out.push(b);
    }
    Ok(out)
}

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

/// Resolved raw asset bytes together with its SHA-256 hash and optional MIME type.
#[derive(Debug, Clone, Eq, PartialEq)]
pub struct ResolvedAsset {
    pub bytes: Vec<u8>,
    pub content_hash: ContentHash,
    pub mime: Option<String>,
    pub resolved_uri: String,
}

/// Resolves relative paths against an optional document `base_uri` without bypassing
/// scheme or path validation.
pub fn resolve_relative_uri(uri: &str, base_uri: Option<&str>) -> String {
    let trimmed = uri.trim();
    let lower = trimmed.to_ascii_lowercase();
    if lower.starts_with("data:")
        || lower.starts_with("http://")
        || lower.starts_with("https://")
        || lower.starts_with("ftp://")
        || lower.starts_with("file://")
        || trimmed.starts_with('/')
    {
        return trimmed.to_string();
    }
    let Some(base) = base_uri.map(str::trim).filter(|b| !b.is_empty()) else {
        return trimmed.to_string();
    };
    let base_lower = base.to_ascii_lowercase();
    if base_lower.starts_with("http://") || base_lower.starts_with("https://") {
        let prefix = match base.rfind('/') {
            Some(pos) if pos >= 8 => &base[..=pos],
            _ => base,
        };
        return format!("{}{trimmed}", prefix.trim_end_matches('/'));
    }
    let base_path_str = base.strip_prefix("file://").unwrap_or(base);
    let base_path = Path::new(base_path_str);
    let dir = if base_path_str.ends_with('/') || base_path.is_dir() {
        base_path
    } else {
        base_path.parent().unwrap_or(base_path)
    };
    if dir.as_os_str().is_empty() {
        trimmed.to_string()
    } else {
        dir.join(trimmed).to_string_lossy().into_owned()
    }
}

/// Resolves an asset URI: inline `data:` URIs are decoded directly under `max_bytes`;
/// all external or relative URIs ALWAYS pass through `resolver.resolve(...)` first.
pub fn resolve_asset_uri(
    uri: &str,
    base_uri: Option<&str>,
    resolver: &dyn ResourceResolver,
    max_bytes: usize,
) -> Result<ResolvedAsset, ResourceError> {
    let trimmed = uri.trim();
    if trimmed
        .as_bytes()
        .get(..5)
        .is_some_and(|p| p.eq_ignore_ascii_case(b"data:"))
    {
        let data = parse_data_uri(trimmed, max_bytes)?;
        let content_hash = sha256(&data.bytes);
        return Ok(ResolvedAsset {
            bytes: data.bytes,
            content_hash,
            mime: Some(data.mime),
            resolved_uri: "data:".to_string(),
        });
    }
    let resolved_uri = resolve_relative_uri(trimmed, base_uri);
    let bytes = resolver.resolve(&resolved_uri, max_bytes)?;
    let content_hash = sha256(&bytes);
    Ok(ResolvedAsset {
        bytes,
        content_hash,
        mime: None,
        resolved_uri,
    })
}

/// Supported raster image format.
#[derive(Debug, Clone, Copy, Eq, PartialEq, Hash)]
pub enum ImageFormat {
    Png,
    Jpeg,
}

/// PDF color space for an embedded image XObject.
#[derive(Debug, Clone, Copy, Eq, PartialEq, Hash)]
pub enum ImageColorSpace {
    DeviceRgb,
    DeviceGray,
}

/// PDF-ready raster pixel data (passthrough DCT JPEG or raw 8-bit samples for Flate).
#[derive(Debug, Clone, Eq, PartialEq)]
pub enum ImagePixelData {
    JpegPassthrough(Arc<Vec<u8>>),
    FlateRgb {
        pixels: Arc<Vec<u8>>,
        alpha: Option<Arc<Vec<u8>>>,
    },
    FlateGray {
        pixels: Arc<Vec<u8>>,
        alpha: Option<Arc<Vec<u8>>>,
    },
}

/// Validated, decoded raster image ready for layout and PDF serialization.
#[derive(Debug, Clone, Eq, PartialEq)]
pub struct DecodedImage {
    pub hash: ContentHash,
    pub format: ImageFormat,
    pub width_px: u32,
    pub height_px: u32,
    pub color_space: ImageColorSpace,
    pub data: ImagePixelData,
}

impl DecodedImage {
    /// Intrinsic CSS width in points (`1px = 0.75pt`).
    pub fn intrinsic_width_pt(&self) -> f32 {
        self.width_px as f32 * 0.75
    }

    /// Intrinsic CSS height in points (`1px = 0.75pt`).
    pub fn intrinsic_height_pt(&self) -> f32 {
        self.height_px as f32 * 0.75
    }

    /// Uncompressed pixel memory footprint used to enforce `max_decoded_image_bytes`.
    pub fn decoded_byte_size(&self) -> usize {
        let channels = match self.color_space {
            ImageColorSpace::DeviceRgb => 3usize,
            ImageColorSpace::DeviceGray => 1usize,
        };
        let has_alpha = match &self.data {
            ImagePixelData::JpegPassthrough(_) => false,
            ImagePixelData::FlateRgb { alpha, .. } | ImagePixelData::FlateGray { alpha, .. } => {
                alpha.is_some()
            }
        };
        let total_channels = channels + usize::from(has_alpha);
        (self.width_px as usize)
            .saturating_mul(self.height_px as usize)
            .saturating_mul(total_channels)
    }

    /// Approximate memory retained in the content-addressed cache.
    pub fn cache_bytes(&self) -> usize {
        match &self.data {
            ImagePixelData::JpegPassthrough(bytes) => bytes.len(),
            ImagePixelData::FlateRgb { pixels, alpha }
            | ImagePixelData::FlateGray { pixels, alpha } => {
                pixels.len() + alpha.as_ref().map_or(0, |a| a.len())
            }
        }
    }
}

/// Decodes and validates a PNG or JPEG byte stream while enforcing pixel and memory bounds
/// before full pixel buffer allocation.
pub fn decode_image(
    bytes: &[u8],
    limits: &RenderLimits,
    total_decoded_bytes: &mut usize,
) -> Result<DecodedImage, RenderError> {
    let hash = sha256(bytes);
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        decode_png(bytes, hash, limits, total_decoded_bytes)
    } else if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        decode_jpeg(bytes, hash, limits, total_decoded_bytes)
    } else {
        Err(RenderError::new(
            ErrorCode::InvalidInput,
            PipelineStage::Normalization,
            "unsupported or malformed raster image format (expected PNG or JPEG)",
            Vec::new(),
        ))
    }
}

fn validate_dimensions(
    width: u32,
    height: u32,
    channels: usize,
    limits: &RenderLimits,
    total_decoded_bytes: usize,
) -> Result<usize, RenderError> {
    if width == 0 || height == 0 {
        return Err(RenderError::new(
            ErrorCode::InvalidInput,
            PipelineStage::Normalization,
            "image dimensions must be positive",
            Vec::new(),
        ));
    }
    let pixels = (width as usize)
        .checked_mul(height as usize)
        .ok_or_else(|| {
            RenderError::new(
                ErrorCode::LimitExceeded,
                PipelineStage::Normalization,
                "image pixel count overflows address space",
                Vec::new(),
            )
        })?;
    if pixels > limits.max_image_pixels {
        return Err(RenderError::new(
            ErrorCode::LimitExceeded,
            PipelineStage::Normalization,
            format!(
                "image pixel count ({pixels}) exceeds max_image_pixels ({})",
                limits.max_image_pixels
            ),
            Vec::new(),
        ));
    }
    let decoded_bytes = pixels.checked_mul(channels).ok_or_else(|| {
        RenderError::new(
            ErrorCode::LimitExceeded,
            PipelineStage::Normalization,
            "decoded image byte count overflows address space",
            Vec::new(),
        )
    })?;
    if total_decoded_bytes.saturating_add(decoded_bytes) > limits.max_decoded_image_bytes {
        return Err(RenderError::new(
            ErrorCode::LimitExceeded,
            PipelineStage::Normalization,
            format!(
                "decoded image memory ({}) exceeds max_decoded_image_bytes ({})",
                total_decoded_bytes.saturating_add(decoded_bytes),
                limits.max_decoded_image_bytes
            ),
            Vec::new(),
        ));
    }
    Ok(decoded_bytes)
}

fn decode_png(
    bytes: &[u8],
    hash: ContentHash,
    limits: &RenderLimits,
    total_decoded_bytes: &mut usize,
) -> Result<DecodedImage, RenderError> {
    let mut decoder = png::Decoder::new_with_limits(
        Cursor::new(bytes),
        png::Limits {
            bytes: limits.max_decoded_image_bytes,
        },
    );
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder.read_info().map_err(|e| {
        let code = if matches!(e, png::DecodingError::LimitsExceeded) {
            ErrorCode::LimitExceeded
        } else {
            ErrorCode::InvalidInput
        };
        RenderError::new(
            code,
            PipelineStage::Normalization,
            format!("invalid PNG header: {e}"),
            Vec::new(),
        )
    })?;

    let info = reader.info();
    let width_px = info.width;
    let height_px = info.height;
    let (color_type, _bit_depth) = reader.output_color_type();
    let channels = match color_type {
        png::ColorType::Grayscale => 1,
        png::ColorType::GrayscaleAlpha => 2,
        png::ColorType::Rgb => 3,
        png::ColorType::Rgba => 4,
        png::ColorType::Indexed => 4,
    };
    let decoded_bytes =
        validate_dimensions(width_px, height_px, channels, limits, *total_decoded_bytes)?;
    let buf_size = reader.output_buffer_size();
    if total_decoded_bytes.saturating_add(buf_size) > limits.max_decoded_image_bytes {
        return Err(RenderError::new(
            ErrorCode::LimitExceeded,
            PipelineStage::Normalization,
            format!(
                "PNG output buffer ({buf_size} bytes) exceeds max_decoded_image_bytes ({})",
                limits.max_decoded_image_bytes
            ),
            Vec::new(),
        ));
    }

    let mut buf = vec![0u8; buf_size];
    let frame_info = reader.next_frame(&mut buf).map_err(|e| {
        RenderError::new(
            ErrorCode::InvalidInput,
            PipelineStage::Normalization,
            format!("corrupt PNG image data: {e}"),
            Vec::new(),
        )
    })?;
    let raw = &buf[..frame_info.buffer_size()];
    let pixel_count = (width_px as usize) * (height_px as usize);

    let (color_space, data) = match frame_info.color_type {
        png::ColorType::Grayscale => (
            ImageColorSpace::DeviceGray,
            ImagePixelData::FlateGray {
                pixels: Arc::new(raw.to_vec()),
                alpha: None,
            },
        ),
        png::ColorType::GrayscaleAlpha => {
            let mut pixels = Vec::with_capacity(pixel_count);
            let mut alpha = Vec::with_capacity(pixel_count);
            for chunk in raw.chunks_exact(2) {
                pixels.push(chunk[0]);
                alpha.push(chunk[1]);
            }
            let has_transparency = alpha.iter().any(|&a| a != 255);
            (
                ImageColorSpace::DeviceGray,
                ImagePixelData::FlateGray {
                    pixels: Arc::new(pixels),
                    alpha: has_transparency.then(|| Arc::new(alpha)),
                },
            )
        }
        png::ColorType::Rgb => (
            ImageColorSpace::DeviceRgb,
            ImagePixelData::FlateRgb {
                pixels: Arc::new(raw.to_vec()),
                alpha: None,
            },
        ),
        png::ColorType::Rgba => {
            let mut pixels = Vec::with_capacity(pixel_count * 3);
            let mut alpha = Vec::with_capacity(pixel_count);
            for chunk in raw.chunks_exact(4) {
                pixels.extend_from_slice(&chunk[0..3]);
                alpha.push(chunk[3]);
            }
            let has_transparency = alpha.iter().any(|&a| a != 255);
            (
                ImageColorSpace::DeviceRgb,
                ImagePixelData::FlateRgb {
                    pixels: Arc::new(pixels),
                    alpha: has_transparency.then(|| Arc::new(alpha)),
                },
            )
        }
        other => {
            return Err(RenderError::new(
                ErrorCode::InvalidInput,
                PipelineStage::Normalization,
                format!("unsupported expanded PNG color type: {other:?}"),
                Vec::new(),
            ));
        }
    };

    *total_decoded_bytes = total_decoded_bytes.saturating_add(decoded_bytes);
    Ok(DecodedImage {
        hash,
        format: ImageFormat::Png,
        width_px,
        height_px,
        color_space,
        data,
    })
}

fn decode_jpeg(
    bytes: &[u8],
    hash: ContentHash,
    limits: &RenderLimits,
    total_decoded_bytes: &mut usize,
) -> Result<DecodedImage, RenderError> {
    let mut decoder = jpeg_decoder::Decoder::new(Cursor::new(bytes));
    decoder.read_info().map_err(|e| {
        RenderError::new(
            ErrorCode::InvalidInput,
            PipelineStage::Normalization,
            format!("invalid JPEG header: {e}"),
            Vec::new(),
        )
    })?;
    let info = decoder.info().ok_or_else(|| {
        RenderError::new(
            ErrorCode::InvalidInput,
            PipelineStage::Normalization,
            "missing JPEG frame metadata",
            Vec::new(),
        )
    })?;
    let width_px = u32::from(info.width);
    let height_px = u32::from(info.height);
    let (raw_channels, out_channels) = match info.pixel_format {
        jpeg_decoder::PixelFormat::L8 => (1, 1),
        jpeg_decoder::PixelFormat::RGB24 => (3, 3),
        jpeg_decoder::PixelFormat::CMYK32 => (4, 3),
        jpeg_decoder::PixelFormat::L16 => (2, 1),
    };
    let _ = validate_dimensions(
        width_px,
        height_px,
        raw_channels,
        limits,
        *total_decoded_bytes,
    )?;
    let decoded_bytes = validate_dimensions(
        width_px,
        height_px,
        out_channels,
        limits,
        *total_decoded_bytes,
    )?;

    let decoded = decoder.decode().map_err(|e| {
        RenderError::new(
            ErrorCode::InvalidInput,
            PipelineStage::Normalization,
            format!("corrupt JPEG image data: {e}"),
            Vec::new(),
        )
    })?;

    let (color_space, data) = match info.pixel_format {
        jpeg_decoder::PixelFormat::RGB24 => (
            ImageColorSpace::DeviceRgb,
            ImagePixelData::JpegPassthrough(Arc::new(bytes.to_vec())),
        ),
        jpeg_decoder::PixelFormat::L8 => (
            ImageColorSpace::DeviceGray,
            ImagePixelData::JpegPassthrough(Arc::new(bytes.to_vec())),
        ),
        jpeg_decoder::PixelFormat::L16 => {
            let mut l8 = Vec::with_capacity((width_px as usize) * (height_px as usize));
            for chunk in decoded.chunks_exact(2) {
                l8.push(chunk[0]);
            }
            (
                ImageColorSpace::DeviceGray,
                ImagePixelData::FlateGray {
                    pixels: Arc::new(l8),
                    alpha: None,
                },
            )
        }
        jpeg_decoder::PixelFormat::CMYK32 => {
            let mut rgb = Vec::with_capacity((width_px as usize) * (height_px as usize) * 3);
            for cmyk in decoded.chunks_exact(4) {
                let c = u16::from(cmyk[0]);
                let m = u16::from(cmyk[1]);
                let y = u16::from(cmyk[2]);
                let k = u16::from(cmyk[3]);
                rgb.push(((c * k) / 255) as u8);
                rgb.push(((m * k) / 255) as u8);
                rgb.push(((y * k) / 255) as u8);
            }
            (
                ImageColorSpace::DeviceRgb,
                ImagePixelData::FlateRgb {
                    pixels: Arc::new(rgb),
                    alpha: None,
                },
            )
        }
    };

    *total_decoded_bytes = total_decoded_bytes.saturating_add(decoded_bytes);
    Ok(DecodedImage {
        hash,
        format: ImageFormat::Jpeg,
        width_px,
        height_px,
        color_space,
        data,
    })
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
enum CacheEntryKey {
    Image(ContentHash),
    Font(ContentHash),
}

#[derive(Debug)]
struct AssetCacheInner {
    max_bytes: usize,
    used_bytes: usize,
    order: VecDeque<(CacheEntryKey, usize)>,
    images: HashMap<ContentHash, Arc<DecodedImage>>,
    fonts: HashMap<ContentHash, Arc<FontFaceData>>,
}

impl AssetCacheInner {
    fn new(max_bytes: usize) -> Self {
        Self {
            max_bytes,
            used_bytes: 0,
            order: VecDeque::new(),
            images: HashMap::new(),
            fonts: HashMap::new(),
        }
    }

    fn evict_until_fits(&mut self, incoming: usize) {
        if incoming > self.max_bytes {
            return;
        }
        while self.used_bytes + incoming > self.max_bytes {
            let Some((key, size)) = self.order.pop_front() else {
                self.used_bytes = 0;
                break;
            };
            self.used_bytes = self.used_bytes.saturating_sub(size);
            match key {
                CacheEntryKey::Image(hash) => {
                    self.images.remove(&hash);
                }
                CacheEntryKey::Font(hash) => {
                    self.fonts.remove(&hash);
                }
            }
        }
    }
}

/// Thread-safe bounded content-addressed cache for decoded images and custom fonts.
#[derive(Debug, Clone)]
pub struct AssetCache {
    inner: Arc<Mutex<AssetCacheInner>>,
}

impl Default for AssetCache {
    fn default() -> Self {
        Self::new(64 * 1024 * 1024)
    }
}

impl AssetCache {
    pub fn new(max_bytes: usize) -> Self {
        Self {
            inner: Arc::new(Mutex::new(AssetCacheInner::new(max_bytes))),
        }
    }

    pub fn get_image(&self, hash: ContentHash) -> Option<Arc<DecodedImage>> {
        self.inner.lock().ok()?.images.get(&hash).cloned()
    }

    pub fn insert_image(&self, image: Arc<DecodedImage>) {
        let size = image.cache_bytes();
        let Ok(mut guard) = self.inner.lock() else {
            return;
        };
        if guard.images.contains_key(&image.hash) || size > guard.max_bytes {
            return;
        }
        guard.evict_until_fits(size);
        guard.used_bytes += size;
        guard
            .order
            .push_back((CacheEntryKey::Image(image.hash), size));
        guard.images.insert(image.hash, image);
    }

    pub fn get_font(&self, hash: ContentHash) -> Option<Arc<FontFaceData>> {
        self.inner.lock().ok()?.fonts.get(&hash).cloned()
    }

    pub fn insert_font(&self, hash: ContentHash, font: Arc<FontFaceData>) {
        let size = font.bytes.len();
        let Ok(mut guard) = self.inner.lock() else {
            return;
        };
        if guard.fonts.contains_key(&hash) || size > guard.max_bytes {
            return;
        }
        guard.evict_until_fits(size);
        guard.used_bytes += size;
        guard.order.push_back((CacheEntryKey::Font(hash), size));
        guard.fonts.insert(hash, font);
    }

    pub fn len_images(&self) -> usize {
        self.inner.lock().map_or(0, |g| g.images.len())
    }

    pub fn len_fonts(&self) -> usize {
        self.inner.lock().map_or(0, |g| g.fonts.len())
    }
}
