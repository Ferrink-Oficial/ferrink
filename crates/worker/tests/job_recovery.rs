use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::process::{Command, Stdio};
use std::time::{SystemTime, UNIX_EPOCH};

use ferrink_worker::protocol::JobResponseHeader;
use render_core::RenderLimits;

fn response(reader: &mut impl BufRead) -> (JobResponseHeader, Vec<u8>) {
    let mut line = String::new();
    assert!(
        reader.read_line(&mut line).unwrap() > 0,
        "worker closed stdout"
    );
    let header: JobResponseHeader = serde_json::from_str(&line).unwrap();
    let mut pdf = vec![0; header.pdf_bytes];
    reader.read_exact(&mut pdf).unwrap();
    (header, pdf)
}

#[test]
fn real_worker_recovers_after_input_render_and_limit_errors() {
    let dir = std::env::temp_dir().join(format!(
        "ferrink-worker-recovery-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir_all(&dir).unwrap();
    let good = dir.join("good.html");
    let unsupported = dir.join("unsupported.html");
    let too_large = dir.join("large.html");
    fs::write(&good, "<p>Recovery check</p>").unwrap();
    fs::write(
        &unsupported,
        "<style>p { display: flex }</style><p>Failure</p>",
    )
    .unwrap();
    let file = fs::File::create(&too_large).unwrap();
    file.set_len((RenderLimits::default().max_input_bytes + 1) as u64)
        .unwrap();
    let mut child = Command::new(env!("CARGO_BIN_EXE_pdf-worker"))
        .args([
            "--native",
            "--job-protocol",
            "--allow-asset-dir",
            dir.to_str().unwrap(),
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = child.stdin.take().unwrap();
    let mut output = BufReader::new(child.stdout.take().unwrap());
    let request = |id: &str, path: &std::path::Path| {
        format!("{}\n", serde_json::json!({"id": id, "path": path}))
    };
    input
        .write_all(request("before", &good).as_bytes())
        .unwrap();
    input.flush().unwrap();
    let (first, original) = response(&mut output);
    assert_eq!(first.id.as_deref(), Some("before"));
    assert_eq!(first.status, "ok");
    assert!(original.starts_with(b"%PDF-"));

    for (wire, id, code) in [
        (b"not json\n".to_vec(), None, "invalid_input"),
        (
            format!("{}\n", "x".repeat(16 * 1024)).into_bytes(),
            None,
            "limit_exceeded",
        ),
        (
            request("relative", std::path::Path::new("relative.html")).into_bytes(),
            Some("relative"),
            "invalid_input",
        ),
        (
            request("missing", &dir.join("missing.html")).into_bytes(),
            Some("missing"),
            "io_error",
        ),
        (
            request("unsupported", &unsupported).into_bytes(),
            Some("unsupported"),
            "unsupported_feature",
        ),
        (
            request("large", &too_large).into_bytes(),
            Some("large"),
            "limit_exceeded",
        ),
    ] {
        input.write_all(&wire).unwrap();
        input.flush().unwrap();
        let (header, pdf) = response(&mut output);
        assert_eq!(header.status, "error");
        assert_eq!(header.id.as_deref(), id);
        assert_eq!(header.error.unwrap().code, code);
        assert!(pdf.is_empty());
        input.write_all(request("after", &good).as_bytes()).unwrap();
        input.flush().unwrap();
        let (next, pdf) = response(&mut output);
        assert_eq!(next.id.as_deref(), Some("after"));
        assert_eq!(next.status, "ok");
        assert_eq!(pdf, original);
        assert_eq!(next.diagnostics, first.diagnostics);
    }
    drop(input);
    assert!(child.wait().unwrap().success());
    fs::remove_dir_all(dir).unwrap();
}
