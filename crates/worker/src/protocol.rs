use std::io::{self, BufRead, Read, Write};
use std::path::PathBuf;

use render_core::{
    CompatibilityMode, Diagnostic, ErrorCode, Pdf, PipelineStage, RenderError, RenderOutput,
    RenderProfile, Renderer,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;

const MAX_REQUEST_BYTES: usize = 16 * 1024;
const MAX_LENGTH_BYTES: usize = 128;
const MAX_PROFILE_HEADER_BYTES: usize = 4096;
const MAX_JOB_HEADER_BYTES: usize = 64 * 1024;
const MAX_PDF_BYTES: usize = 256 * 1024 * 1024;

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    path: PathBuf,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct JobRequest {
    #[serde(default)]
    pub id: Option<String>,
    pub path: PathBuf,
    #[serde(default)]
    pub mode: CompatibilityMode,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct JobErrorPayload {
    pub code: String,
    pub stage: String,
    pub message: String,
    #[serde(default, skip_serializing_if = "is_false")]
    pub message_truncated: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct JobResponseHeader {
    pub protocol: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    pub status: String,
    pub pdf_bytes: usize,
    pub diagnostics: Vec<Diagnostic>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub diagnostics_truncated: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<JobErrorPayload>,
}

fn is_false(value: &bool) -> bool {
    !value
}

fn invalid(error: impl Into<Box<dyn std::error::Error + Send + Sync>>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, error)
}

pub(crate) fn read_line_bounded(
    input: &mut impl BufRead,
    limit: usize,
) -> io::Result<Option<Vec<u8>>> {
    let mut output = Vec::new();
    Read::take(input, limit.saturating_add(1) as u64).read_until(b'\n', &mut output)?;
    if output.is_empty() {
        return Ok(None);
    }
    if output.len() > limit || output.pop() != Some(b'\n') {
        return Err(invalid("invalid protocol line length or missing newline"));
    }
    Ok(Some(output))
}

fn line(input: &mut impl BufRead, limit: usize) -> io::Result<Option<Vec<u8>>> {
    read_line_bounded(input, limit)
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

#[derive(Debug)]
struct PdfSizeLimitError;

impl std::fmt::Display for PdfSizeLimitError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("PDF response size outside protocol bounds")
    }
}
impl std::error::Error for PdfSizeLimitError {}

pub(crate) fn is_pdf_size_limit(error: &io::Error) -> bool {
    error
        .get_ref()
        .is_some_and(|inner| inner.is::<PdfSizeLimitError>())
}

pub fn read_pdf(input: &mut impl BufRead) -> io::Result<Pdf> {
    read_pdf_with_limit(input, MAX_PDF_BYTES)
}

/// Reads a framed PDF with a caller-specified upper bound as well as the protocol limit.
pub fn read_pdf_with_limit(input: &mut impl BufRead, max_bytes: usize) -> io::Result<Pdf> {
    let header = line(input, MAX_LENGTH_BYTES)?
        .ok_or_else(|| invalid("renderer closed without returning a PDF"))?;
    if header.is_empty() || !header.iter().all(u8::is_ascii_digit) {
        return Err(invalid("invalid PDF length"));
    }
    let size = std::str::from_utf8(&header)
        .map_err(invalid)?
        .parse::<usize>()
        .map_err(invalid)?;
    if size < 5 {
        return Err(invalid("invalid PDF length"));
    }
    if size > MAX_PDF_BYTES.min(max_bytes) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            PdfSizeLimitError,
        ));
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

