//! Protocol v2: versioned framing, backpressure, cancellation, and per-job error recovery.

use std::collections::HashMap;
use std::ffi::OsString;
use std::io::{self, BufRead, BufReader, BufWriter, Read, Write};
use std::path::PathBuf;
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::thread;
use std::time::Instant;

use render_core::assets::sha256;
use render_core::{
    AuthorizedFileResolver, CancelToken, Diagnostic, Engine, ErrorCode, Pdf, RenderError,
    RenderInput, RenderLimits, RenderOptions,
};
use serde::{Deserialize, Serialize};

use crate::observability::{
    LogEvent, MetricsRegistry, hash_tenant_id, next_trace_id, now_ms, sanitize_log_text,
};
use crate::ops::{JobSpec, JobStore, OpsError, PublishOutcome};
use crate::protocol;

pub const PROTOCOL_V2_VERSION: u32 = 2;
pub const DEFAULT_MAX_REQUEST_BYTES: usize = 4 * 1024 * 1024;
pub const DEFAULT_MAX_PDF_BYTES: usize = 256 * 1024 * 1024;

#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(deny_unknown_fields)]
pub struct LimitOverrides {
    pub max_pages: Option<usize>,
    pub max_glyphs: Option<usize>,
    pub max_input_bytes: Option<usize>,
    pub max_pdf_bytes: Option<usize>,
    pub deadline_ms: Option<u64>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum RequestV2 {
    Hello {
        version: u32,
        #[serde(default)]
        client: Option<String>,
    },
    Ping {
        #[serde(default)]
        id: Option<String>,
    },
    Render {
        job_id: String,
        #[serde(default)]
        path: Option<PathBuf>,
        #[serde(default)]
        html_base64: Option<String>,
        #[serde(default)]
        deadline_ms: Option<u64>,
        #[serde(default)]
        tenant_id: Option<String>,
        #[serde(default)]
        idempotency_key: Option<String>,
        #[serde(default)]
        limits: Option<LimitOverrides>,
    },
    Cancel {
        job_id: String,
    },
    Shutdown,
}

#[derive(Debug, Clone, Copy, Eq, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum JobStatus {
    Ok,
    Error,
    Cancelled,
    Rejected,
}

#[derive(Debug, Clone, Eq, PartialEq, Deserialize, Serialize)]
pub struct StageTiming {
    pub stage: String,
    pub duration_ms: u64,
}

#[derive(Debug, Clone, Eq, PartialEq, Deserialize, Serialize)]
pub struct DiagnosticSummary {
    pub kind: String,
    pub code: String,
    pub stage: String,
    pub message: String,
}

#[derive(Debug, Clone, Eq, PartialEq, Deserialize, Serialize)]
pub struct StructuredError {
    pub code: String,
    pub stage: String,
    pub message: String,
    pub retryable: bool,
}

#[derive(Debug, Clone, Eq, PartialEq, Deserialize, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ResponseV2 {
    HelloAck {
        version: u32,
        engine: String,
        capabilities: Vec<String>,
    },
    Pong {
        #[serde(skip_serializing_if = "Option::is_none")]
        id: Option<String>,
    },
    Result {
        job_id: String,
        status: JobStatus,
        #[serde(skip_serializing_if = "Option::is_none")]
        pdf_bytes: Option<usize>,
        #[serde(skip_serializing_if = "Option::is_none")]
        sha256: Option<String>,
        duration_ms: u64,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        stage_timings_ms: Vec<StageTiming>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        diagnostics: Vec<DiagnosticSummary>,
        #[serde(skip_serializing_if = "Option::is_none")]
        error: Option<StructuredError>,
    },
    ProtocolError {
        code: String,
        message: String,
    },
}

#[derive(Debug, Clone)]
pub struct ServerConfigV2 {
    pub max_in_flight: usize,
    pub max_request_bytes: usize,
    pub max_pdf_bytes: usize,
    pub default_deadline_ms: Option<u64>,
    pub log_json: bool,
    pub ops_store_dir: Option<PathBuf>,
}

