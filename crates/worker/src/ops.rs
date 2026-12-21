//! Atomic artifact publication, idempotency bound to immutable specs, and bounded retries.

use std::fmt;
use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use render_core::Pdf;
use render_core::assets::sha256;
use serde::{Deserialize, Serialize};

use crate::observability::{MetricsRegistry, hash_tenant_id, now_ms, sanitize_log_text};

static TMP_NONCE: AtomicU64 = AtomicU64::new(1);

/// Observable publication stage passed to [`JobStore::execute_idempotent_with_hook`]
/// for crash-consistency verification.
#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub enum PublishStage {
    BeforePdfWrite,
    AfterPdfWriteBeforeCommit,
    AfterCommit,
}

/// Immutable rendering specification bound to an idempotency key.
#[derive(Debug, Clone, Eq, PartialEq)]
pub struct JobSpec {
    pub tenant_id: String,
    pub input_bytes: Vec<u8>,
    pub options_canonical: String,
    pub template_version: String,
}

impl JobSpec {
    pub fn spec_hash(&self) -> String {
        let mut buf = Vec::new();
        for part in [
            self.tenant_id.as_bytes(),
            self.input_bytes.as_slice(),
            self.options_canonical.as_bytes(),
            self.template_version.as_bytes(),
        ] {
            buf.extend_from_slice(&(part.len() as u64).to_be_bytes());
            buf.extend_from_slice(part);
        }
        sha256(&buf).to_string()
    }
}

#[derive(Debug, Clone, Eq, PartialEq, Deserialize, Serialize)]
pub struct CommitManifest {
    pub idempotency_key: String,
    pub tenant_hash: String,
    pub spec_hash: String,
    pub pdf_sha256: String,
    pub pdf_bytes: usize,
    pub artifact_rel_path: String,
    pub attempts: u32,
    pub committed_at_ms: u64,
}

#[derive(Debug, Clone, Eq, PartialEq)]
pub enum PublishOutcome {
    Published {
        manifest: CommitManifest,
        pdf_path: PathBuf,
    },
    IdempotentHit {
        manifest: CommitManifest,
        pdf_path: PathBuf,
    },
}

#[derive(Debug, Clone, Eq, PartialEq)]
pub enum OpsError {
    IdempotencyConflict(String),
    Retryable(String),
    Fatal(String),
    LockTimeout(String),
}

impl fmt::Display for OpsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::IdempotencyConflict(m) => write!(f, "idempotency conflict: {m}"),
            Self::Retryable(m) => write!(f, "retryable error: {m}"),
            Self::Fatal(m) => write!(f, "fatal error: {m}"),
            Self::LockTimeout(m) => write!(f, "lock timeout: {m}"),
        }
    }
}

impl std::error::Error for OpsError {}

struct LockGuard {
    path: PathBuf,
}

impl Drop for LockGuard {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}

/// Filesystem-backed atomic publication and idempotency store.
#[derive(Debug, Clone)]
pub struct JobStore {
    root: PathBuf,
}

