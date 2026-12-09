//! Structured sanitized JSON logging, metrics, and trace correlation.

use std::collections::BTreeMap;
use std::io::{self, Write};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use render_core::assets::sha256;
use serde::Serialize;

/// Generates a deterministic-format trace or span ID from current time and sequence.
pub fn next_trace_id(seq: u64) -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let digest = sha256(format!("{nanos}:{seq}").as_bytes());
    format!("{digest}")[..16].to_string()
}

/// Hashes a tenant identifier so logs and manifests never expose raw tenant IDs.
pub fn hash_tenant_id(tenant_id: Option<&str>) -> String {
    match tenant_id {
        Some(id) if !id.is_empty() => format!("{}", sha256(id.as_bytes()))[..16].to_string(),
        _ => "default".to_string(),
    }
}

/// Redacts secrets, tokens, query parameters, and potential HTML/PII payloads from log text.
pub fn sanitize_log_text(raw: &str) -> String {
    let mut out = raw.replace(['\r', '\n', '\t'], " ");
    let lower = out.to_ascii_lowercase();

    for marker in [
        "bearer ",
        "authorization:",
        "password=",
        "\"password\":",
        "secret=",
        "\"secret\":",
        "token=",
        "\"token\":",
        "api_key=",
        "cookie:",
        "sig=",
        "sas=",
        "canary-",
    ] {
        if let Some(pos) = lower.find(marker) {
            out.truncate(pos);
            out.push_str("[REDACTED]");
            break;
        }
    }

    // Redact URL userinfo (://user:pass@host) and URL query strings (?...) anywhere in the string.
    if let Some(scheme_end) = out.find("://") {
        let after_scheme = &out[scheme_end + 3..];
        let auth_end = after_scheme
            .find(['/', '?', ' '])
            .unwrap_or(after_scheme.len());
        if after_scheme[..auth_end].contains('@') {
            let mut prefix = out[..scheme_end + 3].to_string();
            prefix.push_str("[REDACTED_AUTH]");
            out = prefix;
        }
    }

    let mut search_from = 0;
    while let Some(rel_q) = out[search_from..].find('?') {
        let q = search_from + rel_q;
        let token_start = out[..q].rfind(' ').map_or(0, |s| s + 1);
        let token_prefix = &out[token_start..q];
        if token_prefix.contains("://") || token_prefix.contains('/') {
            let suffix_end = out[q..].find(' ').map_or(out.len(), |s| q + s);
            out.replace_range(q..suffix_end, "?[REDACTED]");
            search_from = q + "?[REDACTED]".len();
        } else {
            search_from = q + 1;
        }
    }

    if out.contains('<')
        && (out.contains('>')
            || out.as_bytes().windows(2).any(|w| {
                w[0] == b'<' && (w[1].is_ascii_alphabetic() || w[1] == b'/' || w[1] == b'!')
            }))
    {
        return "[HTML/XML_CONTENT_REDACTED]".to_string();
    }

    if out.len() > 200 {
        let mut end = 200;
        while end > 0 && !out.is_char_boundary(end) {
            end -= 1;
        }
        out.truncate(end);
        out.push_str("...");
    }
    out
}

#[derive(Debug, Clone, Serialize)]
pub struct LogEvent {
    pub ts_ms: u64,
    pub level: &'static str,
    pub trace_id: String,
    pub span_id: String,
    pub job_id: String,
    pub tenant_hash: String,
    pub stage: String,
    pub status: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error_code: Option<String>,
    pub duration_ms: u64,
    pub message: String,
}

impl LogEvent {
    pub fn emit_stderr(&self) {
        let Ok(line) = serde_json::to_string(self) else {
            return;
        };
        let mut err = io::stderr().lock();
        let _ = writeln!(err, "{line}");
    }
}

pub fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

/// Thread-safe worker metrics registry exportable in JSON or Prometheus text format.
#[derive(Debug, Default)]
pub struct MetricsRegistry {
    pub jobs_ok: AtomicU64,
    pub jobs_error: AtomicU64,
    pub jobs_cancelled: AtomicU64,
    pub jobs_rejected: AtomicU64,
    pub retries_total: AtomicU64,
    pub idempotency_hits_total: AtomicU64,
    pub idempotency_conflicts_total: AtomicU64,
    pub sandbox_kills_total: AtomicU64,
    pub duration_ms_sum: AtomicU64,
    pub duration_ms_max: AtomicU64,
    pub pdf_bytes_total: AtomicU64,
    stages: Mutex<BTreeMap<String, u64>>,
}

