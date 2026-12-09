use std::io::{BufRead, BufReader, Cursor, Read, Write};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use pdf_worker::observability::MetricsRegistry;
use pdf_worker::protocol_v2::{
    JobStatus, NativeV2Backend, ResponseV2, ServerConfigV2, StructuredError, V2Backend, serve_v2,
};
use render_core::{CancelToken, Pdf, RenderInput, RenderLimits};

struct SlowOnceBackend {
    delay: Duration,
}

impl V2Backend for SlowOnceBackend {
    fn engine_name(&self) -> &'static str {
        "slow-mock"
    }

    fn render_job(
        &mut self,
        _input: RenderInput,
        _tenant_id: Option<String>,
        _limits: RenderLimits,
        cancel: CancelToken,
    ) -> Result<pdf_worker::protocol_v2::BackendOutput, StructuredError> {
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
        Ok(pdf_worker::protocol_v2::BackendOutput {
            pdf: Pdf::from_bytes(b"%PDF-1.7\n%%EOF\n".to_vec()).unwrap(),
            stage_timings_ms: Vec::new(),
            diagnostics: Vec::new(),
        })
    }
}

fn read_v2_responses(raw: &[u8]) -> Vec<(ResponseV2, Vec<u8>)> {
    let mut reader = BufReader::new(Cursor::new(raw));
    let mut out = Vec::new();
    loop {
        let mut line = String::new();
        let n = reader.read_line(&mut line).unwrap();
        if n == 0 {
            break;
        }
        let resp: ResponseV2 = serde_json::from_str(line.trim_end()).unwrap();
        let mut pdf = Vec::new();
        if let ResponseV2::Result {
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
    let cfg = ServerConfigV2 {
        max_request_bytes: 256,
        ..ServerConfigV2::default()
    };

    // Wrong version
    let out = SharedBuffer(Arc::new(Mutex::new(Vec::new())));
    let res = serve_v2(
        Cursor::new(b"{\"type\":\"hello\",\"version\":99}\n"),
        out.clone(),
        NativeV2Backend::new(None),
        cfg.clone(),
        Arc::clone(&metrics),
    );
    assert!(res.is_err());
    let frames = read_v2_responses(&out.0.lock().unwrap());
    assert!(matches!(frames[0].0, ResponseV2::ProtocolError { .. }));

    // Malformed JSON
    let out = SharedBuffer(Arc::new(Mutex::new(Vec::new())));
    let res = serve_v2(
        Cursor::new(b"{not-json\n"),
        out.clone(),
        NativeV2Backend::new(None),
        cfg.clone(),
        Arc::clone(&metrics),
    );
    assert!(res.is_err());
    let frames = read_v2_responses(&out.0.lock().unwrap());
    assert!(matches!(frames[0].0, ResponseV2::ProtocolError { .. }));

    // Oversized frame
    let big = vec![b' '; 300];
    let out = SharedBuffer(Arc::new(Mutex::new(Vec::new())));
    let res = serve_v2(
        Cursor::new(big),
        out.clone(),
        NativeV2Backend::new(None),
        cfg,
        metrics,
    );
    assert!(res.is_err());
    let frames = read_v2_responses(&out.0.lock().unwrap());
    assert!(matches!(frames[0].0, ResponseV2::ProtocolError { .. }));
}

#[test]
fn backpressure_rejects_excess_in_flight_without_crashing() {
    let metrics = Arc::new(MetricsRegistry::new());
    let cfg = ServerConfigV2 {
        max_in_flight: 1,
        ..ServerConfigV2::default()
    };
    let out = SharedBuffer(Arc::new(Mutex::new(Vec::new())));
    let input = concat!(
        "{\"type\":\"render\",\"job_id\":\"j1\",\"html_base64\":\"PHA+MTwvcD4=\"}\n",
        "{\"type\":\"render\",\"job_id\":\"j2\",\"html_base64\":\"PHA+MjwvcD4=\"}\n",
        "{\"type\":\"shutdown\"}\n"
    );
    serve_v2(
        Cursor::new(input.as_bytes()),
        out.clone(),
        SlowOnceBackend {
            delay: Duration::from_millis(80),
        },
        cfg,
        metrics,
    )
    .unwrap();

    let frames = read_v2_responses(&out.0.lock().unwrap());
    assert_eq!(frames.len(), 2);
    let statuses: Vec<(String, JobStatus)> = frames
        .iter()
        .map(|(r, _)| match r {
            ResponseV2::Result { job_id, status, .. } => (job_id.clone(), *status),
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
        .args(["--protocol", "v2", "--native", "--log-json"])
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
            "{{\"type\":\"hello\",\"version\":2,\"client\":\"rust-test\"}}\n",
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

    let frames = read_v2_responses(&output.stdout);
    assert!(matches!(
        frames[0].0,
        ResponseV2::HelloAck { version: 2, .. }
    ));
    assert!(matches!(frames[1].0, ResponseV2::Pong { .. }));

    let find_job = |id: &str| {
        frames
            .iter()
            .position(|(r, _)| matches!(r, ResponseV2::Result { job_id, .. } if job_id == id))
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
            ResponseV2::Result {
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
        ResponseV2::Result {
            status: JobStatus::Error,
            error: Some(err),
            ..
        } => assert_eq!(err.code, "invalid_input"),
        other => panic!("unexpected job-2: {other:?}"),
    }

    match &frames[idx_3].0 {
        ResponseV2::Result {
            status: JobStatus::Error,
            error: Some(err),
            ..
        } => assert_eq!(err.code, "unsupported_feature"),
        other => panic!("unexpected job-3: {other:?}"),
    }

    match &frames[idx_5] {
        (
            ResponseV2::Result {
                status: JobStatus::Ok,
                ..
            },
            pdf,
        ) => assert!(pdf.starts_with(b"%PDF-")),
        other => panic!("unexpected job-5: {other:?}"),
    }
}