/// Non-terminating structured per-job protocol (`--job-protocol`).
/// Recoverable request or render errors emit an `"error"` JSON header with `pdf_bytes: 0`
/// and keep the persistent worker session alive for subsequent jobs.
pub fn serve_jobs(
    mut input: impl BufRead,
    mut output: impl Write,
    mut render: impl FnMut(&Path, CompatibilityMode) -> Result<RenderOutput, RenderError>,
) -> io::Result<()> {
    loop {
        let mut raw = Vec::new();
        let bytes_read =
            Read::take(&mut input, (MAX_REQUEST_BYTES + 1) as u64).read_until(b'\n', &mut raw)?;
        if bytes_read == 0 {
            return Ok(());
        }
        if raw.len() > MAX_REQUEST_BYTES {
            // Drain remaining bytes on the oversized line before reporting a structured error.
            if raw.last() != Some(&b'\n') {
                loop {
                    let available = input.fill_buf()?;
                    if available.is_empty() {
                        break;
                    }
                    let newline = available.iter().position(|byte| *byte == b'\n');
                    let consumed = newline.map_or(available.len(), |pos| pos + 1);
                    input.consume(consumed);
                    if newline.is_some() {
                        break;
                    }
                }
            }
            write_job_error(
                &mut output,
                None,
                ErrorCode::LimitExceeded.as_str(),
                PipelineStage::Input.as_str(),
                "request line exceeds protocol bounds",
                Vec::new(),
            )?;
            continue;
        }
        if raw.pop() != Some(b'\n') {
            write_job_error(
                &mut output,
                None,
                ErrorCode::InvalidInput.as_str(),
                PipelineStage::Input.as_str(),
                "missing trailing newline in job request frame",
                Vec::new(),
            )?;
            return Ok(());
        }

        let parsed: Result<JobRequest, _> = serde_json::from_slice(&raw);
        let req = match parsed {
            Ok(req) => req,
            Err(err) => {
                write_job_error(
                    &mut output,
                    None,
                    ErrorCode::InvalidInput.as_str(),
                    PipelineStage::Input.as_str(),
                    &render_core::security::sanitize_for_log(&format!(
                        "invalid job request JSON: {err}"
                    )),
                    Vec::new(),
                )?;
                continue;
            }
        };

        if !req.path.is_absolute() {
            write_job_error(
                &mut output,
                req.id,
                ErrorCode::InvalidInput.as_str(),
                PipelineStage::Input.as_str(),
                "source path must be absolute",
                Vec::new(),
            )?;
            continue;
        }

        match render(&req.path, req.mode) {
            Ok(rendered) => {
                let pdf_bytes = rendered.pdf.as_bytes();
                if pdf_bytes.len() > MAX_PDF_BYTES {
                    write_job_error(
                        &mut output,
                        req.id,
                        ErrorCode::LimitExceeded.as_str(),
                        PipelineStage::Serialization.as_str(),
                        "PDF response exceeds protocol bounds",
                        rendered.diagnostics,
                    )?;
                    continue;
                }
                let mut header = JobResponseHeader {
                    protocol: "ferrink-job-v1".to_string(),
                    id: req.id,
                    status: "ok".to_string(),
                    pdf_bytes: pdf_bytes.len(),
                    diagnostics: rendered.diagnostics,
                    diagnostics_truncated: false,
                    error: None,
                };
                let encoded = encode_bounded_job_header(&mut header)?;
                output.write_all(&encoded)?;
                output.write_all(b"\n")?;
                output.write_all(pdf_bytes)?;
                output.flush()?;
            }
            Err(err) => {
                write_job_error(
                    &mut output,
                    req.id,
                    err.code.as_str(),
                    err.stage.as_str(),
                    &render_core::security::sanitize_for_log(&err.message),
                    err.diagnostics,
                )?;
            }
        }
    }
}

fn encode_bounded_job_header(header: &mut JobResponseHeader) -> io::Result<Vec<u8>> {
    let mut encoded = serde_json::to_vec(header).map_err(invalid)?;
    if encoded.len() + 1 > MAX_JOB_HEADER_BYTES && !header.diagnostics.is_empty() {
        header.diagnostics.clear();
        header.diagnostics_truncated = true;
        encoded = serde_json::to_vec(header).map_err(invalid)?;
    }
    if encoded.len() + 1 > MAX_JOB_HEADER_BYTES {
        return Err(invalid("job response header exceeds protocol bounds"));
    }
    Ok(encoded)
}