impl MetricsRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn record_job(&self, status: &str, duration_ms: u64, pdf_bytes: usize) {
        match status {
            "ok" => {
                self.jobs_ok.fetch_add(1, Ordering::Relaxed);
                self.pdf_bytes_total
                    .fetch_add(pdf_bytes as u64, Ordering::Relaxed);
            }
            "cancelled" => {
                self.jobs_cancelled.fetch_add(1, Ordering::Relaxed);
            }
            "rejected" => {
                self.jobs_rejected.fetch_add(1, Ordering::Relaxed);
            }
            _ => {
                self.jobs_error.fetch_add(1, Ordering::Relaxed);
            }
        }
        self.duration_ms_sum
            .fetch_add(duration_ms, Ordering::Relaxed);
        let mut prev = self.duration_ms_max.load(Ordering::Relaxed);
        while duration_ms > prev {
            match self.duration_ms_max.compare_exchange_weak(
                prev,
                duration_ms,
                Ordering::Relaxed,
                Ordering::Relaxed,
            ) {
                Ok(_) => break,
                Err(actual) => prev = actual,
            }
        }
    }

    pub fn record_stage_ms(&self, stage: &str, duration_ms: u64) {
        if let Ok(mut guard) = self.stages.lock() {
            let entry = guard.entry(stage.to_string()).or_insert(0);
            *entry = entry.saturating_add(duration_ms);
        }
    }

    pub fn to_json(&self) -> serde_json::Value {
        let stages = self.stages.lock().map(|g| g.clone()).unwrap_or_default();
        serde_json::json!({
            "jobs_ok": self.jobs_ok.load(Ordering::Relaxed),
            "jobs_error": self.jobs_error.load(Ordering::Relaxed),
            "jobs_cancelled": self.jobs_cancelled.load(Ordering::Relaxed),
            "jobs_rejected": self.jobs_rejected.load(Ordering::Relaxed),
            "retries_total": self.retries_total.load(Ordering::Relaxed),
            "idempotency_hits_total": self.idempotency_hits_total.load(Ordering::Relaxed),
            "idempotency_conflicts_total": self.idempotency_conflicts_total.load(Ordering::Relaxed),
            "sandbox_kills_total": self.sandbox_kills_total.load(Ordering::Relaxed),
            "duration_ms_sum": self.duration_ms_sum.load(Ordering::Relaxed),
            "duration_ms_max": self.duration_ms_max.load(Ordering::Relaxed),
            "pdf_bytes_total": self.pdf_bytes_total.load(Ordering::Relaxed),
            "stage_duration_ms_sum": stages,
        })
    }

    pub fn to_prometheus(&self) -> String {
        format!(
            concat!(
                "# TYPE pdf_worker_jobs_total counter\n",
                "pdf_worker_jobs_total{{status=\"ok\"}} {}\n",
                "pdf_worker_jobs_total{{status=\"error\"}} {}\n",
                "pdf_worker_jobs_total{{status=\"cancelled\"}} {}\n",
                "pdf_worker_jobs_total{{status=\"rejected\"}} {}\n",
                "# TYPE pdf_worker_retries_total counter\n",
                "pdf_worker_retries_total {}\n",
                "# TYPE pdf_worker_idempotency_hits_total counter\n",
                "pdf_worker_idempotency_hits_total {}\n",
                "# TYPE pdf_worker_idempotency_conflicts_total counter\n",
                "pdf_worker_idempotency_conflicts_total {}\n",
                "# TYPE pdf_worker_sandbox_kills_total counter\n",
                "pdf_worker_sandbox_kills_total {}\n",
                "# TYPE pdf_worker_pdf_bytes_total counter\n",
                "pdf_worker_pdf_bytes_total {}\n",
            ),
            self.jobs_ok.load(Ordering::Relaxed),
            self.jobs_error.load(Ordering::Relaxed),
            self.jobs_cancelled.load(Ordering::Relaxed),
            self.jobs_rejected.load(Ordering::Relaxed),
            self.retries_total.load(Ordering::Relaxed),
            self.idempotency_hits_total.load(Ordering::Relaxed),
            self.idempotency_conflicts_total.load(Ordering::Relaxed),
            self.sandbox_kills_total.load(Ordering::Relaxed),
            self.pdf_bytes_total.load(Ordering::Relaxed),
        )
    }
}
