//! Rendering boundary shared by native engines and process adapters.

pub mod native;

use std::error::Error;
use std::fmt;
use std::path::Path;

/// A rendering engine can keep immutable fonts and other reusable assets
/// loaded between documents.
pub trait Renderer {
    type Error: Error;

    /// The source path identifies the document and the base for relative assets.
    fn render_pdf(&mut self, source: &Path) -> Result<Pdf, Self::Error>;
}

/// An in-memory PDF with basic framing checks. Structural and visual
/// validation is performed by the benchmark.
#[derive(Debug)]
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
