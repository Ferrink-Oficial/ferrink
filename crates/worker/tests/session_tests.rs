use std::io::{BufRead, BufReader, Cursor, Read, Write};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use ferrink_worker::observability::MetricsRegistry;
use ferrink_worker::session::{
    JobStatus, NativeSessionBackend, SessionBackend, SessionConfig, SessionResponse,
    StructuredError, serve_session,
};
use render_core::{CancelToken, Pdf, RenderInput, RenderLimits};

struct SlowOnceBackend {
    delay: Duration,
}

impl SessionBackend for SlowOnceBackend {
    fn engine_name(&self) -> &'static str {
        "slow-mock"
    }

    fn render_job(
        &mut self,
        _input: RenderInput,
        _tenant_id: Option<String>,
        _limits: RenderLimits,
        cancel: CancelToken,
    ) -> Result<ferrink_worker::session::BackendOutput, StructuredError> {
        let steps = 20;
        let step_dur = self.delay / steps;
        for _ in 0..steps {
            if cancel.is_cancelled() {
                return Err(StructuredError {
                    code: "cancelled".to_string(),
                    stage: "layout".to_string(),
                    message: "cancelled in mock".to_string(),
                    retryable: false,
                });
            }
            thread::sleep(step_dur);
        }
        Ok(ferrink_worker::session::BackendOutput {
            pdf: Pdf::from_bytes(b"%PDF-1.7\n%%EOF\n".to_vec()).unwrap(),
            stage_timings_ms: Vec::new(),
            diagnostics: Vec::new(),
        })
    }
}

fn read_session_responses(raw: &[u8]) -> Vec<(SessionResponse, Vec<u8>)> {
    let mut reader = BufReader::new(Cursor::new(raw));
    let mut out = Vec::new();
    loop {
        let mut line = String::new();
        let n = reader.read_line(&mut line).unwrap();
        if n == 0 {
            break;
        }
        let resp: SessionResponse = serde_json::from_str(line.trim_end()).unwrap();
        let mut pdf = Vec::new();
        if let SessionResponse::Result {
            status: JobStatus::Ok,
            pdf_bytes: Some(len),
            ..
        } = &resp
        {
            pdf.resize(*len, 0);
            reader.read_exact(&mut pdf).unwrap();
        }
        out.push((resp, pdf));
    }
    out
}

#[derive(Clone)]
struct SharedBuffer(Arc<Mutex<Vec<u8>>>);

