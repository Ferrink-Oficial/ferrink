use std::env;
use std::ffi::OsString;
use std::fs;
use std::io::{self, BufReader, BufWriter, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, ExitCode, Stdio};
use std::sync::Arc;
use std::time::{Duration, Instant};

use ferrink_worker::observability::MetricsRegistry;
use ferrink_worker::protocol;
use ferrink_worker::sandbox::SandboxConfig;
use ferrink_worker::session::{
    DEFAULT_MAX_PDF_BYTES, DEFAULT_MAX_REQUEST_BYTES, DelegateSessionBackend, NativeSessionBackend,
    SessionConfig, serve_session,
};
use ferrink_worker::supervisor::{SupervisorConfig, run_sandboxed_job};
use render_core::{Pdf, Renderer, native::NativeRenderer};

struct Delegate {
    child: Child,
    input: BufWriter<ChildStdin>,
    output: BufReader<ChildStdout>,
}

impl Delegate {
    fn start(program: OsString, args: impl IntoIterator<Item = OsString>) -> io::Result<Self> {
        let mut child = Command::new(program)
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()?;
        let input = BufWriter::new(child.stdin.take().expect("delegate stdin is piped"));
        let output = BufReader::new(child.stdout.take().expect("delegate stdout is piped"));
        Ok(Self {
            child,
            input,
            output,
        })
    }
}

impl Renderer for Delegate {
    type Error = io::Error;

    fn render_pdf(&mut self, source: &Path) -> io::Result<Pdf> {
        protocol::Request::new(source.to_path_buf())?.send(&mut self.input)?;
        protocol::read_pdf(&mut self.output)
    }
}

impl Drop for Delegate {
    fn drop(&mut self) {
        // The process belongs to this worker. Always reap it, including when
        // a truncated frame or a closed stdout ends the exchange.
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[cfg(feature = "javascript")]
mod trusted;

const USAGE: &str = "Usage:\n  \
  pdf-worker --native --trusted-javascript ABSOLUTE_FILE [--job-protocol] (javascript feature only)\n  pdf-worker [--session] --native [--profile-protocol | --job-protocol] [--allow-asset-dir DIR] [session options]\n  \
  pdf-worker [--session] --delegate PROGRAM [ARG ...] [session options]\n  \
  pdf-worker --sandbox --job-dir DIR [--cpu-seconds N] [--memory-bytes N] [--wall-timeout-ms N] [--require-net-ns] [--allow-ro-path PATH] -- PROGRAM [ARG ...]";

fn parse_usize_arg(val: Option<OsString>, flag: &str) -> io::Result<usize> {
    let s = val.and_then(|v| v.into_string().ok()).ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("missing value for {flag}"),
        )
    })?;
    s.parse::<usize>().map_err(|_| {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("invalid integer for {flag}: {s}"),
        )
    })
}

fn parse_u64_arg(val: Option<OsString>, flag: &str) -> io::Result<u64> {
    let s = val.and_then(|v| v.into_string().ok()).ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("missing value for {flag}"),
        )
    })?;
    s.parse::<u64>().map_err(|_| {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("invalid integer for {flag}: {s}"),
        )
    })
}

fn read_bounded(input: impl Read, limit: usize) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    input.take(limit as u64 + 1).read_to_end(&mut bytes)?;
    if bytes.len() > limit {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "sandbox stdin exceeds byte limit",
        ));
    }
    Ok(bytes)
}

