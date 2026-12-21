//! Session protocol: versioned framing, backpressure, cancellation, and per-job error recovery.

use std::collections::HashMap;
use std::ffi::OsString;
use std::io::{self, BufRead, BufReader, BufWriter, Read, Write};
use std::path::PathBuf;
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::thread;
use std::time::{Duration, Instant};

#[cfg(unix)]
use std::os::unix::process::CommandExt;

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

pub const SESSION_PROTOCOL_VERSION: u32 = 1;
pub const DEFAULT_MAX_REQUEST_BYTES: usize = 4 * 1024 * 1024;
pub const DEFAULT_MAX_PDF_BYTES: usize = 256 * 1024 * 1024;

#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(deny_unknown_fields)]
pub struct LimitOverrides {
    pub max_pages: Option<usize>,
    pub max_glyphs: Option<usize>,
    pub max_input_bytes: Option<usize>,
    pub max_pdf_bytes: Option<usize>,
    pub max_table_cells: Option<usize>,
    pub deadline_ms: Option<u64>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum SessionRequest {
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
        deterministic: Option<bool>,
        #[serde(default)]
        limits: Option<Box<LimitOverrides>>,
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
pub enum SessionResponse {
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
pub struct SessionConfig {
    pub max_in_flight: usize,
    pub max_request_bytes: usize,
    pub max_pdf_bytes: usize,
    pub default_deadline_ms: Option<u64>,
    pub log_json: bool,
    pub ops_store_dir: Option<PathBuf>,
    pub ops_max_attempts: u32,
    pub deterministic: bool,
}

impl Default for SessionConfig {
    fn default() -> Self {
        Self {
            max_in_flight: 4,
            max_request_bytes: DEFAULT_MAX_REQUEST_BYTES,
            max_pdf_bytes: DEFAULT_MAX_PDF_BYTES,
            default_deadline_ms: None,
            log_json: false,
            ops_store_dir: None,
            ops_max_attempts: 1,
            deterministic: false,
        }
    }
}

pub struct BackendOutput {
    pub pdf: Pdf,
    pub stage_timings_ms: Vec<StageTiming>,
    pub diagnostics: Vec<DiagnosticSummary>,
}

pub trait SessionBackend: Send {
    fn engine_name(&self) -> &'static str;

    /// Whether a file input can be rendered from captured bytes with its original base URI.
    fn supports_frozen_file_input(&self) -> bool {
        false
    }

    /// Whether cached output must be checked against mutable external dependencies.
    fn revalidate_idempotent_hits(&self) -> bool {
        true
    }

    /// Identifies the backend configuration used to render an idempotent job.
    fn idempotency_backend_config(&self) -> String {
        String::new()
    }

    /// Configures deterministic binary mode for subsequent `render_job` calls.
    fn set_deterministic(&mut self, _deterministic: bool) {}

    fn render_job(
        &mut self,
        input: RenderInput,
        tenant_id: Option<String>,
        limits: RenderLimits,
        cancel: CancelToken,
    ) -> Result<BackendOutput, StructuredError>;
}

/// Native `render-core` backend for session protocol.
pub struct NativeSessionBackend {
    engine: Engine,
    asset_dir: Option<PathBuf>,
    deterministic: bool,
}

impl NativeSessionBackend {
    pub fn new(asset_dir: Option<PathBuf>) -> Self {
        Self {
            engine: Engine::default(),
            asset_dir,
            deterministic: false,
        }
    }
}

impl SessionBackend for NativeSessionBackend {
    fn supports_frozen_file_input(&self) -> bool {
        true
    }

    fn revalidate_idempotent_hits(&self) -> bool {
        self.asset_dir.is_some()
    }

    fn idempotency_backend_config(&self) -> String {
        match &self.asset_dir {
            None => "native:deny-all".to_string(),
            Some(path) => {
                let canonical = std::fs::canonicalize(path).unwrap_or_else(|_| path.clone());
                format!("native:authorized-directory:{canonical:?}")
            }
        }
    }

    fn engine_name(&self) -> &'static str {
        "render-core-native"
    }

    fn set_deterministic(&mut self, deterministic: bool) {
        self.deterministic = deterministic;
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
            deterministic: self.deterministic,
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
pub struct DelegateSessionBackend {
    program: OsString,
    args: Vec<OsString>,
    child: Option<DelegateChild>,
}

struct DelegateChild {
    child: Arc<Mutex<Child>>,
    input: BufWriter<ChildStdin>,
    output: BufReader<ChildStdout>,
}

impl DelegateChild {
    fn start(program: &OsString, args: &[OsString]) -> io::Result<Self> {
        let mut command = Command::new(program);
        command
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped());
        // A separate process group lets cancellation also stop descendants that inherit pipes.
        #[cfg(unix)]
        command.process_group(0);
        let mut child = command.spawn()?;
        let input = BufWriter::new(child.stdin.take().expect("delegate stdin is piped"));
        let output = BufReader::new(child.stdout.take().expect("delegate stdout is piped"));
        Ok(Self {
            child: Arc::new(Mutex::new(child)),
            input,
            output,
        })
    }
}

fn terminate_delegate(child: &mut Child) {
    // Only signal a group while its leader is still alive, avoiding a reused group ID.
    #[cfg(unix)]
    if matches!(child.try_wait(), Ok(None)) {
        let _ = nix::sys::signal::killpg(
            nix::unistd::Pid::from_raw(child.id() as i32),
            nix::sys::signal::Signal::SIGKILL,
        );
    }
    let _ = child.kill();
    let _ = child.wait();
}

impl Drop for DelegateChild {
    fn drop(&mut self) {
        if let Ok(mut child) = self.child.lock() {
            terminate_delegate(&mut child);
        }
    }
}

impl DelegateSessionBackend {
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

impl SessionBackend for DelegateSessionBackend {
    fn idempotency_backend_config(&self) -> String {
        format!("delegate:{:?}:{:?}", self.program, self.args)
    }

    fn engine_name(&self) -> &'static str {
        "pdf-worker-delegate"
    }

    fn render_job(
        &mut self,
        input: RenderInput,
        _tenant_id: Option<String>,
        limits: RenderLimits,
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

        self.ensure_child()?;
        let mut child = self.child.take().expect("delegate was started");
        let child_handle = Arc::clone(&child.child);
        let (tx, rx) = mpsc::sync_channel(1);
        thread::spawn(move || {
            let result = req.send(&mut child.input).and_then(|()| {
                protocol::read_pdf_with_limit(&mut child.output, limits.max_pdf_bytes)
            });
            let _ = tx.send((child, result));
        });
        loop {
            match rx.recv_timeout(Duration::from_millis(10)) {
                Ok((child, Ok(pdf))) => {
                    if cancel.is_cancelled() || cancel.is_expired() {
                        let expired = cancel.is_expired() && !cancel.is_cancelled();
                        return Err(StructuredError {
                            code: if expired {
                                "deadline_exceeded"
                            } else {
                                "cancelled"
                            }
                            .to_string(),
                            stage: "serialization".into(),
                            message: "delegate completed after cancellation or deadline".into(),
                            retryable: expired,
                        });
                    }
                    self.child = Some(child);
                    return Ok(BackendOutput {
                        pdf,
                        stage_timings_ms: Vec::new(),
                        diagnostics: Vec::new(),
                    });
                }
                Ok((_child, Err(e))) => {
                    let limit_exceeded = protocol::is_pdf_size_limit(&e);
                    return Err(StructuredError {
                        code: if limit_exceeded {
                            "limit_exceeded"
                        } else {
                            "delegate_failed"
                        }
                        .to_string(),
                        stage: "serialization".to_string(),
                        message: sanitize_log_text(&e.to_string()),
                        retryable: !limit_exceeded,
                    });
                }
                Err(mpsc::RecvTimeoutError::Disconnected) => {
                    return Err(StructuredError {
                        code: "delegate_failed".to_string(),
                        stage: "serialization".to_string(),
                        message: "delegate I/O thread terminated".to_string(),
                        retryable: true,
                    });
                }
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    if cancel.is_cancelled() || cancel.is_expired() {
                        if let Ok(mut process) = child_handle.lock() {
                            terminate_delegate(&mut process);
                        }
                        let expired = cancel.is_expired() && !cancel.is_cancelled();
                        return Err(StructuredError {
                            code: if expired {
                                "deadline_exceeded"
                            } else {
                                "cancelled"
                            }
                            .to_string(),
                            stage: "input".to_string(),
                            message: "delegate interrupted while awaiting its response".to_string(),
                            retryable: expired,
                        });
                    }
                }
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

fn write_response(
    out: &Arc<Mutex<Box<dyn Write + Send>>>,
    resp: &SessionResponse,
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

fn idempotency_input(
    input: &RenderInput,
    limits: &RenderLimits,
    freeze_file: bool,
) -> Result<(Vec<u8>, RenderInput), StructuredError> {
    let (label, bytes, render_input) = match input {
        RenderInput::HtmlBytes {
            bytes,
            encoding,
            base_uri,
        } => {
            if bytes.len() > limits.max_input_bytes {
                return Err(input_limit_error());
            }
            (
                format!("bytes:{encoding:?}:{base_uri:?}"),
                bytes.clone(),
                input.clone(),
            )
        }
        RenderInput::HtmlFile { path, encoding } => {
            let file = std::fs::File::open(path).map_err(|err| StructuredError {
                code: "io_error".into(),
                stage: "input".into(),
                message: sanitize_log_text(&format!("failed to read input: {err}")),
                retryable: false,
            })?;
            let mut bytes = Vec::new();
            file.take(limits.max_input_bytes.saturating_add(1) as u64)
                .read_to_end(&mut bytes)
                .map_err(|err| StructuredError {
                    code: "io_error".into(),
                    stage: "input".into(),
                    message: sanitize_log_text(&err.to_string()),
                    retryable: false,
                })?;
            if bytes.len() > limits.max_input_bytes {
                return Err(input_limit_error());
            }
            let render_input = if freeze_file {
                RenderInput::HtmlBytes {
                    bytes: bytes.clone(),
                    encoding: *encoding,
                    base_uri: Some(path.display().to_string()),
                }
            } else {
                input.clone()
            };
            (
                format!("file:{encoding:?}:{}", path.display()),
                bytes,
                render_input,
            )
        }
    };
    let mut result = (label.len() as u64).to_be_bytes().to_vec();
    result.extend_from_slice(label.as_bytes());
    result.extend_from_slice(&bytes);
    Ok((result, render_input))
}

fn input_limit_error() -> StructuredError {
    StructuredError {
        code: "limit_exceeded".into(),
        stage: "input".into(),
        message: "input exceeds max_input_bytes".into(),
        retryable: false,
    }
}

fn read_committed_pdf(path: &std::path::Path) -> Result<Pdf, StructuredError> {
    let bytes = std::fs::read(path).map_err(|err| StructuredError {
        code: "io_error".into(),
        stage: "serialization".into(),
        message: sanitize_log_text(&err.to_string()),
        retryable: false,
    })?;
    Pdf::from_bytes(bytes).map_err(|err| StructuredError {
        code: "invalid_pdf".into(),
        stage: "serialization".into(),
        message: sanitize_log_text(&err.to_string()),
        retryable: false,
    })
}

struct QueuedRender {
    job_id: String,
    input: RenderInput,
    tenant_id: Option<String>,
    idempotency_key: Option<String>,
    deterministic: bool,
    limits: RenderLimits,
    cancel: CancelToken,
    trace_id: String,
}

fn clamp_limits(
    base: RenderLimits,
    overrides: Option<Box<LimitOverrides>>,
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
        if let Some(v) = ov.max_table_cells {
            limits.max_table_cells = limits.max_table_cells.min(v);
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

/// Serves session protocol requests over `input` and `output`, keeping the worker alive
/// across per-job errors, cancellations, and backpressure rejections.
pub fn serve_session<R, W, B>(
    mut input: R,
    output: W,
    mut backend: B,
    config: SessionConfig,
    metrics: Arc<MetricsRegistry>,
) -> io::Result<()>
where
    R: BufRead,
    W: Write + Send + 'static,
    B: SessionBackend + 'static,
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

    let ops_max_attempts = config.ops_max_attempts.max(1);
    let default_deterministic = config.deterministic;

    let engine_name = backend.engine_name().to_string();
    let job_engine_name = engine_name.clone();
    let worker_handle = thread::spawn(move || -> io::Result<()> {
        for job in rx {
            let start = Instant::now();
            let tenant_hash = hash_tenant_id(job.tenant_id.as_deref());
            let span_id = next_trace_id(0);
            let safe_job_id = sanitize_log_text(&job.job_id);
            backend.set_deterministic(job.deterministic);

            let outcome = if job.cancel.is_cancelled() {
                Err(StructuredError {
                    code: "cancelled".to_string(),
                    stage: "input".to_string(),
                    message: "job cancelled while queued".to_string(),
                    retryable: false,
                })
            } else if job.cancel.is_expired() {
                Err(StructuredError {
                    code: "deadline_exceeded".to_string(),
                    stage: "input".to_string(),
                    message: "job deadline exceeded while queued".to_string(),
                    retryable: true,
                })
            } else if let (Some(store), Some(idem_key)) =
                (&ops_store, job.idempotency_key.as_deref())
            {
                match idempotency_input(
                    &job.input,
                    &job.limits,
                    backend.supports_frozen_file_input(),
                ) {
                    Err(err) => Err(err),
                    Ok((spec_input, render_input)) => {
                        let tenant_id = match &job.tenant_id {
                            Some(id) => format!("tenant:{}:{id}", id.len()),
                            None => "anonymous".to_string(),
                        };
                        let spec = JobSpec {
                            tenant_id,
                            input_bytes: spec_input,
                            options_canonical: format!(
                                "limits={:?};deterministic={};backend={:?}",
                                job.limits,
                                job.deterministic,
                                backend.idempotency_backend_config()
                            ),
                            template_version: format!("session-v1:{job_engine_name}"),
                        };
                        let mut captured_meta: Option<(Vec<StageTiming>, Vec<DiagnosticSummary>)> =
                            None;
                        let mut render_err: Option<StructuredError> = None;
                        let store_res = store.execute_idempotent(
                            idem_key,
                            &spec,
                            ops_max_attempts,
                            &worker_metrics,
                            |_| match backend.render_job(
                                render_input.clone(),
                                job.tenant_id.clone(),
                                job.limits,
                                job.cancel.clone(),
                            ) {
                                Ok(out_data) => {
                                    captured_meta =
                                        Some((out_data.stage_timings_ms, out_data.diagnostics));
                                    Ok(out_data.pdf)
                                }
                                Err(err) => {
                                    let is_retryable = err.retryable;
                                    let msg = err.message.clone();
                                    render_err = Some(err);
                                    if is_retryable {
                                        Err(OpsError::Retryable(msg))
                                    } else {
                                        Err(OpsError::Fatal(msg))
                                    }
                                }
                            },
                        );
                        match store_res {
                            Ok(PublishOutcome::Published { pdf_path, .. }) => {
                                read_committed_pdf(&pdf_path).map(|pdf| {
                                    let (stage_timings_ms, diagnostics) =
                                        captured_meta.unwrap_or_default();
                                    BackendOutput {
                                        pdf,
                                        stage_timings_ms,
                                        diagnostics,
                                    }
                                })
                            }
                            Ok(PublishOutcome::IdempotentHit { pdf_path, .. }) => {
                                if backend.revalidate_idempotent_hits() {
                                    // A delegate or authorized asset directory may change independently of the HTML.
                                    // Re-render before returning a cached artifact so changed output is not served silently.
                                    worker_metrics
                                        .idempotency_hits_total
                                        .fetch_sub(1, Ordering::Relaxed);
                                    read_committed_pdf(&pdf_path).and_then(|previous| {
                                        match backend.render_job(
                                            render_input.clone(), job.tenant_id.clone(), job.limits, job.cancel.clone(),
                                        ) {
                                            Err(err) => Err(err),
                                            Ok(current) if previous == current.pdf => {
                                                worker_metrics.idempotency_hits_total.fetch_add(1, Ordering::Relaxed);
                                                Ok(current)
                                            }
                                            Ok(_) => {
                                                worker_metrics.idempotency_conflicts_total.fetch_add(1, Ordering::Relaxed);
                                                Err(StructuredError {
                                                    code: "idempotency_conflict".into(), stage: "input".into(),
                                                    message: "rendered output changed for an existing idempotency key".into(), retryable: false,
                                                })
                                            }
                                        }
                                    })
                                } else {
                                    read_committed_pdf(&pdf_path).map(|pdf| BackendOutput {
                                        pdf,
                                        stage_timings_ms: Vec::new(),
                                        diagnostics: Vec::new(),
                                    })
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
                    }
                }
            } else {
                backend.render_job(
                    job.input,
                    job.tenant_id.clone(),
                    job.limits,
                    job.cancel.clone(),
                )
            };

            let outcome = match outcome {
                Ok(_) if job.cancel.is_cancelled() => Err(StructuredError {
                    code: "cancelled".into(),
                    stage: "serialization".into(),
                    message: "job cancelled before response".into(),
                    retryable: false,
                }),
                Ok(_) if job.cancel.is_expired() => Err(StructuredError {
                    code: "deadline_exceeded".into(),
                    stage: "serialization".into(),
                    message: "job deadline exceeded before response".into(),
                    retryable: true,
                }),
                other => other,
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
                        let resp = SessionResponse::Result {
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
                    let resp = SessionResponse::Result {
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
                            job_id: safe_job_id,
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
                    let resp = SessionResponse::Result {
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
                            job_id: safe_job_id,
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

    let mut reader_err: Option<(io::Error, SessionResponse)> = None;

    loop {
        let frame = match protocol::read_line_bounded(&mut input, config.max_request_bytes) {
            Ok(Some(f)) => f,
            Ok(None) => break, // clean EOF
            Err(e) => {
                let response = SessionResponse::ProtocolError {
                    code: "invalid_frame".to_string(),
                    message: sanitize_log_text(&e.to_string()),
                };
                reader_err = Some((e, response));
                break;
            }
        };

        let req: SessionRequest = match serde_json::from_slice(&frame) {
            Ok(r) => r,
            Err(e) => {
                let err = io::Error::new(io::ErrorKind::InvalidData, e);
                let response = SessionResponse::ProtocolError {
                    code: "invalid_json".to_string(),
                    message: sanitize_log_text(&err.to_string()),
                };
                reader_err = Some((err, response));
                break;
            }
        };

        match req {
            SessionRequest::Hello { version, .. } => {
                if version != SESSION_PROTOCOL_VERSION {
                    let err = io::Error::new(
                        io::ErrorKind::InvalidData,
                        format!(
                            "unsupported protocol version {version}; expected {SESSION_PROTOCOL_VERSION}"
                        ),
                    );
                    let response = SessionResponse::ProtocolError {
                        code: "unsupported_version".to_string(),
                        message: err.to_string(),
                    };
                    reader_err = Some((err, response));
                    break;
                }
                write_response(
                    &out,
                    &SessionResponse::HelloAck {
                        version: SESSION_PROTOCOL_VERSION,
                        engine: engine_name.clone(),
                        capabilities: vec![
                            "cancel".to_string(),
                            "backpressure".to_string(),
                            "structured_errors".to_string(),
                            "tenant_isolation".to_string(),
                            "deterministic".to_string(),
                            "ops_idempotency".to_string(),
                        ],
                    },
                    None,
                )?;
            }
            SessionRequest::Ping { id } => {
                write_response(&out, &SessionResponse::Pong { id }, None)?;
            }
            SessionRequest::Cancel { job_id } => {
                if let Ok(guard) = active_jobs.lock()
                    && let Some(token) = guard.get(&job_id)
                {
                    token.cancel();
                }
            }
            SessionRequest::Shutdown => break,
            SessionRequest::Render {
                job_id,
                path,
                html_base64,
                deadline_ms,
                tenant_id,
                idempotency_key,
                deterministic,
                limits: overrides,
            } => {
                if job_id.trim().is_empty() {
                    metrics.record_job("error", 0, 0);
                    write_response(
                        &out,
                        &SessionResponse::Result {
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
                            &SessionResponse::Result {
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
                        &SessionResponse::Result {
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
                        &SessionResponse::Result {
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
                    deterministic: deterministic.unwrap_or(default_deterministic),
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
                        &SessionResponse::Result {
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
        .map_err(|_| io::Error::other("session protocol worker thread panicked"))?;
    worker_res?;
    if let Some((err, response)) = reader_err {
        write_response(&out, &response, None)?;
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
