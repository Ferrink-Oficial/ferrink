use std::fs;
#[cfg(feature = "javascript")]
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
#[cfg(feature = "javascript")]
use std::process::{ChildStdin, ChildStdout};
use std::time::{SystemTime, UNIX_EPOCH};

fn temp_dir() -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "ferrink-trusted-js-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn worker(path: &Path) -> Child {
    Command::new(env!("CARGO_BIN_EXE_pdf-worker"))
        .args([
            "--native",
            "--trusted-javascript",
            path.to_str().unwrap(),
            "--job-protocol",
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap()
}

#[cfg(feature = "javascript")]
fn job(
    input: &mut ChildStdin,
    output: &mut BufReader<ChildStdout>,
    path: &Path,
) -> (serde_json::Value, Vec<u8>) {
    writeln!(input, "{}", serde_json::json!({"id":"test", "path":path})).unwrap();
    input.flush().unwrap();
    let mut line = String::new();
    output.read_line(&mut line).unwrap();
    let header: serde_json::Value = serde_json::from_str(&line).unwrap();
    let mut pdf = vec![0; header["pdf_bytes"].as_u64().unwrap() as usize];
    output.read_exact(&mut pdf).unwrap();
    (header, pdf)
}

#[cfg(feature = "javascript")]
#[test]
fn only_approved_path_and_bytes_execute_and_worker_recovers() {
    let dir = temp_dir();
    let approved = dir.join("approved.html");
    let other = dir.join("other.html");
    let source =
        "<p id='a'>Before</p><script>document.getElementById('a').textContent='After';</script>";
    fs::write(&approved, source).unwrap();
    fs::write(&other, source).unwrap();
    let mut child = worker(&approved);
    let mut input = child.stdin.take().unwrap();
    let mut output = BufReader::new(child.stdout.take().unwrap());
    let (h1, trusted) = job(&mut input, &mut output, &approved);
    assert_eq!(h1["status"], "ok");
    let (h2, static_pdf) = job(&mut input, &mut output, &other);
    assert_eq!(h2["status"], "error");
    assert!(static_pdf.is_empty());
    fs::write(&approved, format!("{source} ")).unwrap();
    let (changed, _) = job(&mut input, &mut output, &approved);
    assert_eq!(changed["status"], "error");
    fs::write(&approved, source).unwrap();
    let (recovered, pdf) = job(&mut input, &mut output, &approved);
    assert_eq!(recovered["status"], "ok");
    assert!(trusted.starts_with(b"%PDF-") && pdf.starts_with(b"%PDF-"));
    drop(input);
    assert!(child.wait().unwrap().success());
    fs::remove_dir_all(dir).unwrap();
}

#[cfg(feature = "javascript")]
#[test]
fn script_exception_and_timeout_do_not_kill_worker() {
    for script in [
        "throw new Error('test')",
        "while(true) {}",
        "new ArrayBuffer(33554432)",
    ] {
        let dir = temp_dir();
        let approved = dir.join("approved.html");
        let other = dir.join("other.html");
        fs::write(&approved, format!("<p>Text</p><script>{script}</script>")).unwrap();
        fs::write(&other, "<p>Recovery</p>").unwrap();
        let mut child = worker(&approved);
        let mut input = child.stdin.take().unwrap();
        let mut output = BufReader::new(child.stdout.take().unwrap());
        let (failed, _) = job(&mut input, &mut output, &approved);
        assert_eq!(failed["status"], "error", "{script}");
        let (recovered, pdf) = job(&mut input, &mut output, &other);
        assert_eq!(recovered["status"], "ok");
        assert!(pdf.starts_with(b"%PDF-"));
        drop(input);
        assert!(child.wait().unwrap().success());
        fs::remove_dir_all(dir).unwrap();
    }
}

#[cfg(not(feature = "javascript"))]
#[test]
fn trusted_javascript_fails_at_startup_without_feature() {
    let dir = temp_dir();
    let approved = dir.join("approved.html");
    fs::write(&approved, "<p>Text</p>").unwrap();
    let mut child = worker(&approved);
    drop(child.stdin.take());
    assert!(!child.wait().unwrap().success());
    fs::remove_dir_all(dir).unwrap();
}