fn write_job_error(
    output: &mut impl Write,
    id: Option<String>,
    code: &str,
    stage: &str,
    message: &str,
    diagnostics: Vec<Diagnostic>,
) -> io::Result<()> {
    const MAX_ERROR_MESSAGE_BYTES: usize = 4096;
    let mut end = message.len().min(MAX_ERROR_MESSAGE_BYTES);
    while !message.is_char_boundary(end) {
        end -= 1;
    }
    let message_truncated = end < message.len();
    let mut header = JobResponseHeader {
        protocol: "ferrink-job-v1".to_string(),
        id,
        status: "error".to_string(),
        pdf_bytes: 0,
        diagnostics,
        diagnostics_truncated: false,
        error: Some(JobErrorPayload {
            code: code.to_string(),
            stage: stage.to_string(),
            message: message[..end].to_string(),
            message_truncated,
        }),
    };
    let encoded = encode_bounded_job_header(&mut header)?;
    output.write_all(&encoded)?;
    output.write_all(b"\n")?;
    output.flush()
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

    #[test]
    fn oversized_job_is_drained_and_next_job_is_processed() {
        let mut input = vec![b'x'; MAX_REQUEST_BYTES * 64];
        input.extend_from_slice(b"\n{\"id\":\"next\",\"path\":\"/next.html\"}\n");
        let mut output = Vec::new();
        serve_jobs(&input[..], &mut output, |_, _| {
            Ok(RenderOutput {
                pdf: Pdf::from_bytes(b"%PDF-1.7\n%%EOF\n".to_vec()).unwrap(),
                diagnostics: Vec::new(),
            })
        })
        .unwrap();
        let mut reader = &output[..];
        let first: JobResponseHeader =
            serde_json::from_slice(&line(&mut reader, MAX_JOB_HEADER_BYTES).unwrap().unwrap())
                .unwrap();
        assert_eq!(first.status, "error");
        let next: JobResponseHeader =
            serde_json::from_slice(&line(&mut reader, MAX_JOB_HEADER_BYTES).unwrap().unwrap())
                .unwrap();
        assert_eq!(next.id.as_deref(), Some("next"));
        assert_eq!(next.status, "ok");
    }

    #[test]
    fn truncated_final_job_returns_one_error_at_eof() {
        let mut output = Vec::new();
        serve_jobs(
            &b"{\"id\":\"unfinished\",\"path\":\"/file.html\"}"[..],
            &mut output,
            |_, _| panic!("an incomplete frame must not render"),
        )
        .unwrap();
        let mut reader = &output[..];
        let header: JobResponseHeader =
            serde_json::from_slice(&line(&mut reader, MAX_JOB_HEADER_BYTES).unwrap().unwrap())
                .unwrap();
        assert_eq!(header.id, None);
        assert_eq!(header.status, "error");
        assert_eq!(header.pdf_bytes, 0);
        assert_eq!(header.error.unwrap().code, ErrorCode::InvalidInput.as_str());
        assert!(reader.is_empty());
    }

    #[test]
    fn oversized_error_message_is_bounded_and_marked_without_splitting_utf8() {
        let mut output = Vec::new();
        write_job_error(
            &mut output,
            None,
            "error",
            "styles",
            &"é".repeat(40_000),
            vec![],
        )
        .unwrap();
        let header: JobResponseHeader = serde_json::from_slice(&output).unwrap();
        let error = header.error.unwrap();
        assert!(error.message_truncated);
        assert!(error.message.len() <= 4096);
        assert!(output.len() <= MAX_JOB_HEADER_BYTES);
    }

    #[test]
    fn oversized_diagnostics_are_explicitly_reported_as_truncated() {
        let diagnostic = Diagnostic::new(
            render_core::DiagnosticKind::Unsupported,
            "large",
            PipelineStage::Styles,
            "css",
            "x".repeat(MAX_JOB_HEADER_BYTES),
        );
        let mut header = JobResponseHeader {
            protocol: "ferrink-job-v1".into(),
            id: None,
            status: "ok".into(),
            pdf_bytes: 1,
            diagnostics: vec![diagnostic],
            diagnostics_truncated: false,
            error: None,
        };
        let encoded = encode_bounded_job_header(&mut header).unwrap();
        assert!(encoded.len() < MAX_JOB_HEADER_BYTES);
        let decoded: JobResponseHeader = serde_json::from_slice(&encoded).unwrap();
        assert!(decoded.diagnostics_truncated);
        assert!(decoded.diagnostics.is_empty());
    }

    #[test]
    fn job_protocol_recovers_across_malformed_frames_and_render_errors() {
        let requests = concat!(
            "{\"id\":\"j1\",\"path\":\"/ok-1.html\"}\n",
            "not-json\n",
            "{\"id\":\"j2\",\"path\":\"relative.html\"}\n",
            "{\"id\":\"j3\",\"path\":\"/strict-fail.html\",\"mode\":\"strict\"}\n",
            "{\"id\":\"j4\",\"path\":\"/ok-2.html\",\"mode\":\"compatible\"}\n",
        );
        let mut output = Vec::new();
        serve_jobs(requests.as_bytes(), &mut output, |path, mode| {
            if path == Path::new("/strict-fail.html") && mode == CompatibilityMode::Strict {
                Err(RenderError::new(
                    ErrorCode::UnsupportedFeature,
                    PipelineStage::Styles,
                    "display: flex is unsupported",
                    Vec::new(),
                ))
            } else {
                Ok(RenderOutput {
                    pdf: Pdf::from_bytes(b"%PDF-1.7\n%%EOF\n".to_vec()).unwrap(),
                    diagnostics: Vec::new(),
                })
            }
        })
        .unwrap();

        let mut reader = &output[..];
        // j1 -> ok
        let h1: JobResponseHeader =
            serde_json::from_slice(&line(&mut reader, MAX_JOB_HEADER_BYTES).unwrap().unwrap())
                .unwrap();
        assert_eq!(h1.id.as_deref(), Some("j1"));
        assert_eq!(h1.status, "ok");
        let mut b1 = vec![0u8; h1.pdf_bytes];
        reader.read_exact(&mut b1).unwrap();
        assert_eq!(b1, b"%PDF-1.7\n%%EOF\n");

        // malformed JSON -> error, session continues
        let h_bad: JobResponseHeader =
            serde_json::from_slice(&line(&mut reader, MAX_JOB_HEADER_BYTES).unwrap().unwrap())
                .unwrap();
        assert_eq!(h_bad.status, "error");
        assert_eq!(h_bad.pdf_bytes, 0);

        // j2 relative path -> error, session continues
        let h2: JobResponseHeader =
            serde_json::from_slice(&line(&mut reader, MAX_JOB_HEADER_BYTES).unwrap().unwrap())
                .unwrap();
        assert_eq!(h2.id.as_deref(), Some("j2"));
        assert_eq!(h2.status, "error");

        // j3 strict failure -> structured error, session continues
        let h3: JobResponseHeader =
            serde_json::from_slice(&line(&mut reader, MAX_JOB_HEADER_BYTES).unwrap().unwrap())
                .unwrap();
        assert_eq!(h3.id.as_deref(), Some("j3"));
        assert_eq!(h3.status, "error");
        assert_eq!(
            h3.error.as_ref().unwrap().code,
            ErrorCode::UnsupportedFeature.as_str()
        );

        // j4 -> ok with identical PDF bytes
        let h4: JobResponseHeader =
            serde_json::from_slice(&line(&mut reader, MAX_JOB_HEADER_BYTES).unwrap().unwrap())
                .unwrap();
        assert_eq!(h4.id.as_deref(), Some("j4"));
        assert_eq!(h4.status, "ok");
        let mut b4 = vec![0u8; h4.pdf_bytes];
        reader.read_exact(&mut b4).unwrap();
        assert_eq!(b4, b1);
        assert!(reader.is_empty());
    }
}
