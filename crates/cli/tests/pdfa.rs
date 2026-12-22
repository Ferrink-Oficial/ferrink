use std::fs;
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

#[test]
fn candidate_rejects_missing_duplicate_unreadable_and_invalid_profiles() {
    let dir = std::env::temp_dir().join(format!(
        "ferrink-pdfa-cli-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir_all(&dir).unwrap();
    let input = dir.join("input.html");
    let invalid = dir.join("invalid.icc");
    let output = dir.join("out.pdf");
    fs::write(&input, "<p>Text</p>").unwrap();
    fs::write(&invalid, b"not an ICC profile").unwrap();
    let bin = env!("CARGO_BIN_EXE_ferrink");
    for extra in [
        vec!["--pdfa3b-candidate"],
        vec![
            "--pdfa3b-candidate",
            invalid.to_str().unwrap(),
            "--pdfa3b-candidate",
            invalid.to_str().unwrap(),
        ],
        vec!["--pdfa3b-candidate", "/nonexistent/ferrink-profile.icc"],
        vec!["--pdfa3b-candidate", invalid.to_str().unwrap()],
    ] {
        let result = Command::new(bin)
            .args([
                "render",
                input.to_str().unwrap(),
                "-o",
                output.to_str().unwrap(),
            ])
            .args(extra)
            .output()
            .unwrap();
        assert!(!result.status.success());
        assert!(!output.exists());
    }
    let result = Command::new(bin)
        .args([
            "inspect",
            input.to_str().unwrap(),
            "--pdfa3b-candidate",
            invalid.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(!result.status.success());
    fs::remove_dir_all(dir).unwrap();
}
