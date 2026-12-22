//! External process supervisor enforcing wall-clock deadlines, reaping, and cleanup.

use std::ffi::OsString;
use std::fs;
use std::io::{self, Read, Write};
use std::path::PathBuf;
use std::process::Stdio;
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use crate::sandbox::{IsolationReport, SandboxConfig, build_sandboxed_command};

#[derive(Debug, Clone)]
pub struct SupervisorConfig {
    pub worker_bin: PathBuf,
    pub worker_args: Vec<OsString>,
    pub wall_timeout: Duration,
    pub sandbox: SandboxConfig,
    pub cleanup_job_dir: bool,
}

#[derive(Debug, Clone)]
pub struct SupervisorResult {
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
    pub exit_code: Option<i32>,
    pub timed_out: bool,
    pub isolation: IsolationReport,
}

/// Runs a single sandboxed worker invocation, enforcing `wall_timeout` externally
/// and reaping the process on timeout or completion.
pub fn run_sandboxed_job(
    cfg: &SupervisorConfig,
    stdin_bytes: &[u8],
) -> io::Result<SupervisorResult> {
    let (mut cmd, isolation) =
        build_sandboxed_command(&cfg.worker_bin, &cfg.worker_args, &cfg.sandbox)?;
    cmd.stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        cmd.process_group(0);
    }

    let mut child = cmd.spawn()?;

    if let Some(mut stdin) = child.stdin.take() {
        let payload = stdin_bytes.to_vec();
        thread::spawn(move || {
            let _ = stdin.write_all(&payload);
            let _ = stdin.flush();
        });
    }

    let stdout_pipe = child.stdout.take();
    let stderr_pipe = child.stderr.take();

    // Output collectors report over channels so the supervisor can bound
    // how long it waits for pipe EOF: a descendant that escaped the
    // process group while inheriting stdout/stderr would otherwise block
    // a thread join forever, past the wall timeout.
    let (stdout_tx, stdout_rx) = mpsc::channel();
    thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(mut out) = stdout_pipe {
            let _ = out.read_to_end(&mut buf);
        }
        let _ = stdout_tx.send(buf);
    });
    let (stderr_tx, stderr_rx) = mpsc::channel();
    thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(mut err) = stderr_pipe {
            let _ = err.read_to_end(&mut buf);
        }
        let _ = stderr_tx.send(buf);
    });

    let start = Instant::now();
    let mut timed_out = false;
    let status = loop {
        if let Some(st) = child.try_wait()? {
            break st;
        }
        if start.elapsed() >= cfg.wall_timeout {
            timed_out = true;
            #[cfg(unix)]
            if let Ok(pgid) = i32::try_from(child.id())
                && pgid > 0
            {
                let _ = nix::sys::signal::killpg(
                    nix::unistd::Pid::from_raw(pgid),
                    nix::sys::signal::Signal::SIGKILL,
                );
            }
            let _ = child.kill();
            break child.wait()?;
        }
        thread::sleep(Duration::from_millis(10));
    };

    let stdout = stdout_rx
        .recv_timeout(Duration::from_secs(2))
        .unwrap_or_default();
    let stderr = stderr_rx
        .recv_timeout(Duration::from_secs(2))
        .unwrap_or_default();

    if cfg.cleanup_job_dir {
        let _ = fs::remove_dir_all(&cfg.sandbox.job_dir);
    } else {
        let _ = fs::remove_dir_all(cfg.sandbox.job_dir.join("tmp"));
    }

    Ok(SupervisorResult {
        stdout,
        stderr,
        exit_code: status.code(),
        timed_out,
        isolation,
    })
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn wall_timeout_kills_child_group_without_signalling_caller() {
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let job_dir = std::env::temp_dir().join(format!(
            "ferrink-supervisor-timeout-{}-{unique}",
            std::process::id()
        ));
        let marker = job_dir.join("grandchild-survived");
        let script = format!("(sleep 0.6; touch '{}') & wait", marker.display());
        let cfg = SupervisorConfig {
            worker_bin: PathBuf::from("sh"),
            worker_args: vec!["-c".into(), script.into()],
            wall_timeout: Duration::from_millis(200),
            sandbox: SandboxConfig {
                job_dir: job_dir.clone(),
                ..SandboxConfig::default()
            },
            cleanup_job_dir: false,
        };
        let res = run_sandboxed_job(&cfg, b"").expect("supervisor run should return");
        thread::sleep(Duration::from_millis(700));
        let survived = marker.exists();
        let _ = fs::remove_dir_all(&job_dir);
        assert!(res.timed_out);
        assert!(
            res.exit_code.is_none(),
            "expected signal termination, got exit code {:?}",
            res.exit_code
        );
        assert!(!survived, "grandchild survived wall timeout");
    }
}