impl Default for ServerConfigV2 {
    fn default() -> Self {
        Self {
            max_in_flight: 4,
            max_request_bytes: DEFAULT_MAX_REQUEST_BYTES,
            max_pdf_bytes: DEFAULT_MAX_PDF_BYTES,
            default_deadline_ms: None,
            log_json: false,
            ops_store_dir: None,
        }
    }
}

pub struct BackendOutput {
    pub pdf: Pdf,
    pub stage_timings_ms: Vec<StageTiming>,
    pub diagnostics: Vec<DiagnosticSummary>,
}

pub trait V2Backend: Send {
    fn engine_name(&self) -> &'static str;

    fn render_job(
        &mut self,
        input: RenderInput,
        tenant_id: Option<String>,
        limits: RenderLimits,
        cancel: CancelToken,
    ) -> Result<BackendOutput, StructuredError>;
}

/// Native `render-core` backend for Protocol v2.
pub struct NativeV2Backend {
    engine: Engine,
    asset_dir: Option<PathBuf>,
}

impl NativeV2Backend {
    pub fn new(asset_dir: Option<PathBuf>) -> Self {
        Self {
            engine: Engine::default(),
            asset_dir,
        }
    }
}

impl V2Backend for NativeV2Backend {
    fn engine_name(&self) -> &'static str {
        "render-core-native"
    }

    fn render_job(
        &mut self,
        input: RenderInput,
        tenant_id: Option<String>,
        limits: RenderLimits,
        cancel: CancelToken,
    ) -> Result<BackendOutput, StructuredError> {
        let mut options = RenderOptions {
            limits,
            cancel_token: Some(cancel),
            tenant_id,
            ..RenderOptions::default()
        };
        if let Some(dir) = &self.asset_dir {
            options.resolver = Arc::new(AuthorizedFileResolver::with_directory(dir.clone()));
        }

        match self.engine.render_profiled(&input, &options, true) {
            Ok((output, profile)) => {
                let stage_timings_ms = profile
                    .stages
                    .into_iter()
                    .map(|(stage, dur)| StageTiming {
                        stage: stage.as_str().to_string(),
                        duration_ms: dur.as_millis() as u64,
                    })
                    .collect();
                let diagnostics = output
                    .diagnostics
                    .into_iter()
                    .map(summarize_diagnostic)
                    .collect();
                Ok(BackendOutput {
                    pdf: output.pdf,
                    stage_timings_ms,
                    diagnostics,
                })
            }
            Err(err) => Err(structured_from_render_error(&err)),
        }
    }
}

/// Persistent delegate backend that respawns its child process on per-job failure.
pub struct DelegateV2Backend {
    program: OsString,
    args: Vec<OsString>,
    child: Option<DelegateChild>,
}

struct DelegateChild {
    child: Child,
    input: BufWriter<ChildStdin>,
    output: BufReader<ChildStdout>,
}

impl DelegateChild {
    fn start(program: &OsString, args: &[OsString]) -> io::Result<Self> {
        let mut child = Command::new(program)
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()?;
        let input = BufWriter::new(child.stdin.take().expect("delegate stdin is piped"));
        let output = BufReader::new(child.stdout.take().expect("delegate stdout is piped"));
        Ok(Self {
            child,
            input,
            output,
        })
    }
}

impl Drop for DelegateChild {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl DelegateV2Backend {
    pub fn new(program: OsString, args: Vec<OsString>) -> Self {
        Self {
            program,
            args,
            child: None,
        }
    }

    fn ensure_child(&mut self) -> Result<&mut DelegateChild, StructuredError> {
        if self.child.is_none() {
            let started =
                DelegateChild::start(&self.program, &self.args).map_err(|e| StructuredError {
                    code: "delegate_spawn_failed".to_string(),
                    stage: "input".to_string(),
                    message: sanitize_log_text(&e.to_string()),
                    retryable: true,
                })?;
            self.child = Some(started);
        }
        Ok(self.child.as_mut().expect("delegate child initialized"))
    }
}

impl V2Backend for DelegateV2Backend {
    fn engine_name(&self) -> &'static str {
        "pdf-worker-delegate"
    }