fn run_sandbox_cli(args: &[OsString]) -> io::Result<()> {
    let mut job_dir: Option<PathBuf> = None;
    let mut cpu_seconds = Some(30u64);
    let mut memory_bytes = Some(512 * 1024 * 1024u64);
    let mut wall_timeout_ms = 10_000u64;
    let mut require_net_ns = false;
    let mut allowed_ro_paths = Vec::new();
    let mut child_cmd: Vec<OsString> = Vec::new();

    let mut i = 0;
    while i < args.len() {
        let arg = args[i].to_string_lossy();
        match arg.as_ref() {
            "--" => {
                child_cmd.extend_from_slice(&args[i + 1..]);
                break;
            }
            "--job-dir" => {
                i += 1;
                job_dir = Some(PathBuf::from(
                    args.get(i)
                        .filter(|p| !p.to_string_lossy().starts_with("--"))
                        .ok_or_else(|| {
                            io::Error::new(
                                io::ErrorKind::InvalidInput,
                                "missing value for --job-dir",
                            )
                        })?,
                ));
            }
            "--cpu-seconds" => {
                i += 1;
                cpu_seconds = Some(parse_u64_arg(args.get(i).cloned(), "--cpu-seconds")?);
            }
            "--memory-bytes" => {
                i += 1;
                memory_bytes = Some(parse_u64_arg(args.get(i).cloned(), "--memory-bytes")?);
            }
            "--wall-timeout-ms" => {
                i += 1;
                wall_timeout_ms = parse_u64_arg(args.get(i).cloned(), "--wall-timeout-ms")?;
            }
            "--require-net-ns" => {
                require_net_ns = true;
            }
            "--allow-ro-path" => {
                i += 1;
                let path = args
                    .get(i)
                    .filter(|p| !p.to_string_lossy().starts_with("--"))
                    .ok_or_else(|| {
                        io::Error::new(
                            io::ErrorKind::InvalidInput,
                            "missing value for --allow-ro-path",
                        )
                    })?;
                allowed_ro_paths.push(PathBuf::from(path));
            }
            other => {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    format!("unknown --sandbox flag: {other}"),
                ));
            }
        }
        i += 1;
    }

    let Some(program) = child_cmd.first().map(PathBuf::from) else {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, USAGE));
    };
    let job_dir = job_dir.ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            "--sandbox requires --job-dir DIR",
        )
    })?;

    const MAX_SANDBOX_STDIN_BYTES: usize = 32 * 1024 * 1024;
    let started = Instant::now();
    let timeout = Duration::from_millis(wall_timeout_ms);
    let (sender, receiver) = std::sync::mpsc::sync_channel(1);
    std::thread::spawn(move || {
        let _ = sender.send(read_bounded(io::stdin(), MAX_SANDBOX_STDIN_BYTES));
    });
    let stdin_bytes = receiver.recv_timeout(timeout).map_err(|err| match err {
        std::sync::mpsc::RecvTimeoutError::Timeout => io::Error::new(
            io::ErrorKind::TimedOut,
            "sandbox input exceeded wall timeout",
        ),
        std::sync::mpsc::RecvTimeoutError::Disconnected => {
            io::Error::other("sandbox input reader terminated")
        }
    })??;
    let remaining = timeout.saturating_sub(started.elapsed());
    if remaining.is_zero() {
        return Err(io::Error::new(
            io::ErrorKind::TimedOut,
            "sandbox input exceeded wall timeout",
        ));
    }

    let cfg = SupervisorConfig {
        worker_bin: program,
        worker_args: child_cmd[1..].to_vec(),
        wall_timeout: remaining,
        sandbox: SandboxConfig {
            cpu_seconds,
            memory_bytes,
            require_network_isolation: require_net_ns,
            allowed_ro_paths,
            job_dir,
            ..SandboxConfig::default()
        },
        cleanup_job_dir: false,
    };

    let res = run_sandboxed_job(&cfg, &stdin_bytes)?;
    io::stderr().write_all(&res.stderr)?;
    io::stdout().write_all(&res.stdout)?;
    io::stdout().flush()?;

    if res.timed_out {
        return Err(io::Error::new(
            io::ErrorKind::TimedOut,
            "sandboxed worker exceeded wall_timeout",
        ));
    }
    match res.exit_code {
        Some(0) => Ok(()),
        Some(code) => Err(io::Error::other(format!(
            "sandboxed worker exited with {code}"
        ))),
        None => Err(io::Error::other("sandboxed worker terminated by signal")),
    }
}

