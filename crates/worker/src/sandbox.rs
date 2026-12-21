//! OS-level process sandbox builder (environment scrubbing, prlimit, setpriv, bwrap/unshare).

use std::ffi::OsString;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use serde::Serialize;

#[derive(Debug, Clone)]
pub struct SandboxConfig {
    pub cpu_seconds: Option<u64>,
    pub memory_bytes: Option<u64>,
    pub fsize_bytes: Option<u64>,
    pub max_open_files: Option<u64>,
    pub require_network_isolation: bool,
    pub allowed_ro_paths: Vec<PathBuf>,
    pub job_dir: PathBuf,
}

impl Default for SandboxConfig {
    fn default() -> Self {
        Self {
            cpu_seconds: Some(30),
            memory_bytes: Some(512 * 1024 * 1024),
            fsize_bytes: Some(256 * 1024 * 1024),
            max_open_files: Some(256),
            require_network_isolation: false,
            allowed_ro_paths: Vec::new(),
            job_dir: std::env::temp_dir()
                .join(format!("pdf-worker-sandbox-{}", std::process::id())),
        }
    }
}

#[derive(Debug, Clone, Eq, PartialEq, Serialize)]
pub struct IsolationReport {
    pub env_scrubbed: bool,
    pub temp_dir_isolated: bool,
    pub prlimit_applied: bool,
    pub no_new_privs_applied: bool,
    pub network_namespace_backend: Option<String>,
    pub mount_namespace_applied: bool,
}

fn command_works(program: &str, args: &[&str]) -> bool {
    command_works_with_timeout(program, args, Duration::from_secs(2))
}

/// Probe `program args` expecting a quick success exit. The deadline is
/// essential: these probes run while building the sandbox command, before
/// the supervisor's wall timeout applies, and a tool that blocks instead
/// of failing (observed with `bwrap` on restricted CI runners) would
/// otherwise hang the worker indefinitely.
fn command_works_with_timeout(program: &str, args: &[&str], timeout: Duration) -> bool {
    let Ok(mut child) = Command::new(program)
        .args(args)
        .env("PATH", "/usr/local/bin:/usr/bin:/bin")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
    else {
        return false;
    };
    let started = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return status.success(),
            Ok(None) => {
                if started.elapsed() >= timeout {
                    let _ = child.kill();
                    let _ = child.wait();
                    return false;
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            Err(_) => return false,
        }
    }
}

fn create_dir_private(path: &Path) -> io::Result<()> {
    if let Ok(meta) = fs::symlink_metadata(path) {
        if meta.file_type().is_symlink() {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                format!("refusing symlinked job directory: {}", path.display()),
            ));
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(path, fs::Permissions::from_mode(0o700))?;
        }
        return Ok(());
    }
    let mut builder = fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder.create(path)
}

/// Prepares a per-job isolated directory (`0700` on Unix) and its `tmp/` subdirectory.
pub fn prepare_job_dir(job_dir: &Path) -> io::Result<PathBuf> {
    create_dir_private(job_dir)?;
    let tmp_dir = job_dir.join("tmp");
    create_dir_private(&tmp_dir)?;
    Ok(tmp_dir)
}

