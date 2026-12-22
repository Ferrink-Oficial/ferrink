#![cfg(feature = "javascript")]

use std::io::Write;
use std::process::{Command, Output, Stdio};

fn run(args: &[&str], html: &str) -> Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_ferrink"))
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(html.as_bytes())
        .unwrap();
    child.wait_with_output().unwrap()
}

fn inspect(html: &str, enabled: bool) -> serde_json::Value {
    let args = if enabled {
        vec!["inspect", "-", "--javascript"]
    } else {
        vec!["inspect", "-"]
    };
    let output = run(&args, html);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).unwrap()
}

fn has_text(report: &serde_json::Value, text: &str) -> bool {
    report["pages"].as_array().unwrap().iter().any(|p| {
        p["elements"]
            .as_array()
            .unwrap()
            .iter()
            .any(|e| e["text"] == text)
    })
}

#[test]
fn javascript_is_opt_in_and_updates_leaf_text() {
    let html = "<div id='a'>Before</div><script>const e = document.getElementById('a'); e.textContent = e.textContent + ' After';</script>";
    assert!(!run(&["inspect", "-"], html).status.success());
    assert!(has_text(&inspect(html, true), "Before After"));
}

#[test]
fn promise_jobs_are_drained_before_layout() {
    let html = "<p id='a'>Before</p><script>Promise.resolve().then(() => { document.getElementById('a').textContent = 'After'; });</script>";
    assert!(has_text(&inspect(html, true), "After"));
}

#[test]
fn render_accepts_javascript_and_writes_pdf() {
    let html = "<span id='a'>Before</span><script>document.getElementById('a').textContent = 'After';</script>";
    let output = run(&["render", "-", "-o", "-", "--javascript"], html);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(output.stdout.starts_with(b"%PDF-"));
}

#[test]
fn unsupported_external_and_fetch_and_script_errors_fail() {
    for html in [
        "<p>Text</p><script src='https://example.com/a.js'></script>",
        "<p>Text</p><script>fetch('https://example.com');</script>",
        "<p>Text</p><script>throw new Error('failure');</script>",
        "<p>Text</p><script>while (true) {}</script>",
    ] {
        let output = run(&["inspect", "-", "--javascript"], html);
        assert!(!output.status.success(), "{html}");
    }
}

#[test]
fn independent_invocations_have_fresh_globals() {
    let first = "<div id='a'>Before</div><script>globalThis.marker = 'leaked'; document.getElementById('a').textContent = 'First';</script>";
    let second = "<div id='a'>Before</div><script>document.getElementById('a').textContent = typeof marker;</script>";
    assert!(has_text(&inspect(first, true), "First"));
    assert!(has_text(&inspect(second, true), "undefined"));
}

#[test]
fn reused_engine_recovers_after_deadline_and_does_not_share_globals() {
    use ferrink::{Engine, RenderInput, RenderOptions};
    let engine = Engine::new();
    let options = RenderOptions {
        javascript: true,
        ..Default::default()
    };
    let inspect_job =
        |source: &str| engine.inspect_layout(&RenderInput::from_bytes(source.as_bytes()), &options);
    let err =
        inspect_job("<script>globalThis.previousJob = true; while(true){}</script>").unwrap_err();
    assert_eq!(err.code.as_str(), "deadline_exceeded");
    let next = inspect_job("<p id='x'>Old</p><script>document.getElementById('x').textContent = typeof previousJob</script>").unwrap();
    assert!(has_text(&serde_json::to_value(next).unwrap(), "undefined"));
}

#[test]
fn script_order_microtasks_and_resource_limits() {
    let ordered = "<script>Promise.resolve().then(()=>document.getElementById('x').textContent='A')</script><p id='x'>Old</p><script>document.getElementById('x').textContent += 'B'</script>";
    assert!(has_text(&inspect(ordered, true), "AB"));
    for source in [
        "<script type='module'>1</script>",
        "<script>new ArrayBuffer(33554432)</script>",
        "<script>Promise.resolve().then(()=>{throw Error('failed')})</script>",
        "<script>setTimeout(()=>{},1)</script>",
        "<script>require('fs')</script>",
    ] {
        assert!(
            !run(&["inspect", "-", "--javascript"], source)
                .status
                .success(),
            "{source}"
        );
    }
}

#[test]
fn scripted_summary_event_and_promise_reach_print() {
    let html = include_str!("../../../tests/fixtures/dynamic/scripted-summary.html");
    let report = inspect(html, true);
    assert!(has_text(&report, "SCRIPTED 42"), "{report}");
}