    fn render_job(
        &mut self,
        input: RenderInput,
        _tenant_id: Option<String>,
        _limits: RenderLimits,
        cancel: CancelToken,
    ) -> Result<BackendOutput, StructuredError> {
        if cancel.is_cancelled() {
            return Err(StructuredError {
                code: "cancelled".to_string(),
                stage: "input".to_string(),
                message: "render cancelled before delegate execution".to_string(),
                retryable: false,
            });
        }
        if cancel.is_expired() {
            return Err(StructuredError {
                code: "deadline_exceeded".to_string(),
                stage: "input".to_string(),
                message: "render deadline exceeded before delegate execution".to_string(),
                retryable: true,
            });
        }
        let path = match input {
            RenderInput::HtmlFile { path, .. } => path,
            RenderInput::HtmlBytes { .. } => {
                return Err(StructuredError {
                    code: "unsupported_input".to_string(),
                    stage: "input".to_string(),
                    message: "delegate backend requires file path input".to_string(),
                    retryable: false,
                });
            }
        };

        let req = protocol::Request::new(path).map_err(|e| StructuredError {
            code: "invalid_input".to_string(),
            stage: "input".to_string(),
            message: sanitize_log_text(&e.to_string()),
            retryable: false,
        })?;

        let child = self.ensure_child()?;
        let res = req
            .send(&mut child.input)
            .and_then(|()| protocol::read_pdf(&mut child.output));
        match res {
            Ok(pdf) => Ok(BackendOutput {
                pdf,
                stage_timings_ms: Vec::new(),
                diagnostics: Vec::new(),
            }),
            Err(e) => {
                // Kill and reap broken delegate so next job starts cleanly.
                self.child = None;
                Err(StructuredError {
                    code: "delegate_failed".to_string(),
                    stage: "serialization".to_string(),
                    message: sanitize_log_text(&e.to_string()),
                    retryable: true,
                })
            }
        }
    }
}

fn summarize_diagnostic(d: Diagnostic) -> DiagnosticSummary {
    DiagnosticSummary {
        kind: d.kind.to_string(),
        code: d.code,
        stage: d.stage.as_str().to_string(),
        message: sanitize_log_text(&d.message),
    }
}

fn structured_from_render_error(err: &RenderError) -> StructuredError {
    let retryable = matches!(err.code, ErrorCode::DeadlineExceeded | ErrorCode::IoError);
    StructuredError {
        code: err.code.as_str().to_string(),
        stage: err.stage.as_str().to_string(),
        message: sanitize_log_text(&err.message),
        retryable,
    }
}

fn read_line_bounded(input: &mut impl BufRead, limit: usize) -> io::Result<Option<Vec<u8>>> {
    let mut output = Vec::new();
    Read::take(input, limit.saturating_add(1) as u64).read_until(b'\n', &mut output)?;
    if output.is_empty() {
        return Ok(None);
    }
    if output.len() > limit || output.pop() != Some(b'\n') {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "invalid protocol v2 line length or missing newline",
        ));
    }
    Ok(Some(output))
}

fn write_response(
    out: &Arc<Mutex<Box<dyn Write + Send>>>,
    resp: &ResponseV2,
    pdf_payload: Option<&[u8]>,
) -> io::Result<()> {
    let mut guard = out
        .lock()
        .map_err(|_| io::Error::other("output mutex poisoned"))?;
    serde_json::to_writer(&mut *guard, resp)
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
    writeln!(guard)?;
    if let Some(bytes) = pdf_payload {
        guard.write_all(bytes)?;
    }
    guard.flush()
}

struct QueuedRender {
    job_id: String,
    input: RenderInput,
    tenant_id: Option<String>,
    idempotency_key: Option<String>,
    limits: RenderLimits,
    cancel: CancelToken,
    trace_id: String,
}

