use ferrink_worker::protocol;

use std::env;
use std::ffi::OsString;
use std::io::{self, BufReader, BufWriter};
use std::path::Path;
use std::process::{Child, ChildStdin, ChildStdout, Command, ExitCode, Stdio};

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

const USAGE: &str = "Usage: pdf-worker --native [--profile-protocol | --job-protocol] [--allow-asset-dir DIR] | --delegate PROGRAM [ARG ...]";

fn run() -> io::Result<()> {
    let mut args = env::args_os().skip(1);
    let option = args.next();
    if option
        .as_deref()
        .is_some_and(|option| option == "--help" || option == "-h")
    {
        println!("{USAGE}");
        return Ok(());
    }
    if option.as_deref().is_some_and(|arg| arg == "--native") {
        let mut asset_dir = None;
        let mut profiled = false;
        let mut job_protocol = false;
        while let Some(flag) = args.next() {
            match flag.to_str() {
                Some("--profile-protocol") if !profiled && !job_protocol => profiled = true,
                Some("--job-protocol") if !job_protocol && !profiled => job_protocol = true,
                Some("--allow-asset-dir") if asset_dir.is_none() => {
                    asset_dir = Some(
                        args.next()
                            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, USAGE))?,
                    );
                }
                _ => return Err(io::Error::new(io::ErrorKind::InvalidInput, USAGE)),
            }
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
            eprintln!("pdf-worker: {error}");
            ExitCode::FAILURE
        }
    }
}
