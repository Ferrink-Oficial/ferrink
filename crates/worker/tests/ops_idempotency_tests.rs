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
