use std::io::{self, BufRead, Read, Write};
use std::path::PathBuf;

use render_core::{Pdf, RenderProfile, Renderer};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;

const MAX_REQUEST_BYTES: usize = 16 * 1024;
const MAX_LENGTH_BYTES: usize = 128;
const MAX_PROFILE_HEADER_BYTES: usize = 4096;
const MAX_PDF_BYTES: usize = 256 * 1024 * 1024;

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    path: PathBuf,
}

fn invalid(error: impl Into<Box<dyn std::error::Error + Send + Sync>>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, error)
}

fn line(input: &mut impl BufRead, limit: usize) -> io::Result<Option<Vec<u8>>> {
    let mut output = Vec::new();
    Read::take(input, (limit + 1) as u64).read_until(b'\n', &mut output)?;
    if output.is_empty() {
        return Ok(None);
    }
    if output.len() > limit || output.pop() != Some(b'\n') {
        return Err(invalid("invalid protocol line length or missing newline"));
    }
    Ok(Some(output))
}

impl Request {
    pub fn new(path: PathBuf) -> io::Result<Self> {
        if !path.is_absolute() {
            return Err(invalid("source path must be absolute"));
        }
        Ok(Self { path })
    }

    pub fn send(&self, output: &mut impl Write) -> io::Result<()> {
        serde_json::to_writer(&mut *output, self).map_err(invalid)?;
        writeln!(output)?;
        output.flush()
    }
}

pub fn read_pdf(input: &mut impl BufRead) -> io::Result<Pdf> {
    let header = line(input, MAX_LENGTH_BYTES)?
        .ok_or_else(|| invalid("renderer closed without returning a PDF"))?;
    if header.is_empty() || !header.iter().all(u8::is_ascii_digit) {
        return Err(invalid("invalid PDF length"));
    }
    let size = std::str::from_utf8(&header)
        .map_err(invalid)?
        .parse::<usize>()
        .map_err(invalid)?;
    if !(5..=MAX_PDF_BYTES).contains(&size) {
        return Err(invalid("PDF response size outside protocol bounds"));
    }

    // Only allocate bytes received from the delegate, including on truncated frames.
    let mut payload = Vec::new();
    let bytes_read = Read::take(input, size as u64).read_to_end(&mut payload)?;
    if bytes_read != size {
        return Err(io::Error::new(
            io::ErrorKind::UnexpectedEof,
            "truncated PDF response",
        ));
    }
    Pdf::from_bytes(payload).map_err(invalid)
}

pub fn serve(
    mut input: impl BufRead,
    mut output: impl Write,
    renderer: &mut impl Renderer<Error = io::Error>,
) -> io::Result<()> {
    while let Some(frame) = line(&mut input, MAX_REQUEST_BYTES)? {
        let request: Request = serde_json::from_slice(&frame).map_err(invalid)?;
        let request = Request::new(request.path)?;
        let pdf = renderer.render_pdf(&request.path)?;
        if pdf.as_bytes().len() > MAX_PDF_BYTES {
            return Err(invalid("PDF response exceeds protocol bounds"));
        }
        writeln!(output, "{}", pdf.as_bytes().len())?;
        output.write_all(pdf.as_bytes())?;
        output.flush()?;
    }
    Ok(())
}