fn run_session(args: &[OsString]) -> io::Result<()> {
    let mut is_native = false;
    let mut asset_dir: Option<PathBuf> = None;
    let mut delegate_prog: Option<OsString> = None;
    let mut delegate_args: Vec<OsString> = Vec::new();
    let mut config = SessionConfig {
        max_in_flight: 4,
        max_request_bytes: DEFAULT_MAX_REQUEST_BYTES,
        max_pdf_bytes: DEFAULT_MAX_PDF_BYTES,
        default_deadline_ms: None,
        log_json: false,
        ops_store_dir: None,
        ops_max_attempts: 1,
        deterministic: false,
    };
    let mut metrics_file: Option<PathBuf> = None;
    let mut metrics_prom_file: Option<PathBuf> = None;

    let mut i = 0;
    while i < args.len() {
        let arg = args[i].to_string_lossy();
        match arg.as_ref() {
            "--native" => {
                is_native = true;
            }
            "--allow-asset-dir" => {
                i += 1;
                asset_dir = Some(PathBuf::from(
                    args.get(i)
                        .filter(|p| !p.to_string_lossy().starts_with("--"))
                        .ok_or_else(|| {
                            io::Error::new(
                                io::ErrorKind::InvalidInput,
                                "missing value for --allow-asset-dir",
                            )
                        })?,
                ));
            }
            "--max-in-flight" => {
                i += 1;
                config.max_in_flight = parse_usize_arg(args.get(i).cloned(), "--max-in-flight")?;
            }
            "--max-request-bytes" => {
                i += 1;
                config.max_request_bytes =
                    parse_usize_arg(args.get(i).cloned(), "--max-request-bytes")?;
            }
            "--max-pdf-bytes" => {
                i += 1;
                config.max_pdf_bytes = parse_usize_arg(args.get(i).cloned(), "--max-pdf-bytes")?;
            }
            "--deadline-ms" => {
                i += 1;
                config.default_deadline_ms =
                    Some(parse_u64_arg(args.get(i).cloned(), "--deadline-ms")?);
            }
            "--log-json" => {
                config.log_json = true;
            }
            "--deterministic" => {
                config.deterministic = true;
            }
            "--metrics-file" => {
                i += 1;
                metrics_file = Some(PathBuf::from(
                    args.get(i)
                        .filter(|p| !p.to_string_lossy().starts_with("--"))
                        .ok_or_else(|| {
                            io::Error::new(
                                io::ErrorKind::InvalidInput,
                                "missing value for --metrics-file",
                            )
                        })?,
                ));
            }
            "--metrics-prometheus-file" => {
                i += 1;
                metrics_prom_file = Some(PathBuf::from(
                    args.get(i)
                        .filter(|p| !p.to_string_lossy().starts_with("--"))
                        .ok_or_else(|| {
                            io::Error::new(
                                io::ErrorKind::InvalidInput,
                                "missing value for --metrics-prometheus-file",
                            )
                        })?,
                ));
            }
            "--ops-store" => {
                i += 1;
                config.ops_store_dir = Some(PathBuf::from(
                    args.get(i)
                        .filter(|p| !p.to_string_lossy().starts_with("--"))
                        .ok_or_else(|| {
                            io::Error::new(
                                io::ErrorKind::InvalidInput,
                                "missing value for --ops-store",
                            )
                        })?,
                ));
            }
            "--ops-max-attempts" => {
                i += 1;
                let parsed = parse_u64_arg(args.get(i).cloned(), "--ops-max-attempts")?;
                config.ops_max_attempts = parsed.clamp(1, 100) as u32;
            }
            "--delegate" => {
                i += 1;
                let Some(prog) = args.get(i) else {
                    return Err(io::Error::new(io::ErrorKind::InvalidInput, USAGE));
                };
                delegate_prog = Some(prog.clone());
                delegate_args.extend_from_slice(&args[i + 1..]);
                break;
            }
            other => {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    format!("unknown session option: {other}"),
                ));
            }
        }
        i += 1;
    }

    if is_native && delegate_prog.is_some() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "--native and --delegate cannot be combined",
        ));
    }

    let metrics = Arc::new(MetricsRegistry::new());
    let res = if is_native {
        let backend = NativeSessionBackend::new(asset_dir);
        serve_session(
            io::stdin().lock(),
            io::stdout(),
            backend,
            config,
            Arc::clone(&metrics),
        )
    } else if let Some(prog) = delegate_prog {
        let backend = DelegateSessionBackend::new(prog, delegate_args);
        serve_session(
            io::stdin().lock(),
            io::stdout(),
            backend,
            config,
            Arc::clone(&metrics),
        )
    } else {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, USAGE));
    };

    if let Some(path) = metrics_file
        && let Ok(json) = serde_json::to_vec_pretty(&metrics.to_json())
    {
        let _ = fs::write(path, json);
    }
    if let Some(path) = metrics_prom_file {
        let _ = fs::write(path, metrics.to_prometheus());
    }

    res
}