impl JobStore {
    pub fn new(root: PathBuf) -> std::io::Result<Self> {
        for sub in ["artifacts", "commits", "locks", "tmp"] {
            fs::create_dir_all(root.join(sub))?;
        }
        Ok(Self { root })
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    fn key_hash(key: &str) -> String {
        sha256(key.as_bytes()).to_string()
    }

    fn artifact_paths(&self, tenant_hash: &str, key_hash: &str) -> (PathBuf, PathBuf, String) {
        let rel = format!("artifacts/{tenant_hash}/{key_hash}.pdf");
        let pdf_path = self.root.join(&rel);
        let commit_path = self
            .root
            .join("commits")
            .join(tenant_hash)
            .join(format!("{key_hash}.json"));
        (pdf_path, commit_path, rel)
    }

    fn check_committed(
        &self,
        tenant_hash: &str,
        key_hash: &str,
        spec_hash: &str,
    ) -> Result<Option<(CommitManifest, PathBuf)>, OpsError> {
        let (pdf_path, commit_path, _) = self.artifact_paths(tenant_hash, key_hash);
        if !commit_path.exists() {
            return Ok(None);
        }
        let raw = fs::read(&commit_path)
            .map_err(|e| OpsError::Fatal(format!("failed reading commit manifest: {e}")))?;
        let manifest: CommitManifest = serde_json::from_slice(&raw)
            .map_err(|e| OpsError::Fatal(format!("corrupt commit manifest: {e}")))?;

        if manifest.spec_hash != spec_hash {
            return Err(OpsError::IdempotencyConflict(format!(
                "key '{}' already committed with spec_hash {} (got {})",
                sanitize_log_text(&manifest.idempotency_key),
                manifest.spec_hash,
                spec_hash
            )));
        }

        let pdf_bytes = fs::read(&pdf_path)
            .map_err(|e| OpsError::Fatal(format!("committed PDF missing: {e}")))?;
        let actual_sha = sha256(&pdf_bytes).to_string();
        if actual_sha != manifest.pdf_sha256 {
            return Err(OpsError::Fatal(format!(
                "committed PDF digest mismatch: expected {}, got {}",
                manifest.pdf_sha256, actual_sha
            )));
        }
        Ok(Some((manifest, pdf_path)))
    }

    fn acquire_lock(&self, tenant_hash: &str, key_hash: &str) -> Result<LockGuard, OpsError> {
        let lock_path = self
            .root
            .join("locks")
            .join(format!("{tenant_hash}_{key_hash}.lock"));
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            match OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&lock_path)
            {
                Ok(mut f) => {
                    let _ = writeln!(f, "{}:{}", std::process::id(), now_ms());
                    return Ok(LockGuard { path: lock_path });
                }
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                    if is_stale_lock(&lock_path) {
                        let _ = fs::remove_file(&lock_path);
                        continue;
                    }
                    if Instant::now() >= deadline {
                        return Err(OpsError::LockTimeout(format!(
                            "timed out waiting for lock {}",
                            lock_path.display()
                        )));
                    }
                    thread::sleep(Duration::from_millis(10));
                }
                Err(e) => {
                    return Err(OpsError::Fatal(format!("lock creation failed: {e}")));
                }
            }
        }
    }

    /// Executes `render_fn` idempotently for `(spec.tenant_id, idempotency_key)`,
    /// retrying retryable failures up to `max_attempts` and publishing atomically.
    pub fn execute_idempotent<F>(
        &self,
        idempotency_key: &str,
        spec: &JobSpec,
        max_attempts: u32,
        metrics: &MetricsRegistry,
        render_fn: F,
    ) -> Result<PublishOutcome, OpsError>
    where
        F: FnMut(u32) -> Result<Pdf, OpsError>,
    {
        self.execute_idempotent_with_hook(
            idempotency_key,
            spec,
            max_attempts,
            metrics,
            render_fn,
            |_| {},
        )
    }

    /// Same as [`Self::execute_idempotent`], invoking `on_stage` at atomic publication boundaries.
    pub fn execute_idempotent_with_hook<F, H>(
        &self,
        idempotency_key: &str,
        spec: &JobSpec,
        max_attempts: u32,
        metrics: &MetricsRegistry,
        mut render_fn: F,
        mut on_stage: H,
    ) -> Result<PublishOutcome, OpsError>
    where
        F: FnMut(u32) -> Result<Pdf, OpsError>,
        H: FnMut(PublishStage),
    {
        if idempotency_key.trim().is_empty() {
            return Err(OpsError::Fatal(
                "idempotency_key must not be empty".to_string(),
            ));
        }

        let tenant_hash = hash_tenant_id(Some(&spec.tenant_id));
        let key_hash = Self::key_hash(idempotency_key);
        let spec_hash = spec.spec_hash();

        match self.check_committed(&tenant_hash, &key_hash, &spec_hash) {
            Ok(Some((manifest, pdf_path))) => {
                metrics
                    .idempotency_hits_total
                    .fetch_add(1, Ordering::Relaxed);
                return Ok(PublishOutcome::IdempotentHit { manifest, pdf_path });
            }
            Err(e @ OpsError::IdempotencyConflict(_)) => {
                metrics
                    .idempotency_conflicts_total
                    .fetch_add(1, Ordering::Relaxed);
                return Err(e);
            }
            Err(e) => return Err(e),
            Ok(None) => {}
        }

        let _guard = self.acquire_lock(&tenant_hash, &key_hash)?;

        // Double-check after acquiring lock in case another worker committed while we waited.
        match self.check_committed(&tenant_hash, &key_hash, &spec_hash) {
            Ok(Some((manifest, pdf_path))) => {
                metrics
                    .idempotency_hits_total
                    .fetch_add(1, Ordering::Relaxed);
                return Ok(PublishOutcome::IdempotentHit { manifest, pdf_path });
            }
            Err(e @ OpsError::IdempotencyConflict(_)) => {
                metrics
                    .idempotency_conflicts_total
                    .fetch_add(1, Ordering::Relaxed);
                return Err(e);
            }
            Err(e) => return Err(e),
            Ok(None) => {}
        }

        let max_tries = max_attempts.max(1);
        let mut last_err = None;
        let mut rendered = None;
        let mut attempts_used = 0u32;

        for attempt in 1..=max_tries {
            attempts_used = attempt;
            if attempt > 1 {
                metrics.retries_total.fetch_add(1, Ordering::Relaxed);
            }
            match render_fn(attempt) {
                Ok(pdf) => {
                    rendered = Some(pdf);
                    break;
                }
                Err(OpsError::Retryable(msg)) => {
                    last_err = Some(OpsError::Retryable(msg));
                }
                Err(e) => return Err(e),
            }
        }

        let pdf = match rendered {
            Some(p) => p,
            None => {
                return Err(
                    last_err.unwrap_or_else(|| OpsError::Fatal("render failed".to_string()))
                );
            }
        };

        let (pdf_path, commit_path, rel) = self.artifact_paths(&tenant_hash, &key_hash);
        if let Some(parent) = pdf_path.parent() {
            fs::create_dir_all(parent)
                .map_err(|e| OpsError::Fatal(format!("create artifact dir failed: {e}")))?;
        }
        if let Some(parent) = commit_path.parent() {
            fs::create_dir_all(parent)
                .map_err(|e| OpsError::Fatal(format!("create commit dir failed: {e}")))?;
        }

        // Remove any orphaned temp files for this (tenant, key) left behind by a prior crash.
        self.cleanup_orphan_tmps(&tenant_hash, &key_hash);

        on_stage(PublishStage::BeforePdfWrite);

        let pdf_bytes = pdf.as_bytes();
        let pdf_sha256 = sha256(pdf_bytes).to_string();
        let nonce = TMP_NONCE.fetch_add(1, Ordering::Relaxed);
        let tmp_pdf = self.root.join("tmp").join(format!(
            "{tenant_hash}.{key_hash}.{}.{attempts_used}.{nonce}.pdf.tmp",
            std::process::id()
        ));
        write_synced_and_rename(&tmp_pdf, &pdf_path, pdf_bytes)?;

        on_stage(PublishStage::AfterPdfWriteBeforeCommit);

        let manifest = CommitManifest {
            idempotency_key: sanitize_log_text(idempotency_key),
            tenant_hash: tenant_hash.clone(),
            spec_hash,
            pdf_sha256,
            pdf_bytes: pdf_bytes.len(),
            artifact_rel_path: rel,
            attempts: attempts_used,
            committed_at_ms: now_ms(),
        };
        let manifest_bytes = serde_json::to_vec_pretty(&manifest)
            .map_err(|e| OpsError::Fatal(format!("serialize manifest failed: {e}")))?;
        let tmp_manifest = self.root.join("tmp").join(format!(
            "{tenant_hash}.{key_hash}.{}.{attempts_used}.{nonce}.json.tmp",
            std::process::id()
        ));
        write_synced_and_rename(&tmp_manifest, &commit_path, &manifest_bytes)?;

        on_stage(PublishStage::AfterCommit);

        Ok(PublishOutcome::Published { manifest, pdf_path })
    }

    fn cleanup_orphan_tmps(&self, tenant_hash: &str, key_hash: &str) {
        let prefix = format!("{tenant_hash}.{key_hash}.");
        let Ok(entries) = fs::read_dir(self.root.join("tmp")) else {
            return;
        };
        for entry in entries.flatten() {
            if let Some(name) = entry.file_name().to_str()
                && name.starts_with(&prefix)
                && name.ends_with(".tmp")
            {
                let _ = fs::remove_file(entry.path());
            }
        }
    }
}