/// Builds a sandboxed [`Command`] wrapping `program` and `args`, recording active OS layers.
pub fn build_sandboxed_command(
    program: &Path,
    args: &[OsString],
    cfg: &SandboxConfig,
) -> io::Result<(Command, IsolationReport)> {
    let _tmp_dir = prepare_job_dir(&cfg.job_dir)?;
    let abs_job_dir = fs::canonicalize(&cfg.job_dir).unwrap_or_else(|_| cfg.job_dir.clone());
    let abs_tmp_dir = abs_job_dir.join("tmp");
    let abs_program = fs::canonicalize(program).unwrap_or_else(|_| program.to_path_buf());

    let has_bwrap = command_works("bwrap", &["--ro-bind", "/", "/", "--unshare-net", "true"]);
    let has_unshare = !has_bwrap && command_works("unshare", &["-r", "-n", "true"]);
    let has_setpriv = command_works("setpriv", &["--no-new-privs", "true"]);
    let has_prlimit = command_works("prlimit", &["--cpu=5", "true"]);

    if cfg.require_network_isolation && !has_bwrap && !has_unshare {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "network namespace isolation required, but neither bwrap --unshare-net nor unshare -r -n is permitted",
        ));
    }

    let mut chain: Vec<OsString> = Vec::new();
    let mut net_backend = None;
    let mut mount_ns = false;

    if has_bwrap {
        net_backend = Some("bwrap".to_string());
        mount_ns = true;
        chain.push("bwrap".into());
        for sys_ro in ["/usr", "/lib", "/lib64", "/bin", "/etc", "/opt"] {
            if Path::new(sys_ro).exists() {
                chain.push("--ro-bind".into());
                chain.push(sys_ro.into());
                chain.push(sys_ro.into());
            }
        }
        // Bind the executable's parent directory read-only so target/release/pdf-worker is reachable.
        if let Some(parent) = abs_program.parent().filter(|p| !p.as_os_str().is_empty()) {
            chain.push("--ro-bind".into());
            chain.push(parent.as_os_str().to_os_string());
            chain.push(parent.as_os_str().to_os_string());
        }
        chain.push("--proc".into());
        chain.push("/proc".into());
        chain.push("--dev".into());
        chain.push("/dev".into());
        chain.push("--tmpfs".into());
        chain.push("/tmp".into());
        for ro_path in &cfg.allowed_ro_paths {
            if let Ok(abs_ro) = fs::canonicalize(ro_path) {
                chain.push("--ro-bind".into());
                chain.push(abs_ro.as_os_str().to_os_string());
                chain.push(abs_ro.as_os_str().to_os_string());
            }
        }
        chain.push("--bind".into());
        chain.push(abs_job_dir.as_os_str().to_os_string());
        chain.push(abs_job_dir.as_os_str().to_os_string());
        chain.push("--unshare-net".into());
        chain.push("--unshare-ipc".into());
        chain.push("--unshare-uts".into());
        chain.push("--unshare-pid".into());
        chain.push("--die-with-parent".into());
    } else if has_unshare {
        net_backend = Some("unshare".to_string());
        chain.push("unshare".into());
        chain.push("-r".into());
        chain.push("-n".into());
    }

    if has_setpriv {
        chain.push("setpriv".into());
        chain.push("--no-new-privs".into());
    }

    let mut prlimit_applied = false;
    if has_prlimit {
        let mut prlimit_args: Vec<OsString> = Vec::new();
        if let Some(cpu) = cfg.cpu_seconds {
            prlimit_args.push(format!("--cpu={cpu}").into());
        }
        if let Some(mem) = cfg.memory_bytes {
            prlimit_args.push(format!("--as={mem}").into());
        }
        if let Some(fsize) = cfg.fsize_bytes {
            prlimit_args.push(format!("--fsize={fsize}").into());
        }
        if let Some(nofile) = cfg.max_open_files {
            prlimit_args.push(format!("--nofile={nofile}").into());
        }
        prlimit_args.push("--core=0".into());
        if !prlimit_args.is_empty() {
            prlimit_applied = true;
            chain.push("prlimit".into());
            chain.extend(prlimit_args);
        }
    }

    chain.push(abs_program.as_os_str().to_os_string());
    chain.extend(args.iter().cloned());

    let mut cmd = Command::new(&chain[0]);
    cmd.args(&chain[1..]);

    // Scrub environment: remove HOME, cloud credentials, proxies, tokens.
    cmd.env_clear();
    cmd.env("PATH", "/usr/local/bin:/usr/bin:/bin");
    cmd.env("LC_ALL", "C.UTF-8");
    cmd.env("LANG", "C.UTF-8");
    cmd.env("TMPDIR", &abs_tmp_dir);
    cmd.env("TEMP", &abs_tmp_dir);
    cmd.env("TMP", &abs_tmp_dir);
    cmd.current_dir(&abs_job_dir);

    let report = IsolationReport {
        env_scrubbed: true,
        temp_dir_isolated: true,
        prlimit_applied,
        no_new_privs_applied: has_setpriv,
        network_namespace_backend: net_backend,
        mount_namespace_applied: mount_ns,
    };

    Ok((cmd, report))
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn command_probe_times_out_instead_of_hanging() {
        let started = Instant::now();
        assert!(!command_works_with_timeout(
            "sleep",
            &["10"],
            Duration::from_millis(100)
        ));
        assert!(
            started.elapsed() < Duration::from_secs(5),
            "probe must be bounded by its deadline"
        );
        assert!(command_works_with_timeout(
            "true",
            &[],
            Duration::from_secs(2)
        ));
    }
}