fn clamp_limits(
    base: RenderLimits,
    overrides: Option<LimitOverrides>,
    default_deadline: Option<u64>,
    req_deadline: Option<u64>,
) -> RenderLimits {
    let mut limits = base;
    if let Some(ov) = overrides {
        if let Some(v) = ov.max_pages {
            limits.max_pages = limits.max_pages.min(v);
        }
        if let Some(v) = ov.max_glyphs {
            limits.max_glyphs = limits.max_glyphs.min(v);
        }
        if let Some(v) = ov.max_input_bytes {
            limits.max_input_bytes = limits.max_input_bytes.min(v);
        }
        if let Some(v) = ov.max_pdf_bytes {
            limits.max_pdf_bytes = limits.max_pdf_bytes.min(v);
        }
        if let Some(v) = ov.deadline_ms {
            limits.deadline_ms = Some(limits.deadline_ms.map_or(v, |b| b.min(v)));
        }
    }
    let effective_deadline = match (req_deadline, default_deadline) {
        (Some(a), Some(b)) => Some(a.min(b)),
        (a, b) => a.or(b),
    };
    if let Some(ms) = effective_deadline {
        limits.deadline_ms = Some(limits.deadline_ms.map_or(ms, |b| b.min(ms)));
    }
    limits
}

fn build_render_input(
    path: Option<PathBuf>,
    html_base64: Option<String>,
) -> Result<RenderInput, StructuredError> {
    match (path, html_base64) {
        (Some(p), None) => {
            if !p.is_absolute() {
                return Err(StructuredError {
                    code: "invalid_input".to_string(),
                    stage: "input".to_string(),
                    message: "source path must be absolute".to_string(),
                    retryable: false,
                });
            }
            Ok(RenderInput::from_file(p))
        }
        (None, Some(b64)) => {
            let bytes = decode_base64(&b64).map_err(|msg| StructuredError {
                code: "invalid_input".to_string(),
                stage: "input".to_string(),
                message: msg.to_string(),
                retryable: false,
            })?;
            Ok(RenderInput::from_bytes(bytes))
        }
        _ => Err(StructuredError {
            code: "invalid_input".to_string(),
            stage: "input".to_string(),
            message: "exactly one of 'path' or 'html_base64' must be provided".to_string(),
            retryable: false,
        }),
    }
}