fn is_stale_lock(lock_path: &Path) -> bool {
    let Ok(contents) = fs::read_to_string(lock_path) else {
        return false;
    };
    let mut parts = contents.trim().split(':');
    let Some(pid_str) = parts.next() else {
        return false;
    };
    let Some(ts_str) = parts.next() else {
        return false;
    };
    let Ok(pid) = pid_str.parse::<u32>() else {
        return false;
    };
    let Ok(ts_ms) = ts_str.parse::<u64>() else {
        return false;
    };
    #[cfg(target_os = "linux")]
    {
        let proc_dir = format!("/proc/{pid}");
        if !Path::new(&proc_dir).exists() {
            return true;
        }
        if let Ok(stat) = fs::read_to_string(format!("{proc_dir}/stat"))
            && let Some(rparen) = stat.rfind(')')
            && let Some(state) = stat[rparen + 1..].trim_start().chars().next()
            && state == 'Z'
        {
            return true;
        }
    }
    now_ms().saturating_sub(ts_ms) > 60_000
}

fn write_synced_and_rename(
    tmp_path: &Path,
    final_path: &Path,
    bytes: &[u8],
) -> Result<(), OpsError> {
    let mut file = File::create(tmp_path)
        .map_err(|e| OpsError::Fatal(format!("create temp file {}: {e}", tmp_path.display())))?;
    if let Err(e) = file.write_all(bytes).and_then(|()| file.sync_all()) {
        let _ = fs::remove_file(tmp_path);
        return Err(OpsError::Fatal(format!(
            "write/sync temp file {}: {e}",
            tmp_path.display()
        )));
    }
    drop(file);
    fs::rename(tmp_path, final_path).map_err(|e| {
        let _ = fs::remove_file(tmp_path);
        OpsError::Fatal(format!(
            "atomic rename {} -> {}: {e}",
            tmp_path.display(),
            final_path.display()
        ))
    })?;
    #[cfg(unix)]
    if let Some(parent) = final_path.parent()
        && let Ok(dir) = File::open(parent)
    {
        let _ = dir.sync_all();
    }
    Ok(())
}