fn run() -> io::Result<()> {
    let raw_args: Vec<OsString> = env::args_os().skip(1).collect();
    if raw_args.first().is_some_and(|a| a == "--help" || a == "-h") {
        println!("{USAGE}");
        return Ok(());
    }
    if raw_args.first().is_some_and(|a| a == "--sandbox") {
        return run_sandbox_cli(&raw_args[1..]);
    }
    if raw_args.first().is_some_and(|a| a == "--session") {
        return run_session(&raw_args[1..]);
    }

    let mut args = raw_args.iter().cloned();

    let option = args.next();
    if option.as_deref().is_some_and(|arg| arg == "--native") {
        let mut asset_dir = None;
        let mut profiled = false;
        #[cfg(feature = "javascript")]
        let mut trusted = None;
        let mut job_protocol = false;
        while let Some(flag) = args.next() {
            match flag.to_str() {
                #[cfg(feature = "javascript")]
                Some("--trusted-javascript") if trusted.is_none() => {
                    trusted = Some(PathBuf::from(
                        args.next().ok_or_else(|| io::Error::other(USAGE))?,
                    ));
                }
                Some("--profile-protocol") if !profiled && !job_protocol => profiled = true,
                Some("--job-protocol") if !job_protocol && !profiled => job_protocol = true,
                Some("--allow-asset-dir") if asset_dir.is_none() => {
                    asset_dir = Some(
                        args.next()
                            .filter(|p| !p.to_string_lossy().starts_with("--"))
                            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, USAGE))?,
                    );
                }
                _ => return Err(io::Error::new(io::ErrorKind::InvalidInput, USAGE)),
            }
        }
        #[cfg(feature = "javascript")]
        if let Some(path) = trusted {
            if asset_dir.is_some() || profiled {
                return Err(io::Error::other(USAGE));
            }
            let mut renderer = trusted::Trusted::new(path)?;
            return if job_protocol {
                protocol::serve_jobs(io::stdin().lock(), io::stdout().lock(), |path, mode| {
                    renderer.job(path, mode)
                })
            } else {
                protocol::serve(io::stdin().lock(), io::stdout().lock(), &mut renderer)
            };
        }
        if let Some(dir) = asset_dir {
            let mut renderer = NativeRenderer::with_asset_dir(dir.into());
            return if job_protocol {
                protocol::serve_jobs(io::stdin().lock(), io::stdout().lock(), |path, mode| {
                    renderer.render_job(path, mode)
                })
            } else if profiled {
                protocol::serve_profiled(io::stdin().lock(), io::stdout().lock(), |path| {
                    renderer.render_profiled(path)
                })
            } else {
                protocol::serve(io::stdin().lock(), io::stdout().lock(), &mut renderer)
            };
        }
        return if job_protocol {
            protocol::serve_jobs(io::stdin().lock(), io::stdout().lock(), |path, mode| {
                NativeRenderer.render_job(path, mode)
            })
        } else if profiled {
            protocol::serve_profiled(io::stdin().lock(), io::stdout().lock(), |path| {
                NativeRenderer.render_profiled(path)
            })
        } else {
            protocol::serve(io::stdin().lock(), io::stdout().lock(), &mut NativeRenderer)
        };
    }
    let Some(program) = args
        .next()
        .filter(|_| option.as_deref().is_some_and(|arg| arg == "--delegate"))
    else {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, USAGE));
    };

    let mut delegate = Delegate::start(program, args)?;
    protocol::serve(io::stdin().lock(), io::stdout().lock(), &mut delegate)
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!(
                "pdf-worker: {}",
                ferrink_worker::observability::sanitize_log_text(&error.to_string())
            );
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::read_bounded;
    #[test]
    fn sandbox_input_limit_is_enforced_at_boundary() {
        assert_eq!(read_bounded(&b"abcd"[..], 4).unwrap(), b"abcd");
        assert!(read_bounded(&b"abcde"[..], 4).is_err());
    }
}
