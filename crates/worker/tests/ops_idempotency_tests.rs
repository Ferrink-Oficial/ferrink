use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::thread;

use ferrink_worker::observability::{MetricsRegistry, hash_tenant_id, sanitize_log_text};
use ferrink_worker::ops::{JobSpec, JobStore, OpsError, PublishOutcome};
use render_core::Pdf;

fn temp_store_dir(name: &str) -> PathBuf {
    let mut dir = std::env::temp_dir();
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    dir.push(format!(
        "pdf_render_ops_{name}_{}_{nanos}",
        std::process::id()
    ));
    fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn concurrent_idempotency_race_publishes_once_and_rejects_mutated_spec() {
    let root = temp_store_dir("race");
    let store = Arc::new(JobStore::new(root.clone()).unwrap());
    let metrics = Arc::new(MetricsRegistry::new());
    let exec_count = Arc::new(AtomicU32::new(0));

    let spec = JobSpec {
        tenant_id: "tenant-a".to_string(),
        input_bytes: b"<p>Invoice #100</p>".to_vec(),
        options_canonical: "a4-strict".to_string(),
        template_version: "v1".to_string(),
    };

    let mut handles = Vec::new();
    for _ in 0..8 {
        let store = Arc::clone(&store);
        let metrics = Arc::clone(&metrics);
        let exec_count = Arc::clone(&exec_count);
        let spec = spec.clone();
        handles.push(thread::spawn(move || {
            store
                .execute_idempotent("idem-key-1", &spec, 2, &metrics, |_| {
                    exec_count.fetch_add(1, Ordering::SeqCst);
                    Ok(Pdf::from_bytes(b"%PDF-1.7\n%%EOF\n".to_vec()).unwrap())
                })
                .unwrap()
        }));
    }

    let mut published = 0;
    let mut hits = 0;
    for h in handles {
        match h.join().unwrap() {
            PublishOutcome::Published { .. } => published += 1,
            PublishOutcome::IdempotentHit { .. } => hits += 1,
        }
    }

    assert_eq!(published, 1);
    assert_eq!(hits, 7);
    assert_eq!(exec_count.load(Ordering::SeqCst), 1);
    assert_eq!(metrics.idempotency_hits_total.load(Ordering::Relaxed), 7);

    // Mutated spec with the same idempotency_key -> IdempotencyConflict
    let mutated = JobSpec {
        input_bytes: b"<p>Invoice #999</p>".to_vec(),
        ..spec
    };
    let err = store
        .execute_idempotent("idem-key-1", &mutated, 1, &metrics, |_| {
            Ok(Pdf::from_bytes(b"%PDF-1.7\n%%EOF\n".to_vec()).unwrap())
        })
        .unwrap_err();
    assert!(matches!(err, OpsError::IdempotencyConflict(_)));
    assert_eq!(
        metrics.idempotency_conflicts_total.load(Ordering::Relaxed),
        1
    );

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn retryable_failures_recover_and_log_sanitizer_redacts_secrets() {
    let root = temp_store_dir("retry");
    let store = JobStore::new(root.clone()).unwrap();
    let metrics = MetricsRegistry::new();
    let spec = JobSpec {
        tenant_id: "tenant-b".to_string(),
        input_bytes: b"<p>Retry test</p>".to_vec(),
        options_canonical: "a4".to_string(),
        template_version: "v1".to_string(),
    };

    let outcome = store
        .execute_idempotent("idem-retry-1", &spec, 3, &metrics, |attempt| {
            if attempt < 3 {
                Err(OpsError::Retryable(format!("transient fail {attempt}")))
            } else {
                Ok(Pdf::from_bytes(b"%PDF-1.7\n%%EOF\n".to_vec()).unwrap())
            }
        })
        .unwrap();

    match outcome {
        PublishOutcome::Published { manifest, pdf_path } => {
            assert_eq!(manifest.attempts, 3);
            assert!(pdf_path.exists());
        }
        other => panic!("expected Published, got {other:?}"),
    }
    assert_eq!(metrics.retries_total.load(Ordering::Relaxed), 2);

    // Log sanitization & tenant hashing
    assert!(!sanitize_log_text("auth Bearer super-secret-token").contains("super-secret-token"));
    assert!(!sanitize_log_text("AUTHORIZATION: Basic xyz").contains("xyz"));
    assert!(
        !sanitize_log_text("https://cdn.example.com/doc?token=secret123").contains("secret123")
    );
    assert!(
        !sanitize_log_text("load failed? https://cdn.example.com/doc?email=pii").contains("pii")
    );
    assert!(!sanitize_log_text("https://user:pass@cdn.example.com/doc").contains("pass"));
    assert!(!sanitize_log_text("CANARY-PII-12345").contains("CANARY-PII-12345"));
    assert_eq!(
        sanitize_log_text("<div data-pii=\"secret"),
        "[HTML/XML_CONTENT_REDACTED]"
    );
    let utf8_long = "á".repeat(150);
    assert!(sanitize_log_text(&utf8_long).ends_with("..."));
    assert_ne!(hash_tenant_id(Some("acme-corp")), "acme-corp");

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn cross_tenant_same_idempotency_key_stays_isolated() {
    let root = temp_store_dir("cross_tenant");
    let store = JobStore::new(root.clone()).unwrap();
    let metrics = MetricsRegistry::new();

    let spec_a = JobSpec {
        tenant_id: "tenant-alpha".to_string(),
        input_bytes: b"<p>Alpha secret</p>".to_vec(),
        options_canonical: "a4".to_string(),
        template_version: "v1".to_string(),
    };
    let spec_b = JobSpec {
        tenant_id: "tenant-beta".to_string(),
        input_bytes: b"<p>Beta secret</p>".to_vec(),
        options_canonical: "a4".to_string(),
        template_version: "v1".to_string(),
    };

    let out_a = store
        .execute_idempotent("shared-key-1", &spec_a, 1, &metrics, |_| {
            Ok(Pdf::from_bytes(b"%PDF-1.7\n%alpha\n%%EOF\n".to_vec()).unwrap())
        })
        .unwrap();
    let out_b = store
        .execute_idempotent("shared-key-1", &spec_b, 1, &metrics, |_| {
            Ok(Pdf::from_bytes(b"%PDF-1.7\n%beta\n%%EOF\n".to_vec()).unwrap())
        })
        .unwrap();

    match (out_a, out_b) {
        (
            PublishOutcome::Published {
                manifest: ma,
                pdf_path: pa,
            },
            PublishOutcome::Published {
                manifest: mb,
                pdf_path: pb,
            },
        ) => {
            assert_ne!(ma.tenant_hash, mb.tenant_hash);
            assert_ne!(pa, pb);
            assert_ne!(ma.pdf_sha256, mb.pdf_sha256);
            assert!(fs::read(&pa).unwrap().windows(6).any(|w| w == b"%alpha"));
            assert!(fs::read(&pb).unwrap().windows(5).any(|w| w == b"%beta"));
        }
        other => panic!("expected independent Published outcomes, got {other:?}"),
    }

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn crash_consistency_subprocess_helper() {
    use ferrink_worker::ops::PublishStage;
    let Ok(stage_name) = std::env::var("FERRINK_CRASH_STAGE") else {
        return;
    };
    let root = PathBuf::from(std::env::var("FERRINK_CRASH_STORE").unwrap());
    let target = match stage_name.as_str() {
        "before_pdf" => PublishStage::BeforePdfWrite,
        "after_pdf_before_commit" => PublishStage::AfterPdfWriteBeforeCommit,
        "after_commit" => PublishStage::AfterCommit,
        other => panic!("unknown stage: {other}"),
    };
    let store = JobStore::new(root).unwrap();
    let metrics = MetricsRegistry::new();
    let spec = JobSpec {
        tenant_id: "crash-tenant".to_string(),
        input_bytes: b"<p>Crash doc</p>".to_vec(),
        options_canonical: "a4".to_string(),
        template_version: "v1".to_string(),
    };
    let _ = store.execute_idempotent_with_hook(
        "crash-key-1",
        &spec,
        1,
        &metrics,
        |_| Ok(Pdf::from_bytes(b"%PDF-1.7\n%crash-ok\n%%EOF\n".to_vec()).unwrap()),
        |stage| {
            if stage == target {
                std::process::abort();
            }
        },
    );
}

#[test]
fn crash_recovery_before_pdf_after_pdf_and_after_commit() {
    use std::process::Command;

    let exe = std::env::current_exe().unwrap();
    let spec = JobSpec {
        tenant_id: "crash-tenant".to_string(),
        input_bytes: b"<p>Crash doc</p>".to_vec(),
        options_canonical: "a4".to_string(),
        template_version: "v1".to_string(),
    };

    for (stage, expect_hit) in [
        ("before_pdf", false),
        ("after_pdf_before_commit", false),
        ("after_commit", true),
    ] {
        let root = temp_store_dir(&format!("crash_{stage}"));
        let status = Command::new(&exe)
            .args(["--exact", "crash_consistency_subprocess_helper"])
            .env("FERRINK_CRASH_STAGE", stage)
            .env("FERRINK_CRASH_STORE", &root)
            .status()
            .unwrap();
        assert!(!status.success(), "child should abort at {stage}");

        // Orphaned lock file from aborted child must be recovered automatically.
        let store = JobStore::new(root.clone()).unwrap();
        let metrics = MetricsRegistry::new();
        let renders = AtomicU32::new(0);
        let outcome = store
            .execute_idempotent("crash-key-1", &spec, 1, &metrics, |_| {
                renders.fetch_add(1, Ordering::SeqCst);
                Ok(Pdf::from_bytes(b"%PDF-1.7\n%crash-ok\n%%EOF\n".to_vec()).unwrap())
            })
            .unwrap();

        if expect_hit {
            assert!(
                matches!(outcome, PublishOutcome::IdempotentHit { .. }),
                "expected IdempotentHit after {stage}, got {outcome:?}"
            );
            assert_eq!(renders.load(Ordering::SeqCst), 0);
        } else {
            assert!(
                matches!(outcome, PublishOutcome::Published { .. }),
                "expected Published recovery after {stage}, got {outcome:?}"
            );
            assert_eq!(renders.load(Ordering::SeqCst), 1);
        }
        let _ = fs::remove_dir_all(&root);
    }
}

#[test]
fn session_retries_retryable_errors_and_updates_metrics() {
    use ferrink_worker::session::{
        BackendOutput, JobStatus, SessionBackend, SessionConfig, SessionResponse, StructuredError,
        serve_session,
    };
    use render_core::{CancelToken, RenderInput, RenderLimits};
    use std::io::{BufRead, BufReader, Cursor, Read, Write};
    use std::sync::Mutex;

    struct FlakyBackend {
        attempts: Arc<AtomicU32>,
    }
    impl SessionBackend for FlakyBackend {
        fn engine_name(&self) -> &'static str {
            "flaky-mock"
        }
        fn revalidate_idempotent_hits(&self) -> bool {
            false
        }
        fn render_job(
            &mut self,
            _input: RenderInput,
            _tenant_id: Option<String>,
            _limits: RenderLimits,
            _cancel: CancelToken,
        ) -> Result<BackendOutput, StructuredError> {
            let n = self.attempts.fetch_add(1, Ordering::SeqCst) + 1;
            if n < 3 {
                Err(StructuredError {
                    code: "deadline_exceeded".to_string(),
                    stage: "layout".to_string(),
                    message: format!("transient {n}"),
                    retryable: true,
                })
            } else {
                Ok(BackendOutput {
                    pdf: Pdf::from_bytes(b"%PDF-1.7\n%%EOF\n".to_vec()).unwrap(),
                    stage_timings_ms: Vec::new(),
                    diagnostics: Vec::new(),
                })
            }
        }
    }

    #[derive(Clone)]
    struct SharedBuf(Arc<Mutex<Vec<u8>>>);
    impl Write for SharedBuf {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            self.0.lock().unwrap().extend_from_slice(buf);
            Ok(buf.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    let root = temp_store_dir("session_retry");
    let metrics = Arc::new(MetricsRegistry::new());
    let attempts = Arc::new(AtomicU32::new(0));
    let out = SharedBuf(Arc::new(Mutex::new(Vec::new())));
    let input = concat!(
        "{\"type\":\"render\",\"job_id\":\"r1\",\"html_base64\":\"PHA+eDwvcD4=\",\"tenant_id\":\"t1\",\"idempotency_key\":\"k1\"}\n",
        "{\"type\":\"shutdown\"}\n"
    );
    let cfg = SessionConfig {
        ops_store_dir: Some(root.clone()),
        ops_max_attempts: 3,
        ..SessionConfig::default()
    };
    serve_session(
        Cursor::new(input),
        out.clone(),
        FlakyBackend {
            attempts: Arc::clone(&attempts),
        },
        cfg,
        Arc::clone(&metrics),
    )
    .unwrap();

    let raw = out.0.lock().unwrap().clone();
    let mut reader = BufReader::new(Cursor::new(raw));
    let mut line = String::new();
    reader.read_line(&mut line).unwrap();
    let resp: SessionResponse = serde_json::from_str(line.trim()).unwrap();
    match resp {
        SessionResponse::Result {
            status: JobStatus::Ok,
            pdf_bytes: Some(len),
            ..
        } => {
            let mut pdf = vec![0u8; len];
            reader.read_exact(&mut pdf).unwrap();
            assert!(pdf.starts_with(b"%PDF-1.7"));
        }
        other => panic!("expected Ok after retries, got {other:?}"),
    }
    assert_eq!(attempts.load(Ordering::SeqCst), 3);
    assert_eq!(metrics.retries_total.load(Ordering::Relaxed), 2);
    assert!(
        metrics
            .to_prometheus()
            .contains("pdf_worker_retries_total 2\n")
    );
    let _ = fs::remove_dir_all(&root);
}