/// Profile mode uses a distinct bounded JSON header, selected at startup.
pub fn serve_profiled(
    mut input: impl BufRead,
    mut output: impl Write,
    mut render: impl FnMut(&Path) -> io::Result<(Pdf, RenderProfile)>,
) -> io::Result<()> {
    while let Some(frame) = line(&mut input, MAX_REQUEST_BYTES)? {
        let request: Request = serde_json::from_slice(&frame).map_err(invalid)?;
        let request = Request::new(request.path)?;
        let (pdf, profile) = render(&request.path)?;
        if pdf.as_bytes().len() > MAX_PDF_BYTES {
            return Err(invalid("PDF response exceeds protocol bounds"));
        }
        let mut stages = BTreeMap::new();
        for (stage, elapsed) in profile.stages {
            let nanos = u64::try_from(elapsed.as_nanos()).map_err(invalid)?;
            if stages.insert(stage.as_str(), nanos).is_some() {
                return Err(invalid("duplicate profile stage"));
            }
        }
        let text_ns = u64::try_from(profile.text.elapsed.as_nanos()).map_err(invalid)?;
        let header = serde_json::json!({
            "protocol": "pdfbench-profile-v1",
            "pdf_bytes": pdf.as_bytes().len(),
            "stages_ns": stages,
            "text_ns": text_ns,
            "width_requests": profile.text.width_requests,
            "width_cache_hits": profile.text.width_cache_hits,
            "width_shapes": profile.text.width_shapes,
        });
        let encoded = serde_json::to_vec(&header).map_err(invalid)?;
        if encoded.len() + 1 > MAX_PROFILE_HEADER_BYTES {
            return Err(invalid("profile response header exceeds protocol bounds"));
        }
        output.write_all(&encoded)?;
        output.write_all(b"\n")?;
        output.write_all(pdf.as_bytes())?;
        output.flush()?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;

    struct FixtureRenderer(Vec<PathBuf>);

    impl Renderer for FixtureRenderer {
        type Error = io::Error;

        fn render_pdf(&mut self, source: &Path) -> io::Result<Pdf> {
            self.0.push(source.to_path_buf());
            Pdf::from_bytes(b"%PDF-1.7\n%%EOF\n".to_vec()).map_err(invalid)
        }
    }

    #[test]
    fn serves_multiple_frames_in_order() {
        let input = b"{\"path\":\"/fixture a.html\"}\n{\"path\":\"/fixture b.html\"}\n";
        let mut output = Vec::new();
        let mut renderer = FixtureRenderer(Vec::new());
        serve(&input[..], &mut output, &mut renderer).unwrap();
        let mut output = &output[..];
        assert!(read_pdf(&mut output).is_ok());
        assert!(read_pdf(&mut output).is_ok());
        assert!(output.is_empty());
        assert_eq!(
            renderer.0,
            [
                PathBuf::from("/fixture a.html"),
                PathBuf::from("/fixture b.html")
            ]
        );
    }

    #[test]
    fn profile_frames_are_bounded_and_separate_for_each_job() {
        let input = b"{\"path\":\"/a.html\"}\n{\"path\":\"/b.html\"}\n";
        let mut output = Vec::new();
        let mut count = 0;
        serve_profiled(&input[..], &mut output, |_| {
            count += 1;
            let mut profile = RenderProfile::default();
            profile.stages.push((
                render_core::PipelineStage::Parsing,
                std::time::Duration::from_nanos(count),
            ));
            Ok((
                Pdf::from_bytes(b"%PDF-1.7\n%%EOF\n".to_vec()).unwrap(),
                profile,
            ))
        })
        .unwrap();
        let mut input = &output[..];
        for expected in 1..=2 {
            let header = line(&mut input, 4096).unwrap().unwrap();
            let json: serde_json::Value = serde_json::from_slice(&header).unwrap();
            assert_eq!(json["protocol"], "pdfbench-profile-v1");
            assert_eq!(json["stages_ns"]["parsing"], expected);
            let size = json["pdf_bytes"].as_u64().unwrap() as usize;
            let mut pdf = vec![0; size];
            input.read_exact(&mut pdf).unwrap();
            assert_eq!(pdf, b"%PDF-1.7\n%%EOF\n");
        }
        assert!(input.is_empty());
    }

    #[test]
    fn profile_failure_emits_no_partial_frame() {
        let mut output = Vec::new();
        let result = serve_profiled(&b"{\"path\":\"/a.html\"}\n"[..], &mut output, |_| {
            Err(io::Error::other("render failed"))
        });
        assert!(result.is_err());
        assert!(output.is_empty());
    }

    #[test]
    fn rejects_relative_and_truncated_requests() {
        let mut renderer = FixtureRenderer(Vec::new());
        for input in [
            b"{\"path\":\"relative.html\"}\n".as_slice(),
            b"{\"path\":\"/fixture.html\"}",
        ] {
            let mut output = Vec::new();
            assert!(serve(input, &mut output, &mut renderer).is_err());
            assert!(output.is_empty());
        }
        assert!(renderer.0.is_empty());
    }

    #[test]
    fn rejects_oversized_request_before_rendering() {
        let input = vec![b' '; MAX_REQUEST_BYTES + 1];
        let mut renderer = FixtureRenderer(Vec::new());
        assert!(serve(&input[..], Vec::new(), &mut renderer).is_err());
        assert!(renderer.0.is_empty());
    }

    #[test]
    fn rejects_invalid_delegate_frames() {
        for frame in [
            b"bad\n".as_slice(),
            b"268435457\n",
            b"12\n%PDF-1.7",
            b"7\nnot-pdf",
        ] {
            assert!(read_pdf(&mut &frame[..]).is_err());
        }
    }
}