impl Write for SharedBuffer {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(buf);
        Ok(buf.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

#[test]
fn rejects_wrong_version_malformed_and_oversized_frames() {
    let metrics = Arc::new(MetricsRegistry::new());
    let cfg = SessionConfig {
        max_request_bytes: 256,
        ..SessionConfig::default()
    };

    // Wrong version
    let out = SharedBuffer(Arc::new(Mutex::new(Vec::new())));
    let res = serve_session(
        Cursor::new(b"{\"type\":\"hello\",\"version\":99}\n"),
        out.clone(),
        NativeSessionBackend::new(None),
        cfg.clone(),
        Arc::clone(&metrics),
    );
    assert!(res.is_err());
    let frames = read_session_responses(&out.0.lock().unwrap());
    assert!(matches!(frames[0].0, SessionResponse::ProtocolError { .. }));

    // Malformed JSON
    let out = SharedBuffer(Arc::new(Mutex::new(Vec::new())));
    let res = serve_session(
        Cursor::new(b"{not-json\n"),
        out.clone(),
        NativeSessionBackend::new(None),
        cfg.clone(),
        Arc::clone(&metrics),
    );
    assert!(res.is_err());
    let frames = read_session_responses(&out.0.lock().unwrap());
    assert!(matches!(frames[0].0, SessionResponse::ProtocolError { .. }));

    // Oversized frame
    let big = vec![b' '; 300];
    let out = SharedBuffer(Arc::new(Mutex::new(Vec::new())));
    let res = serve_session(
        Cursor::new(big),
        out.clone(),
        NativeSessionBackend::new(None),
        cfg,
        metrics,
    );
    assert!(res.is_err());
    let frames = read_session_responses(&out.0.lock().unwrap());
    assert!(matches!(frames[0].0, SessionResponse::ProtocolError { .. }));
}

#[test]
fn backpressure_rejects_excess_in_flight_without_crashing() {
    let metrics = Arc::new(MetricsRegistry::new());
    let cfg = SessionConfig {
        max_in_flight: 1,
        ..SessionConfig::default()
    };
    let out = SharedBuffer(Arc::new(Mutex::new(Vec::new())));
    let input = concat!(
        "{\"type\":\"render\",\"job_id\":\"j1\",\"html_base64\":\"PHA+MTwvcD4=\"}\n",
        "{\"type\":\"render\",\"job_id\":\"j2\",\"html_base64\":\"PHA+MjwvcD4=\"}\n",
        "{\"type\":\"shutdown\"}\n"
    );
    serve_session(
        Cursor::new(input.as_bytes()),
        out.clone(),
        SlowOnceBackend {
            delay: Duration::from_millis(80),
        },
        cfg,
        metrics,
    )
    .unwrap();

    let frames = read_session_responses(&out.0.lock().unwrap());
    assert_eq!(frames.len(), 2);
    let statuses: Vec<(String, JobStatus)> = frames
        .iter()
        .map(|(r, _)| match r {
            SessionResponse::Result { job_id, status, .. } => (job_id.clone(), *status),
            other => panic!("unexpected frame: {other:?}"),
        })
        .collect();
    assert!(statuses.contains(&("j1".to_string(), JobStatus::Ok)));
    assert!(statuses.contains(&("j2".to_string(), JobStatus::Rejected)));
}

#[test]
fn real_subprocess_survives_errors_and_cancellation_in_order() {
    let bin = env!("CARGO_BIN_EXE_pdf-worker");
    let mut child = Command::new(bin)
        .args(["--session", "--native", "--log-json"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();

    let mut stdin = child.stdin.take().unwrap();
    // "<!doctype html><html><body><p>OK</p></body></html>" base64
    let ok_b64 = "PCFET0NUWVBFIGh0bWw+PGh0bWw+PGJvZHk+PHA+T0s8L3A+PC9ib2R5PjwvaHRtbD4=";
    // "<!doctype html><html><body><div style=\"display:grid\">x</div></body></html>" base64 (strict unsupported)
    let bad_b64 = "PCFET0NUWVBFIGh0bWw+PGh0bWw+PGJvZHk+PGRpdiBzdHlsZT0iZGlzcGxheTpncmlkIj54PC9kaXY+PC9ib2R5PjwvaHRtbD4=";

    let script = format!(
        concat!(
            "{{\"type\":\"hello\",\"version\":1,\"client\":\"rust-test\"}}\n",
            "{{\"type\":\"ping\",\"id\":\"p1\"}}\n",
            "{{\"type\":\"render\",\"job_id\":\"job-1\",\"html_base64\":\"{ok}\"}}\n",
            "{{\"type\":\"render\",\"job_id\":\"job-2-relpath\",\"path\":\"relative.html\"}}\n",
            "{{\"type\":\"render\",\"job_id\":\"job-3-strict\",\"html_base64\":\"{bad}\"}}\n",
            "{{\"type\":\"render\",\"job_id\":\"job-4-cancel\",\"html_base64\":\"{ok}\"}}\n",
            "{{\"type\":\"cancel\",\"job_id\":\"job-4-cancel\"}}\n",
            "{{\"type\":\"render\",\"job_id\":\"job-5-recover\",\"html_base64\":\"{ok}\"}}\n"
        ),
        ok = ok_b64,
        bad = bad_b64
    );
    stdin.write_all(script.as_bytes()).unwrap();
    drop(stdin); // clean EOF

    let output = child.wait_with_output().unwrap();
    assert!(
        output.status.success(),
        "worker exited with {:?}, stderr: {}",
        output.status,
        String::from_utf8_lossy(&output.stderr)
    );

    let frames = read_session_responses(&output.stdout);
    assert!(matches!(
        frames[0].0,
        SessionResponse::HelloAck { version: 1, .. }
    ));
    assert!(matches!(frames[1].0, SessionResponse::Pong { .. }));

    let find_job = |id: &str| {
        frames
            .iter()
            .position(|(r, _)| matches!(r, SessionResponse::Result { job_id, .. } if job_id == id))
            .unwrap_or_else(|| panic!("missing job {id} in {frames:?}"))
    };

    let idx_1 = find_job("job-1");
    let idx_2 = find_job("job-2-relpath");
    let idx_3 = find_job("job-3-strict");
    let idx_5 = find_job("job-5-recover");
    // Worker-executed jobs maintain FIFO order.
    assert!(idx_1 < idx_3 && idx_3 < idx_5);

    match &frames[idx_1] {
        (
            SessionResponse::Result {
                status: JobStatus::Ok,
                pdf_bytes: Some(n),
                ..
            },
            pdf,
        ) => {
            assert_eq!(pdf.len(), *n);
            assert!(pdf.starts_with(b"%PDF-"));
        }
        other => panic!("unexpected job-1: {other:?}"),
    }

    match &frames[idx_2].0 {
        SessionResponse::Result {
            status: JobStatus::Error,
            error: Some(err),
            ..
        } => assert_eq!(err.code, "invalid_input"),
        other => panic!("unexpected job-2: {other:?}"),
    }

    match &frames[idx_3].0 {
        SessionResponse::Result {
            status: JobStatus::Error,
            error: Some(err),
            ..
        } => assert_eq!(err.code, "unsupported_feature"),
        other => panic!("unexpected job-3: {other:?}"),
    }

    match &frames[idx_5] {
        (
            SessionResponse::Result {
                status: JobStatus::Ok,
                ..
            },
            pdf,
        ) => assert!(pdf.starts_with(b"%PDF-")),
        other => panic!("unexpected job-5: {other:?}"),
    }
}

#[test]
fn cli_rejects_missing_values_and_conflicting_modes() {
    let worker = env!("CARGO_BIN_EXE_pdf-worker");
    for args in [
        vec!["--session", "--native", "--metrics-file"],
        vec!["--session", "--native", "--ops-store"],
        vec!["--session", "--native", "--delegate", "echo"],
        vec!["--sandbox", "--allow-ro-path"],
        vec!["--native", "--allow-asset-dir", "--job-protocol"],
        vec!["--sandbox", "--job-dir", "--"],
        vec!["--session", "--native", "--allow-asset-dir", "--log-json"],
    ] {
        let output = Command::new(worker).args(args).output().unwrap();
        assert!(!output.status.success());
    }
}

#[test]
fn session_logs_redact_job_ids_on_success_and_failure() {
    let worker = env!("CARGO_BIN_EXE_pdf-worker");
    let mut child = Command::new(worker)
        .args(["--session", "--native", "--log-json"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let request = concat!(
        "{\"type\":\"hello\",\"version\":1,\"client\":\"test\"}\n",
        "{\"type\":\"render\",\"job_id\":\"token=secret-success\",\"html_base64\":\"PHA+SGk8L3A+\"}\n",
        "{\"type\":\"render\",\"job_id\":\"token=secret-failure\",\"html_base64\":\"/w==\"}\n",
        "{\"type\":\"shutdown\"}\n",
    );
    child
        .stdin
        .take()
        .unwrap()
        .write_all(request.as_bytes())
        .unwrap();
    let out = child.wait_with_output().unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(!stderr.contains("secret-success"), "{stderr}");
    assert!(!stderr.contains("secret-failure"), "{stderr}");
    assert!(stderr.contains("REDACTED"), "{stderr}");
}

#[test]
fn fatal_protocol_error_is_last_after_queued_job_and_hello_names_backend() {
    let out = SharedBuffer(Arc::new(Mutex::new(Vec::new())));
    let input = concat!(
        "{\"type\":\"hello\",\"version\":1,\"client\":\"test\"}\n",
        "{\"type\":\"render\",\"job_id\":\"queued\",\"html_base64\":\"PHA+eDwvcD4=\"}\n",
        "not-json\n",
    );
    let result = serve_session(
        Cursor::new(input),
        out.clone(),
        SlowOnceBackend {
            delay: Duration::from_millis(100),
        },
        SessionConfig::default(),
        Arc::new(MetricsRegistry::new()),
    );
    assert!(result.is_err());
    let frames = read_session_responses(&out.0.lock().unwrap());
    assert!(
        matches!(&frames[0].0, SessionResponse::HelloAck { engine, .. } if engine == "slow-mock")
    );
    assert!(matches!(&frames[1].0, SessionResponse::Result { job_id, .. } if job_id == "queued"));
    assert!(matches!(
        &frames[2].0,
        SessionResponse::ProtocolError { .. }
    ));
    assert_eq!(frames.len(), 3);
}

#[cfg(unix)]
#[test]
fn delegate_deadlines_and_cancellation_interrupt_hung_child() {
    use ferrink_worker::session::DelegateSessionBackend;
    use std::ffi::OsString;
    use std::sync::mpsc;
    use std::time::Instant;

    for deadline in [false, true] {
        let mut backend = DelegateSessionBackend::new(
            OsString::from("/bin/sh"),
            vec!["-c".into(), "exec sleep 10".into()],
        );
        let token = if deadline {
            CancelToken::with_deadline(Duration::from_millis(150))
        } else {
            CancelToken::new()
        };
        let worker_token = token.clone();
        let (tx, rx) = mpsc::channel();
        let start = Instant::now();
        thread::spawn(move || {
            let result = backend.render_job(
                RenderInput::from_file("/tmp/ferrink-test.html"),
                None,
                RenderLimits::default(),
                worker_token,
            );
            tx.send(result.err().map(|e| e.code)).unwrap();
        });
        if !deadline {
            thread::sleep(Duration::from_millis(150));
            token.cancel();
        }
        let error = rx
            .recv_timeout(Duration::from_secs(3))
            .expect("hung delegate was not interrupted");
        assert_eq!(
            error.as_deref(),
            Some(if deadline {
                "deadline_exceeded"
            } else {
                "cancelled"
            })
        );
        assert!(start.elapsed() < Duration::from_secs(3));
    }
}

#[cfg(unix)]
#[test]
fn delegate_rejects_pdf_length_over_job_limit_before_reading_body() {
    use ferrink_worker::session::DelegateSessionBackend;
    let mut backend = DelegateSessionBackend::new(
        "/bin/sh".into(),
        vec!["-c".into(), "printf '100000\\n'; exec sleep 10".into()],
    );
    let limits = RenderLimits {
        max_pdf_bytes: 100,
        ..RenderLimits::default()
    };
    let start = std::time::Instant::now();
    let result = backend.render_job(
        RenderInput::from_file("/tmp/ferrink-test.html"),
        None,
        limits,
        CancelToken::new(),
    );
    assert_eq!(
        result.err().map(|e| e.code).as_deref(),
        Some("limit_exceeded")
    );
    assert!(start.elapsed() < Duration::from_secs(3));
}

#[cfg(unix)]
#[test]
fn delegate_restarts_after_cancelled_job() {
    use ferrink_worker::session::DelegateSessionBackend;
    use std::sync::mpsc;
    let marker = std::env::temp_dir().join(format!(
        "ferrink-delegate-restart-{}-{:?}",
        std::process::id(),
        thread::current().id()
    ));
    let script = format!(
        "if [ -e '{}' ]; then printf '15\\n%%PDF-1.7\\n%%%%EOF\\n'; exec sleep 2; else touch '{}'; exec sleep 10; fi",
        marker.display(),
        marker.display()
    );
    let mut backend =
        DelegateSessionBackend::new("/bin/sh".into(), vec!["-c".into(), script.into()]);
    let token = CancelToken::new();
    let cancel = token.clone();
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        let first = backend.render_job(
            RenderInput::from_file("/tmp/ferrink-test.html"),
            None,
            RenderLimits::default(),
            token,
        );
        tx.send((backend, first.err().map(|e| e.code))).unwrap();
    });
    thread::sleep(Duration::from_millis(200));
    cancel.cancel();
    let (mut backend, first) = rx
        .recv_timeout(Duration::from_secs(3))
        .expect("delegate did not stop");
    assert_eq!(first.as_deref(), Some("cancelled"));
    let next = backend.render_job(
        RenderInput::from_file("/tmp/ferrink-test.html"),
        None,
        RenderLimits::default(),
        CancelToken::with_deadline(Duration::from_secs(3)),
    );
    assert!(next.is_ok(), "next job failed after cancellation");
    let _ = std::fs::remove_file(marker);
}

#[test]
fn idempotency_distinguishes_file_content_limits_and_anonymous_tenants() {
    let dir = std::env::temp_dir().join(format!(
        "ferrink-idempotency-review-{}-{:?}",
        std::process::id(),
        thread::current().id()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("input.html");
    std::fs::write(&file, "<p>first</p>").unwrap();
    let cfg = SessionConfig {
        ops_store_dir: Some(dir.join("store")),
        ..SessionConfig::default()
    };
    let run = |tenant: Option<&str>, key: &str, pages: u32| {
        let mut request = serde_json::json!({"type":"render", "job_id":"job", "path":file, "idempotency_key":key, "limits":{"max_pages":pages}});
        if let Some(tenant) = tenant {
            request["tenant_id"] = serde_json::json!(tenant);
        }
        let input = format!("{}\n{{\"type\":\"shutdown\"}}\n", request);
        let out = SharedBuffer(Arc::new(Mutex::new(Vec::new())));
        serve_session(
            Cursor::new(input),
            out.clone(),
            SlowOnceBackend {
                delay: Duration::ZERO,
            },
            cfg.clone(),
            Arc::new(MetricsRegistry::new()),
        )
        .unwrap();
        let mut responses = read_session_responses(&out.0.lock().unwrap());
        responses.remove(0).0
    };
    assert!(matches!(
        run(None, "key", 5),
        SessionResponse::Result {
            status: JobStatus::Ok,
            ..
        }
    ));
    assert!(matches!(
        run(None, "key", 5),
        SessionResponse::Result {
            status: JobStatus::Ok,
            ..
        }
    ));
    assert!(
        matches!(run(None, "key", 4), SessionResponse::Result { status: JobStatus::Error, error: Some(e), .. } if e.code == "idempotency_conflict")
    );
    std::fs::write(&file, "<p>changed</p>").unwrap();
    assert!(
        matches!(run(None, "key", 5), SessionResponse::Result { status: JobStatus::Error, error: Some(e), .. } if e.code == "idempotency_conflict")
    );
    assert!(matches!(
        run(Some("default"), "key", 5),
        SessionResponse::Result {
            status: JobStatus::Ok,
            ..
        }
    ));
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn idempotent_native_file_input_is_frozen_before_rendering() {
    struct MutatingBackend {
        path: std::path::PathBuf,
        observed: Arc<Mutex<Vec<u8>>>,
    }
    impl SessionBackend for MutatingBackend {
        fn engine_name(&self) -> &'static str {
            "snapshot-test"
        }
        fn supports_frozen_file_input(&self) -> bool {
            true
        }
        fn render_job(
            &mut self,
            input: RenderInput,
            _: Option<String>,
            _: RenderLimits,
            _: CancelToken,
        ) -> Result<ferrink_worker::session::BackendOutput, StructuredError> {
            std::fs::write(&self.path, b"<p>changed</p>").unwrap();
            match input {
                RenderInput::HtmlBytes {
                    bytes, base_uri, ..
                } => {
                    assert_eq!(base_uri.as_deref(), Some(self.path.to_str().unwrap()));
                    *self.observed.lock().unwrap() = bytes;
                }
                _ => panic!("file was not frozen"),
            }
            Ok(ferrink_worker::session::BackendOutput {
                pdf: Pdf::from_bytes(b"%PDF-1.7\n%%EOF\n".to_vec()).unwrap(),
                stage_timings_ms: vec![],
                diagnostics: vec![],
            })
        }
    }
    let root = std::env::temp_dir().join(format!(
        "ferrink-frozen-input-{}-{:?}",
        std::process::id(),
        thread::current().id()
    ));
    std::fs::create_dir_all(&root).unwrap();
    let file = root.join("input.html");
    std::fs::write(&file, b"<p>original</p>").unwrap();
    let seen = Arc::new(Mutex::new(Vec::new()));
    let backend = MutatingBackend {
        path: file.clone(),
        observed: Arc::clone(&seen),
    };
    let config = SessionConfig {
        ops_store_dir: Some(root.join("store")),
        ..SessionConfig::default()
    };
    let request =
        serde_json::json!({"type":"render","job_id":"job","path":file,"idempotency_key":"key"});
    let input = format!("{request}\n{{\"type\":\"shutdown\"}}\n");
    let out = SharedBuffer(Arc::new(Mutex::new(Vec::new())));
    serve_session(
        Cursor::new(input),
        out,
        backend,
        config,
        Arc::new(MetricsRegistry::new()),
    )
    .unwrap();
    assert_eq!(&*seen.lock().unwrap(), b"<p>original</p>");
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn idempotent_native_file_snapshot_preserves_relative_assets_and_pagination() {
    let dir = std::env::temp_dir().join(format!(
        "ferrink-frozen-assets-{}-{:?}",
        std::process::id(),
        thread::current().id()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("style.css"), "p { break-after: page; }").unwrap();
    let file = dir.join("input.html");
    std::fs::write(
        &file,
        "<!doctype html><link rel=\"stylesheet\" href=\"style.css\"><p>First</p><p>Second</p>",
    )
    .unwrap();
    let run = |key: Option<&str>| {
        let mut request = serde_json::json!({"type":"render","job_id":"job","path":file});
        if let Some(key) = key {
            request["idempotency_key"] = serde_json::json!(key);
        }
        let input = format!("{request}\n{{\"type\":\"shutdown\"}}\n");
        let out = SharedBuffer(Arc::new(Mutex::new(Vec::new())));
        let config = SessionConfig {
            ops_store_dir: Some(dir.join("store")),
            ..SessionConfig::default()
        };
        serve_session(
            Cursor::new(input),
            out.clone(),
            NativeSessionBackend::new(Some(dir.clone())),
            config,
            Arc::new(MetricsRegistry::new()),
        )
        .unwrap();
        let mut frames = read_session_responses(&out.0.lock().unwrap());
        let (response, pdf) = frames.remove(0);
        assert!(matches!(
            response,
            SessionResponse::Result {
                status: JobStatus::Ok,
                ..
            }
        ));
        pdf
    };
    assert_eq!(run(None), run(Some("key")));
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn idempotent_native_render_revalidates_mutable_assets_before_cache_hit() {
    let root = std::env::temp_dir().join(format!(
        "ferrink-idempotent-asset-{}-{:?}",
        std::process::id(),
        thread::current().id()
    ));
    std::fs::create_dir_all(&root).unwrap();
    let css = root.join("style.css");
    let file = root.join("input.html");
    std::fs::write(&css, "p { color: red; }").unwrap();
    std::fs::write(
        &file,
        "<!doctype html><link rel=\"stylesheet\" href=\"style.css\"><p>Asset</p>",
    )
    .unwrap();
    let run = || {
        let request =
            serde_json::json!({"type":"render","job_id":"job","path":file,"idempotency_key":"key"});
        let input = format!("{request}\n{{\"type\":\"shutdown\"}}\n");
        let output = SharedBuffer(Arc::new(Mutex::new(Vec::new())));
        let cfg = SessionConfig {
            ops_store_dir: Some(root.join("store")),
            ..SessionConfig::default()
        };
        serve_session(
            Cursor::new(input),
            output.clone(),
            NativeSessionBackend::new(Some(root.clone())),
            cfg,
            Arc::new(MetricsRegistry::new()),
        )
        .unwrap();
        read_session_responses(&output.0.lock().unwrap())
            .remove(0)
            .0
    };
    assert!(matches!(
        run(),
        SessionResponse::Result {
            status: JobStatus::Ok,
            ..
        }
    ));
    assert!(matches!(
        run(),
        SessionResponse::Result {
            status: JobStatus::Ok,
            ..
        }
    ));
    std::fs::write(&css, "p { color: blue; }").unwrap();
    assert!(
        matches!(run(), SessionResponse::Result { status: JobStatus::Error, error: Some(e), .. } if e.code == "idempotency_conflict")
    );
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn idempotency_separates_native_asset_policies() {
    let root = std::env::temp_dir().join(format!(
        "ferrink-policy-{}-{:?}",
        std::process::id(),
        thread::current().id()
    ));
    std::fs::create_dir_all(&root).unwrap();
    let file = root.join("input.html");
    std::fs::write(root.join("style.css"), "p { color: red; }").unwrap();
    std::fs::write(
        &file,
        "<link rel=\"stylesheet\" href=\"style.css\"><p>Asset</p>",
    )
    .unwrap();
    let run = |asset_dir| {
        let request =
            serde_json::json!({"type":"render","job_id":"job","path":file,"idempotency_key":"key"});
        let output = SharedBuffer(Arc::new(Mutex::new(Vec::new())));
        serve_session(
            Cursor::new(format!("{request}\n{{\"type\":\"shutdown\"}}\n")),
            output.clone(),
            NativeSessionBackend::new(asset_dir),
            SessionConfig {
                ops_store_dir: Some(root.join("store")),
                ..SessionConfig::default()
            },
            Arc::new(MetricsRegistry::new()),
        )
        .unwrap();
        read_session_responses(&output.0.lock().unwrap())
            .remove(0)
            .0
    };
    assert!(matches!(
        run(Some(root.clone())),
        SessionResponse::Result {
            status: JobStatus::Ok,
            ..
        }
    ));
    assert!(
        matches!(run(None), SessionResponse::Result { status: JobStatus::Error, error: Some(e), .. } if e.code == "idempotency_conflict")
    );
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn already_expired_job_returns_deadline_error() {
    let out = SharedBuffer(Arc::new(Mutex::new(Vec::new())));
    let input = concat!(
        "{\"type\":\"render\",\"job_id\":\"expired\",\"html_base64\":\"PHA+eDwvcD4=\",\"deadline_ms\":0}\n",
        "{\"type\":\"shutdown\"}\n",
    );
    serve_session(
        Cursor::new(input),
        out.clone(),
        SlowOnceBackend {
            delay: Duration::ZERO,
        },
        SessionConfig::default(),
        Arc::new(MetricsRegistry::new()),
    )
    .unwrap();
    let frames = read_session_responses(&out.0.lock().unwrap());
    assert!(
        matches!(&frames[0].0, SessionResponse::Result { status: JobStatus::Error, error: Some(e), .. } if e.code == "deadline_exceeded")
    );
}

#[cfg(unix)]
#[test]
fn sandbox_wall_timeout_includes_stalled_stdin() {
    use std::time::Instant;
    let dir = std::env::temp_dir().join(format!(
        "ferrink-sandbox-stdin-{}-{:?}",
        std::process::id(),
        thread::current().id()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let mut child = Command::new(env!("CARGO_BIN_EXE_pdf-worker"))
        .args([
            "--sandbox",
            "--job-dir",
            dir.to_str().unwrap(),
            "--wall-timeout-ms",
            "100",
            "--",
            "/bin/true",
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let input = child.stdin.take().unwrap();
    let started = Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait().unwrap() {
            break status;
        }
        if started.elapsed() > Duration::from_secs(3) {
            let _ = child.kill();
            let _ = child.wait();
            panic!("sandbox waited indefinitely for stdin");
        }
        thread::sleep(Duration::from_millis(20));
    };
    drop(input);
    assert!(!status.success());
    std::fs::remove_dir_all(dir).unwrap();
}

#[cfg(target_os = "linux")]
#[test]
fn cancellation_terminates_descendant_holding_delegate_stdout() {
    use ferrink_worker::session::DelegateSessionBackend;
    use std::sync::mpsc;
    use std::time::Instant;
    let marker = std::env::temp_dir().join(format!(
        "ferrink-descendant-{}-{:?}",
        std::process::id(),
        thread::current().id()
    ));
    let script = format!("sleep 30 & echo $! > '{}'; wait", marker.display());
    let mut backend =
        DelegateSessionBackend::new("/bin/sh".into(), vec!["-c".into(), script.into()]);
    let token = CancelToken::new();
    let cancel = token.clone();
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        let result = backend.render_job(
            RenderInput::from_file("/tmp/ferrink-test.html"),
            None,
            RenderLimits::default(),
            token,
        );
        tx.send(result.err().map(|e| e.code)).unwrap();
    });
    let start = Instant::now();
    while !marker.is_file() {
        assert!(
            start.elapsed() < Duration::from_secs(3),
            "delegate did not start"
        );
        thread::sleep(Duration::from_millis(10));
    }
    let pid: u32 = std::fs::read_to_string(&marker)
        .unwrap()
        .trim()
        .parse()
        .unwrap();
    cancel.cancel();
    assert_eq!(
        rx.recv_timeout(Duration::from_secs(3)).unwrap().as_deref(),
        Some("cancelled")
    );
    let status_path = format!("/proc/{pid}/status");
    let started = Instant::now();
    loop {
        let status = std::fs::read_to_string(&status_path).unwrap_or_default();
        if status.is_empty()
            || status
                .lines()
                .any(|line| line.starts_with("State:") && line.contains('Z'))
        {
            break;
        }
        assert!(
            started.elapsed() < Duration::from_secs(3),
            "delegate descendant still running: {status}"
        );
        thread::sleep(Duration::from_millis(20));
    }
    std::fs::remove_file(marker).unwrap();
}
