use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::{SystemTime, UNIX_EPOCH};

use ferrink::{
    CompatibilityMode, Engine, LayoutReport, PdfValidationReport, RenderInput, RenderOptions,
    render_html, validate_pdf,
};

fn temp_dir(prefix: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("{prefix}-{}-{nanos}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn facade_cli_and_worker_job_protocol_produce_equivalent_pdfs_and_recover_from_errors() {
    let dir = temp_dir("ferrink-stage3");
    let valid_html = "<!doctype html><html lang=\"pt-BR\"><head><title>Fatura</title></head><body><h1>Fatura #101</h1><p>Total: R$ 420,00</p></body></html>";
    let flex_html = "<!doctype html><html><head><style>.row { display: flex; }</style></head><body><div class=\"row\"><p>Item flex</p></div></body></html>";

    let valid_path = dir.join("valid.html");
    let flex_path = dir.join("flex.html");
    fs::write(&valid_path, valid_html).unwrap();
    fs::write(&flex_path, flex_html).unwrap();

    // 1. Public Rust facade (`render_html` + `Engine::builder()`).
    let simple_pdf = render_html(valid_html).unwrap();
    assert!(validate_pdf(simple_pdf.as_bytes()).valid);

    let engine = Engine::builder().build();
    let facade_out = engine
        .render(
            &RenderInput::from_file(&valid_path),
            &RenderOptions::default(),
        )
        .unwrap();
    assert_eq!(simple_pdf.as_bytes(), facade_out.pdf.as_bytes());

    // 2. `ferrink render` CLI from file + layout sidecar + diagnostics JSON + SVG previews.
    let bin = env!("CARGO_BIN_EXE_ferrink");
    let cli_pdf_path = dir.join("cli.pdf");
    let diag_path = dir.join("diag.json");
    let layout_path = dir.join("layout.json");
    let svg_dir = dir.join("svgs");

    let status = Command::new(bin)
        .args([
            "render",
            valid_path.to_str().unwrap(),
            "-o",
            cli_pdf_path.to_str().unwrap(),
            "--diagnostics-json",
            diag_path.to_str().unwrap(),
            "--layout-json",
            layout_path.to_str().unwrap(),
            "--preview-svg-dir",
            svg_dir.to_str().unwrap(),
        ])
        .status()
        .unwrap();
    assert!(status.success());

    let cli_pdf_bytes = fs::read(&cli_pdf_path).unwrap();
    assert_eq!(cli_pdf_bytes, facade_out.pdf.as_bytes());

    let layout_report: LayoutReport =
        serde_json::from_slice(&fs::read(&layout_path).unwrap()).unwrap();
    assert_eq!(layout_report.page_count, 1);
    assert_eq!(layout_report.title.as_deref(), Some("Fatura"));
    assert!(svg_dir.join("page-0001.svg").is_file());

    // 3. `ferrink render` from stdin (`-`) to stdout (`-`) matches file render byte-for-byte.
    let mut stdin_child = Command::new(bin)
        .args(["render", "-", "-o", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    stdin_child
        .stdin
        .take()
        .unwrap()
        .write_all(valid_html.as_bytes())
        .unwrap();
    let stdin_out = stdin_child.wait_with_output().unwrap();
    assert!(stdin_out.status.success());
    assert_eq!(stdin_out.stdout, facade_out.pdf.as_bytes());

    // 4. Strict vs Compatible CLI exit codes and structured diagnostics.
    let strict_fail_diag = dir.join("strict-fail.json");
    let strict_fail = Command::new(bin)
        .args([
            "render",
            flex_path.to_str().unwrap(),
            "-o",
            dir.join("never.pdf").to_str().unwrap(),
            "--strict",
            "--diagnostics-json",
            strict_fail_diag.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(!strict_fail.status.success());
    assert!(!dir.join("never.pdf").exists());
    let fail_json: serde_json::Value =
        serde_json::from_slice(&fs::read(&strict_fail_diag).unwrap()).unwrap();
    assert_eq!(fail_json["status"], "failed");

    let compat_pdf_path = dir.join("compat.pdf");
    let compat_diag_path = dir.join("compat-diag.json");
    let compat_ok = Command::new(bin)
        .args([
            "render",
            flex_path.to_str().unwrap(),
            "-o",
            compat_pdf_path.to_str().unwrap(),
            "--compatible",
            "--diagnostics-json",
            compat_diag_path.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(compat_ok.status.success());
    let compat_json: serde_json::Value =
        serde_json::from_slice(&fs::read(&compat_diag_path).unwrap()).unwrap();
    assert_eq!(compat_json["status"], "rendered_with_warnings");
    assert!(!compat_json["diagnostics"].as_array().unwrap().is_empty());

    // 5. `ferrink inspect`, `ferrink validate` (positive + negative), and `ferrink coverage --json`.
    let inspect_out = Command::new(bin)
        .args(["inspect", valid_path.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(inspect_out.status.success());
    let inspected: LayoutReport = serde_json::from_slice(&inspect_out.stdout).unwrap();
    assert_eq!(inspected, layout_report);

    let val_ok = Command::new(bin)
        .args(["validate", cli_pdf_path.to_str().unwrap(), "--json"])
        .output()
        .unwrap();
    assert!(val_ok.status.success());
    let val_rep: PdfValidationReport = serde_json::from_slice(&val_ok.stdout).unwrap();
    assert!(val_rep.valid);
    assert_eq!(val_rep.page_count, Some(1));

    let corrupt_pdf_path = dir.join("corrupt.pdf");
    fs::write(&corrupt_pdf_path, b"%PDF-1.7\nbroken").unwrap();
    let val_bad = Command::new(bin)
        .args(["validate", corrupt_pdf_path.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(!val_bad.status.success());

    let cov_out = Command::new(bin)
        .args(["coverage", "--json"])
        .output()
        .unwrap();
    assert!(cov_out.status.success());
    let cov_json: serde_json::Value = serde_json::from_slice(&cov_out.stdout).unwrap();
    assert!(!cov_json.as_array().unwrap().is_empty());

    // 6. Macro subprocess check: persistent `pdf-worker --native --job-protocol` survives errors
    //    and yields byte-identical PDFs to the facade and CLI!
    let workspace_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let metadata = Command::new(&cargo)
        .current_dir(&workspace_root)
        .args(["metadata", "--locked", "--no-deps", "--format-version", "1"])
        .output()
        .unwrap();
    assert!(metadata.status.success());
    let metadata: serde_json::Value = serde_json::from_slice(&metadata.stdout).unwrap();
    let target_dir = PathBuf::from(metadata["target_directory"].as_str().unwrap());
    let status_build = Command::new(&cargo)
        .current_dir(&workspace_root)
        .args([
            "build",
            "--locked",
            "-p",
            "ferrink-worker",
            "--bin",
            "pdf-worker",
        ])
        .status()
        .unwrap();
    assert!(status_build.success());
    let worker_bin = target_dir
        .join("debug")
        .join(format!("pdf-worker{}", std::env::consts::EXE_SUFFIX));
    let mut worker = Command::new(&worker_bin)
        .args(["--native", "--job-protocol"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();

    let mut w_in = worker.stdin.take().unwrap();
    let mut w_out = BufReader::new(worker.stdout.take().unwrap());

    // Job 1: valid
    writeln!(
        w_in,
        "{}",
        serde_json::json!({"id": "job-1", "path": valid_path, "mode": "strict"})
    )
    .unwrap();
    w_in.flush().unwrap();
    let mut line1 = String::new();
    w_out.read_line(&mut line1).unwrap();
    let h1: serde_json::Value = serde_json::from_str(&line1).unwrap();
    assert_eq!(h1["status"], "ok");
    assert_eq!(h1["id"], "job-1");
    let mut w_pdf1 = vec![0u8; h1["pdf_bytes"].as_u64().unwrap() as usize];
    w_out.read_exact(&mut w_pdf1).unwrap();
    assert_eq!(w_pdf1, facade_out.pdf.as_bytes());

    // Job 2: strict unsupported failure -> worker stays alive!
    writeln!(
        w_in,
        "{}",
        serde_json::json!({"id": "job-2", "path": flex_path, "mode": "strict"})
    )
    .unwrap();
    w_in.flush().unwrap();
    let mut line2 = String::new();
    w_out.read_line(&mut line2).unwrap();
    let h2: serde_json::Value = serde_json::from_str(&line2).unwrap();
    assert_eq!(h2["status"], "error");
    assert_eq!(h2["id"], "job-2");
    assert_eq!(h2["pdf_bytes"], 0);
    assert_eq!(h2["error"]["code"], "unsupported_feature");

    // Job 3: same flex document in `compatible` mode -> succeeds with warnings!
    writeln!(
        w_in,
        "{}",
        serde_json::json!({"id": "job-3", "path": flex_path, "mode": "compatible"})
    )
    .unwrap();
    w_in.flush().unwrap();
    let mut line3 = String::new();
    w_out.read_line(&mut line3).unwrap();
    let h3: serde_json::Value = serde_json::from_str(&line3).unwrap();
    assert_eq!(h3["status"], "ok");
    assert_eq!(h3["id"], "job-3");
    let mut w_pdf3 = vec![0u8; h3["pdf_bytes"].as_u64().unwrap() as usize];
    w_out.read_exact(&mut w_pdf3).unwrap();
    let facade_compat = engine
        .render(
            &RenderInput::from_file(&flex_path),
            &RenderOptions {
                mode: CompatibilityMode::Compatible,
                ..RenderOptions::default()
            },
        )
        .unwrap();
    assert_eq!(w_pdf3, facade_compat.pdf.as_bytes());

    // Job 4: repeat Job 1 -> byte-identical to Job 1 (zero cross-job leakage).
    writeln!(
        w_in,
        "{}",
        serde_json::json!({"id": "job-4", "path": valid_path, "mode": "strict"})
    )
    .unwrap();
    w_in.flush().unwrap();
    let mut line4 = String::new();
    w_out.read_line(&mut line4).unwrap();
    let h4: serde_json::Value = serde_json::from_str(&line4).unwrap();
    assert_eq!(h4["status"], "ok");
    let mut w_pdf4 = vec![0u8; h4["pdf_bytes"].as_u64().unwrap() as usize];
    w_out.read_exact(&mut w_pdf4).unwrap();
    assert_eq!(w_pdf4, w_pdf1);

    drop(w_in);
    assert!(worker.wait().unwrap().success());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn cli_resolves_assets_for_relative_input_and_authorized_directory() {
    let dir = temp_dir("ferrink-relative-assets");
    let assets = dir.join("assets");
    fs::create_dir_all(&assets).unwrap();
    fs::write(assets.join("style.css"), "p { color: red; }").unwrap();
    fs::write(
        assets.join("input.html"),
        "<!doctype html><link rel=\"stylesheet\" href=\"style.css\"><p>Relative asset</p>",
    )
    .unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_ferrink"))
        .current_dir(&dir)
        .args([
            "render",
            "assets/input.html",
            "--allow-asset-dir",
            "assets",
            "-o",
            "out.pdf",
        ])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(validate_pdf(&fs::read(dir.join("out.pdf")).unwrap()).valid);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn cli_rejects_oversized_stdin_before_rendering() {
    let mut child = Command::new(env!("CARGO_BIN_EXE_ferrink"))
        .args(["render", "-", "-o", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let size = RenderOptions::default().limits.max_input_bytes + 1;
    child
        .stdin
        .take()
        .unwrap()
        .write_all(&vec![b'x'; size])
        .unwrap();
    let output = child.wait_with_output().unwrap();
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("input exceeds byte limit"));
}

#[test]
fn public_facade_preserves_cancellation_and_isolated_rendering() {
    use ferrink::CancelToken;
    let engine = Engine::new();
    let input = RenderInput::from_bytes(b"<p>Example</p>");
    let token = CancelToken::new();
    token.cancel();
    let options = RenderOptions {
        cancel_token: Some(token),
        ..RenderOptions::default()
    };
    assert!(engine.render_isolated(&input, &options).is_err());
    assert!(engine.inspect_layout(&input, &options).is_err());
    assert!(
        engine
            .render_isolated(&input, &RenderOptions::default())
            .is_ok()
    );
}

#[test]
fn render_failures_write_failed_diagnostics_without_success_sidecars() {
    let dir = temp_dir("ferrink-cli-failure-diagnostics");
    let diag = dir.join("diagnostics.json");
    let layout = dir.join("layout.json");
    let missing = dir.join("missing.html");
    let out = Command::new(env!("CARGO_BIN_EXE_ferrink"))
        .args([
            "render",
            missing.to_str().unwrap(),
            "-o",
            dir.join("out.pdf").to_str().unwrap(),
            "--diagnostics-json",
            diag.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(!out.status.success());
    let report: serde_json::Value = serde_json::from_slice(&fs::read(&diag).unwrap()).unwrap();
    assert_eq!(report["status"], "failed");
    let valid = dir.join("valid.html");
    fs::write(&valid, "<p>Hello</p>").unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_ferrink"))
        .args([
            "render",
            valid.to_str().unwrap(),
            "-o",
            dir.to_str().unwrap(),
            "--diagnostics-json",
            diag.to_str().unwrap(),
            "--layout-json",
            layout.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(!out.status.success());
    let report: serde_json::Value = serde_json::from_slice(&fs::read(&diag).unwrap()).unwrap();
    assert_eq!(report["status"], "failed");
    assert!(!layout.exists());
    let output_pdf = dir.join("succeeds.pdf");
    let out = Command::new(env!("CARGO_BIN_EXE_ferrink"))
        .args([
            "render",
            valid.to_str().unwrap(),
            "-o",
            output_pdf.to_str().unwrap(),
            "--diagnostics-json",
            diag.to_str().unwrap(),
            "--layout-json",
            dir.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(!out.status.success());
    let report: serde_json::Value = serde_json::from_slice(&fs::read(&diag).unwrap()).unwrap();
    assert_eq!(report["status"], "failed");
    fs::remove_dir_all(dir).unwrap();
}