/// Serves Protocol v2 requests over `input` and `output`, keeping the worker alive
/// across per-job errors, cancellations, and backpressure rejections.
pub fn serve_v2<R, W, B>(
    mut input: R,
    output: W,
    mut backend: B,
    config: ServerConfigV2,
    metrics: Arc<MetricsRegistry>,
) -> io::Result<()>
where
    R: BufRead,
    W: Write + Send + 'static,
    B: V2Backend + 'static,
{
    let out: Arc<Mutex<Box<dyn Write + Send>>> = Arc::new(Mutex::new(Box::new(output)));
    let max_in_flight = config.max_in_flight.max(1);
    let (tx, rx) = mpsc::sync_channel::<QueuedRender>(max_in_flight);
    let active_jobs: Arc<Mutex<HashMap<String, CancelToken>>> =
        Arc::new(Mutex::new(HashMap::new()));
    let in_flight_count = Arc::new(AtomicUsize::new(0));
    let seq = AtomicU64::new(1);

    let worker_out = Arc::clone(&out);
    let worker_active = Arc::clone(&active_jobs);
    let worker_in_flight = Arc::clone(&in_flight_count);
    let worker_metrics = Arc::clone(&metrics);
    let max_pdf_bytes = config.max_pdf_bytes;
    let log_json = config.log_json;
    let ops_store = config
        .ops_store_dir
        .as_ref()
        .map(|dir| JobStore::new(dir.clone()))
        .transpose()?;

    let worker_handle = thread::spawn(move || -> io::Result<()> {
        for job in rx {
            let start = Instant::now();
            let tenant_hash = hash_tenant_id(job.tenant_id.as_deref());
            let span_id = next_trace_id(0);
            let safe_job_id = sanitize_log_text(&job.job_id);

            let outcome = if job.cancel.is_cancelled() {
                Err(StructuredError {
                    code: "cancelled".to_string(),
                    stage: "input".to_string(),
                    message: "job cancelled while queued".to_string(),
                    retryable: false,
                })
            } else if let (Some(store), Some(idem_key)) =
                (&ops_store, job.idempotency_key.as_deref())
            {
                let spec_input = match &job.input {
                    RenderInput::HtmlBytes { bytes, .. } => bytes.clone(),
                    RenderInput::HtmlFile { path, .. } => {
                        path.to_string_lossy().as_bytes().to_vec()
                    }
                };
                let spec = JobSpec {
                    tenant_id: job
                        .tenant_id
                        .clone()
                        .unwrap_or_else(|| "default".to_string()),
                    input_bytes: spec_input,
                    options_canonical: format!("max_pdf_bytes={}", job.limits.max_pdf_bytes),
                    template_version: "v2".to_string(),
                };
                let mut captured_meta: Option<(Vec<StageTiming>, Vec<DiagnosticSummary>)> = None;
                let mut render_err: Option<StructuredError> = None;
                let store_res = store.execute_idempotent(
                    idem_key,
                    &spec,
                    1,
                    &worker_metrics,
                    |_| match backend.render_job(
                        job.input.clone(),
                        job.tenant_id.clone(),
                        job.limits,
                        job.cancel.clone(),
                    ) {
                        Ok(out_data) => {
                            captured_meta = Some((out_data.stage_timings_ms, out_data.diagnostics));
                            Ok(out_data.pdf)
                        }
                        Err(err) => {
                            render_err = Some(err.clone());
                            Err(OpsError::Fatal(err.message))
                        }
                    },
                );
                match store_res {
                    Ok(PublishOutcome::Published { pdf_path, .. })
                    | Ok(PublishOutcome::IdempotentHit { pdf_path, .. }) => {
                        let pdf_bytes = std::fs::read(&pdf_path).map_err(|e| StructuredError {
                            code: "io_error".to_string(),
                            stage: "serialization".to_string(),
                            message: sanitize_log_text(&e.to_string()),
                            retryable: false,
                        });
                        match pdf_bytes.and_then(|b| {
                            Pdf::from_bytes(b).map_err(|e| StructuredError {
                                code: "invalid_pdf".to_string(),
                                stage: "serialization".to_string(),
                                message: sanitize_log_text(&e.to_string()),
                                retryable: false,
                            })
                        }) {
                            Ok(pdf) => {
                                let (stage_timings_ms, diagnostics) =
                                    captured_meta.unwrap_or_default();
                                Ok(BackendOutput {
                                    pdf,
                                    stage_timings_ms,
                                    diagnostics,
                                })
                            }
                            Err(err) => Err(err),
                        }
                    }
                    Err(OpsError::IdempotencyConflict(msg)) => Err(StructuredError {
                        code: "idempotency_conflict".to_string(),
                        stage: "input".to_string(),
                        message: sanitize_log_text(&msg),
                        retryable: false,
                    }),
                    Err(e) => Err(render_err.unwrap_or_else(|| StructuredError {
                        code: "ops_error".to_string(),
                        stage: "serialization".to_string(),
                        message: sanitize_log_text(&e.to_string()),
                        retryable: false,
                    })),
                }
            } else {
                backend.render_job(
                    job.input,
                    job.tenant_id.clone(),
                    job.limits,
                    job.cancel.clone(),
                )
            };

            if let Ok(mut guard) = worker_active.lock() {
                guard.remove(&job.job_id);
            }
            worker_in_flight.fetch_sub(1, Ordering::SeqCst);

            let duration_ms = start.elapsed().as_millis() as u64;
            match outcome {
                Ok(out_data) => {
                    let bytes = out_data.pdf.as_bytes();
                    if bytes.len() > max_pdf_bytes {
                        let err = StructuredError {
                            code: "limit_exceeded".to_string(),
                            stage: "serialization".to_string(),
                            message: format!(
                                "PDF response ({} bytes) exceeds worker max_pdf_bytes ({max_pdf_bytes})",
                                bytes.len()
                            ),
                            retryable: false,
                        };
                        worker_metrics.record_job("error", duration_ms, 0);
                        let resp = ResponseV2::Result {
                            job_id: job.job_id.clone(),
                            status: JobStatus::Error,
                            pdf_bytes: None,
                            sha256: None,
                            duration_ms,
                            stage_timings_ms: out_data.stage_timings_ms,
                            diagnostics: out_data.diagnostics,
                            error: Some(err.clone()),
                        };
                        write_response(&worker_out, &resp, None)?;
                        if log_json {
                            LogEvent {
                                ts_ms: now_ms(),
                                level: "error",
                                trace_id: job.trace_id,
                                span_id,
                                job_id: safe_job_id,
                                tenant_hash,
                                stage: err.stage,
                                status: "error".to_string(),
                                error_code: Some(err.code),
                                duration_ms,
                                message: err.message,
                            }
                            .emit_stderr();
                        }
                        continue;
                    }

                    let digest = sha256(bytes).to_string();
                    for st in &out_data.stage_timings_ms {
                        worker_metrics.record_stage_ms(&st.stage, st.duration_ms);
                    }
                    worker_metrics.record_job("ok", duration_ms, bytes.len());
                    let resp = ResponseV2::Result {
                        job_id: job.job_id.clone(),
                        status: JobStatus::Ok,
                        pdf_bytes: Some(bytes.len()),
                        sha256: Some(digest),
                        duration_ms,
                        stage_timings_ms: out_data.stage_timings_ms,
                        diagnostics: out_data.diagnostics,
                        error: None,
                    };
                    write_response(&worker_out, &resp, Some(bytes))?;
                    if log_json {
                        LogEvent {
                            ts_ms: now_ms(),
                            level: "info",
                            trace_id: job.trace_id,
                            span_id,
                            job_id: job.job_id,
                            tenant_hash,
                            stage: "serialization".to_string(),
                            status: "ok".to_string(),
                            error_code: None,
                            duration_ms,
                            message: "render completed".to_string(),
                        }
                        .emit_stderr();
                    }
                }
                Err(err) => {
                    let status = if err.code == "cancelled" {
                        JobStatus::Cancelled
                    } else {
                        JobStatus::Error
                    };
                    let status_str = if status == JobStatus::Cancelled {
                        "cancelled"
                    } else {
                        "error"
                    };
                    worker_metrics.record_job(status_str, duration_ms, 0);
                    let resp = ResponseV2::Result {
                        job_id: job.job_id.clone(),
                        status,
                        pdf_bytes: None,
                        sha256: None,
                        duration_ms,
                        stage_timings_ms: Vec::new(),
                        diagnostics: Vec::new(),
                        error: Some(err.clone()),
                    };
                    write_response(&worker_out, &resp, None)?;
                    if log_json {
                        LogEvent {
                            ts_ms: now_ms(),
                            level: "warn",
                            trace_id: job.trace_id,
                            span_id,
                            job_id: job.job_id,
                            tenant_hash,
                            stage: err.stage,
                            status: status_str.to_string(),
                            error_code: Some(err.code),
                            duration_ms,
                            message: err.message,
                        }
                        .emit_stderr();
                    }
                }
            }
        }
        Ok(())
    });

    let engine_name = "pdf-worker-v2".to_string();
    let mut reader_err: Option<io::Error> = None;

    loop {
        let frame = match read_line_bounded(&mut input, config.max_request_bytes) {
            Ok(Some(f)) => f,
            Ok(None) => break, // clean EOF
            Err(e) => {
                let _ = write_response(
                    &out,
                    &ResponseV2::ProtocolError {
                        code: "invalid_frame".to_string(),
                        message: sanitize_log_text(&e.to_string()),
                    },
                    None,
                );
                reader_err = Some(e);
                break;
            }
        };

        let req: RequestV2 = match serde_json::from_slice(&frame) {
            Ok(r) => r,
            Err(e) => {
                let err = io::Error::new(io::ErrorKind::InvalidData, e);
                let _ = write_response(
                    &out,
                    &ResponseV2::ProtocolError {
                        code: "invalid_json".to_string(),
                        message: sanitize_log_text(&err.to_string()),
                    },
                    None,
                );
                reader_err = Some(err);
                break;
            }
        };

        match req {
            RequestV2::Hello { version, .. } => {
                if version != PROTOCOL_V2_VERSION {
                    let err = io::Error::new(
                        io::ErrorKind::InvalidData,
                        format!(
                            "unsupported protocol version {version}; expected {PROTOCOL_V2_VERSION}"
                        ),
                    );
                    let _ = write_response(
                        &out,
                        &ResponseV2::ProtocolError {
                            code: "unsupported_version".to_string(),
                            message: err.to_string(),
                        },
                        None,
                    );
                    reader_err = Some(err);
                    break;
                }
                write_response(
                    &out,
                    &ResponseV2::HelloAck {
                        version: PROTOCOL_V2_VERSION,
                        engine: engine_name.clone(),
                        capabilities: vec![
                            "cancel".to_string(),
                            "backpressure".to_string(),
                            "structured_errors".to_string(),
                            "tenant_isolation".to_string(),
                        ],
                    },
                    None,
                )?;
            }
            RequestV2::Ping { id } => {
                write_response(&out, &ResponseV2::Pong { id }, None)?;
            }
            RequestV2::Cancel { job_id } => {
                if let Ok(guard) = active_jobs.lock()
                    && let Some(token) = guard.get(&job_id)
                {
                    token.cancel();
                }
            }
            RequestV2::Shutdown => break,
            RequestV2::Render {
                job_id,
                path,
                html_base64,
                deadline_ms,
                tenant_id,
                idempotency_key,
                limits: overrides,
            } => {
                if job_id.trim().is_empty() {
                    metrics.record_job("error", 0, 0);
                    write_response(
                        &out,
                        &ResponseV2::Result {
                            job_id,
                            status: JobStatus::Error,
                            pdf_bytes: None,
                            sha256: None,
                            duration_ms: 0,
                            stage_timings_ms: Vec::new(),
                            diagnostics: Vec::new(),
                            error: Some(StructuredError {
                                code: "invalid_input".to_string(),
                                stage: "input".to_string(),
                                message: "job_id must not be empty".to_string(),
                                retryable: false,
                            }),
                        },
                        None,
                    )?;
                    continue;
                }

                let render_input = match build_render_input(path, html_base64) {
                    Ok(inp) => inp,
                    Err(err) => {
                        metrics.record_job("error", 0, 0);
                        write_response(
                            &out,
                            &ResponseV2::Result {
                                job_id,
                                status: JobStatus::Error,
                                pdf_bytes: None,
                                sha256: None,
                                duration_ms: 0,
                                stage_timings_ms: Vec::new(),
                                diagnostics: Vec::new(),
                                error: Some(err),
                            },
                            None,
                        )?;
                        continue;
                    }
                };

                // Backpressure check without blocking reader thread.
                let current = in_flight_count.load(Ordering::SeqCst);
                if current >= max_in_flight {
                    metrics.record_job("rejected", 0, 0);
                    write_response(
                        &out,
                        &ResponseV2::Result {
                            job_id,
                            status: JobStatus::Rejected,
                            pdf_bytes: None,
                            sha256: None,
                            duration_ms: 0,
                            stage_timings_ms: Vec::new(),
                            diagnostics: Vec::new(),
                            error: Some(StructuredError {
                                code: "overloaded".to_string(),
                                stage: "input".to_string(),
                                message: format!(
                                    "worker at max_in_flight capacity ({max_in_flight})"
                                ),
                                retryable: true,
                            }),
                        },
                        None,
                    )?;
                    continue;
                }

                let base_limits = RenderLimits {
                    max_pdf_bytes: config.max_pdf_bytes,
                    ..RenderLimits::default()
                };
                let limits = clamp_limits(
                    base_limits,
                    overrides,
                    config.default_deadline_ms,
                    deadline_ms,
                );
                let cancel = CancelToken::with_deadline_ms(limits.deadline_ms);
                let duplicate = if let Ok(mut guard) = active_jobs.lock() {
                    if guard.contains_key(&job_id) {
                        true
                    } else {
                        guard.insert(job_id.clone(), cancel.clone());
                        false
                    }
                } else {
                    false
                };
                if duplicate {
                    metrics.record_job("error", 0, 0);
                    write_response(
                        &out,
                        &ResponseV2::Result {
                            job_id,
                            status: JobStatus::Error,
                            pdf_bytes: None,
                            sha256: None,
                            duration_ms: 0,
                            stage_timings_ms: Vec::new(),
                            diagnostics: Vec::new(),
                            error: Some(StructuredError {
                                code: "invalid_input".to_string(),
                                stage: "input".to_string(),
                                message: "duplicate in-flight job_id".to_string(),
                                retryable: false,
                            }),
                        },
                        None,
                    )?;
                    continue;
                }
                in_flight_count.fetch_add(1, Ordering::SeqCst);

                let trace_id = next_trace_id(seq.fetch_add(1, Ordering::Relaxed));
                let job = QueuedRender {
                    job_id: job_id.clone(),
                    input: render_input,
                    tenant_id,
                    idempotency_key,
                    limits,
                    cancel,
                    trace_id,
                };
                if let Err(err) = tx.try_send(job) {
                    let (rejected, code, msg) = match err {
                        mpsc::TrySendError::Full(r) => (
                            r,
                            "overloaded",
                            format!("worker queue full ({max_in_flight})"),
                        ),
                        mpsc::TrySendError::Disconnected(r) => (
                            r,
                            "worker_stopped",
                            "worker thread disconnected".to_string(),
                        ),
                    };
                    if let Ok(mut guard) = active_jobs.lock() {
                        guard.remove(&rejected.job_id);
                    }
                    in_flight_count.fetch_sub(1, Ordering::SeqCst);
                    metrics.record_job("rejected", 0, 0);
                    write_response(
                        &out,
                        &ResponseV2::Result {
                            job_id: rejected.job_id,
                            status: JobStatus::Rejected,
                            pdf_bytes: None,
                            sha256: None,
                            duration_ms: 0,
                            stage_timings_ms: Vec::new(),
                            diagnostics: Vec::new(),
                            error: Some(StructuredError {
                                code: code.to_string(),
                                stage: "input".to_string(),
                                message: msg,
                                retryable: true,
                            }),
                        },
                        None,
                    )?;
                }
            }
        }
    }

    drop(tx);
    let worker_res = worker_handle
        .join()
        .map_err(|_| io::Error::other("protocol v2 worker thread panicked"))?;
    worker_res?;
    if let Some(err) = reader_err {
        return Err(err);
    }
    Ok(())
}

/// Decodes standard RFC 4648 base64 (ignoring ASCII whitespace).
pub fn decode_base64(input: &str) -> Result<Vec<u8>, &'static str> {
    let mut buf = Vec::with_capacity(input.len() * 3 / 4);
    let mut acc: u32 = 0;
    let mut bits: u8 = 0;
    let mut padding = 0usize;
    let mut chars_seen = 0usize;

    for b in input.bytes() {
        if b.is_ascii_whitespace() {
            continue;
        }
        chars_seen += 1;
        if b == b'=' {
            padding += 1;
            continue;
        }
        if padding > 0 {
            return Err("invalid base64 padding");
        }
        let val = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return Err("invalid base64 character"),
        };
        acc = (acc << 6) | u32::from(val);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            buf.push(((acc >> bits) & 0xff) as u8);
        }
    }
    if padding > 2 || chars_seen % 4 == 1 || (padding == 0 && bits >= 6) {
        return Err("invalid base64 length or padding");
    }
    Ok(buf)
}
