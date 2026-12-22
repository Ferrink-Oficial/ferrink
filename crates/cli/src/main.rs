use std::env;
use std::fs;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;

use ferrink::diagnostics::{Diagnostic, DiagnosticKind, ErrorCode, PipelineStage, RenderError};
use ferrink::options::{AuthorizedFileResolver, RenderInput, RenderOptions};
use ferrink::{CompatibilityMode, Engine, coverage_matrix, validate_pdf, validate_pdf_iso32000};
use serde::Serialize;

const VERSION: &str = env!("CARGO_PKG_VERSION");

const USAGE: &str = "\
Ferrink — The open-source document engine, built in Rust.

Usage:
  ferrink render <INPUT|-> -o <OUTPUT.pdf|-> [options]
  ferrink inspect <INPUT|-> [-o <LAYOUT.json|->] [options]
  ferrink validate <INPUT.pdf|-> [--json] [--iso32000]
  ferrink coverage [--json]
  ferrink --version | --help

The validate command screens basic PDF framing and classic xref offsets only;
a passing result does not establish PDF validity or conformance. With
--iso32000 it additionally parses the cross-reference chain (tables and
streams), object streams, stream lengths, references, the page tree, and
font descriptors; a passing result still does not establish full ISO 32000
conformance.

Options for `render` and `inspect`:
  -o, --output <FILE|->         Output destination (`-` writes to stdout)
  --strict                      Fail closed on unsupported layout-affecting features (default)
  --compatible                  Degrade gracefully with structured per-element warnings
  --allow-asset-dir <DIR>       Authorize relative local stylesheets, images, and fonts under DIR
  --diagnostics-json <FILE>     Write structured diagnostics report as JSON (`render` only)
  --layout-json <FILE>          Write structured paginated layout sidecar as JSON (`render` only)
  --preview-svg-dir <DIR>       Export per-page SVG previews from the display list (`render` only)
  --javascript                  Run trusted inline scripts (requires javascript feature)
  --pdfua1-candidate            PDF/UA-1 candidate; validate each PDF externally and review with screen reader and keyboard
  --pdfa3b-candidate <RGB.icc>  Embed RGB and PDF/A-3b candidate identification; validate each PDF externally
  --deterministic               Strip volatile metadata, subset fonts, and emit SHA-256 `/ID` (`render` only)
";

#[derive(Serialize)]
struct DiagnosticsReport<'a> {
    status: &'static str,
    mode: CompatibilityMode,
    diagnostics: &'a [Diagnostic],
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<&'a RenderError>,
}

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    if args.is_empty() {
        eprint!("{USAGE}");
        return ExitCode::from(2);
    }

    match args[0].as_str() {
        "-h" | "--help" | "help" => {
            print!("{USAGE}");
            ExitCode::SUCCESS
        }
        "-V" | "--version" | "version" => {
            println!("ferrink {VERSION}");
            ExitCode::SUCCESS
        }
        "render" => cmd_render(&args[1..]),
        "inspect" => cmd_inspect(&args[1..]),
        "validate" => cmd_validate(&args[1..]),
        "coverage" => cmd_coverage(&args[1..]),
        unknown => {
            eprintln!("ferrink: unknown subcommand '{unknown}'\n\n{USAGE}");
            ExitCode::from(2)
        }
    }
}

fn cmd_render(args: &[String]) -> ExitCode {
    let mut input_arg: Option<String> = None;
    let mut output_arg: Option<String> = None;
    let mut mode = CompatibilityMode::Strict;
    let mut mode_set = false;
    let mut allow_dir: Option<PathBuf> = None;
    #[cfg(feature = "javascript")]
    let mut javascript = false;
    let mut diag_json: Option<PathBuf> = None;
    let mut layout_json: Option<PathBuf> = None;
    let mut preview_svg_dir: Option<PathBuf> = None;
    let mut deterministic = false;
    let mut pdfua1_candidate = false;
    let mut pdfa_icc: Option<PathBuf> = None;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "-h" | "--help" => {
                print!("{USAGE}");
                return ExitCode::SUCCESS;
            }
            "-o" | "--output" => {
                let Some(val) = args.get(i + 1) else {
                    eprintln!("ferrink render: missing value for {}", args[i]);
                    return ExitCode::from(2);
                };
                output_arg = Some(val.clone());
                i += 2;
            }
            "--strict" => {
                if mode_set && mode != CompatibilityMode::Strict {
                    eprintln!("ferrink render: cannot combine --strict and --compatible");
                    return ExitCode::from(2);
                }
                mode = CompatibilityMode::Strict;
                mode_set = true;
                i += 1;
            }
            "--compatible" => {
                if mode_set && mode != CompatibilityMode::Compatible {
                    eprintln!("ferrink render: cannot combine --strict and --compatible");
                    return ExitCode::from(2);
                }
                mode = CompatibilityMode::Compatible;
                mode_set = true;
                i += 1;
            }
            #[cfg(feature = "javascript")]
            "--javascript" => {
                javascript = true;
                i += 1;
            }
            "--allow-asset-dir" => {
                let Some(val) = args.get(i + 1) else {
                    eprintln!("ferrink render: missing directory for --allow-asset-dir");
                    return ExitCode::from(2);
                };
                allow_dir = Some(PathBuf::from(val));
                i += 2;
            }
            "--diagnostics-json" => {
                let Some(val) = args.get(i + 1) else {
                    eprintln!("ferrink render: missing path for --diagnostics-json");
                    return ExitCode::from(2);
                };
                diag_json = Some(PathBuf::from(val));
                i += 2;
            }
            "--layout-json" => {
                let Some(val) = args.get(i + 1) else {
                    eprintln!("ferrink render: missing path for --layout-json");
                    return ExitCode::from(2);
                };
                layout_json = Some(PathBuf::from(val));
                i += 2;
            }
            "--preview-svg-dir" => {
                let Some(val) = args.get(i + 1) else {
                    eprintln!("ferrink render: missing directory for --preview-svg-dir");
                    return ExitCode::from(2);
                };
                preview_svg_dir = Some(PathBuf::from(val));
                i += 2;
            }
            "--pdfua1-candidate" => {
                pdfua1_candidate = true;
                i += 1;
            }
            "--pdfa3b-candidate" => {
                if pdfa_icc.is_some() {
                    eprintln!("ferrink render: duplicate --pdfa3b-candidate");
                    return ExitCode::from(2);
                }
                let Some(val) = args.get(i + 1).filter(|v| !v.starts_with('-')) else {
                    eprintln!("ferrink render: missing RGB profile for --pdfa3b-candidate");
                    return ExitCode::from(2);
                };
                pdfa_icc = Some(PathBuf::from(val));
                i += 2;
            }
            "--deterministic" => {
                deterministic = true;
                i += 1;
            }
            flag if flag.starts_with('-') && flag != "-" => {
                eprintln!("ferrink render: unknown option '{flag}'");
                return ExitCode::from(2);
            }
            positional => {
                if input_arg.is_some() {
                    eprintln!("ferrink render: unexpected extra argument '{positional}'");
                    return ExitCode::from(2);
                }
                input_arg = Some(positional.to_string());
                i += 1;
            }
        }
    }

    let Some(input_str) = input_arg else {
        eprintln!("ferrink render: missing <INPUT|-> argument\n\n{USAGE}");
        return ExitCode::from(2);
    };
    let Some(output_str) = output_arg else {
        eprintln!("ferrink render: missing -o / --output <OUTPUT.pdf|->\n\n{USAGE}");
        return ExitCode::from(2);
    };

    let render_input = match load_render_input(&input_str) {
        Ok(inp) => inp,
        Err(err) => {
            let error = RenderError::new(
                if err.kind() == io::ErrorKind::InvalidData {
                    ErrorCode::LimitExceeded
                } else {
                    ErrorCode::IoError
                },
                PipelineStage::Input,
                format!(
                    "failed to read input: {}",
                    ferrink::security::sanitize_for_log(&err.to_string())
                ),
                Vec::new(),
            );
            if let Some(path) = &diag_json {
                let report = DiagnosticsReport {
                    status: "failed",
                    mode,
                    diagnostics: &error.diagnostics,
                    error: Some(&error),
                };
                if let Err(write_err) = write_json_file(path, &report) {
                    eprintln!(
                        "ferrink render: failed to write diagnostics JSON: {}",
                        ferrink::security::sanitize_for_log(&write_err.to_string())
                    );
                }
            }
            eprintln!(
                "ferrink render: {}",
                ferrink::security::sanitize_for_log(&error.to_string())
            );
            return ExitCode::FAILURE;
        }
    };

    let mut options = build_options(mode, allow_dir, deterministic);
    if let Some(path) = pdfa_icc {
        let profile = fs::File::open(path)
            .and_then(|file| read_limited(file, options.limits.max_resource_bytes));
        match profile {
            Ok(bytes) => {
                options.pdfa3b_rgb_icc = Some(bytes);
                options.pdfa3b_identification = true;
            }
            Err(err) => {
                eprintln!(
                    "ferrink render: failed to read RGB profile: {}",
                    ferrink::security::sanitize_for_log(&err.to_string())
                );
                return ExitCode::FAILURE;
            }
        }
    }
    options.pdfua1_candidate = pdfua1_candidate;
    #[cfg(feature = "javascript")]
    let options = RenderOptions {
        javascript,
        ..options
    };
    let engine = Engine::new();
    let need_inspection = layout_json.is_some() || preview_svg_dir.is_some();
    let need_svgs = preview_svg_dir.is_some();

    let result = if need_inspection {
        engine
            .render_with_inspection(&render_input, &options, need_svgs)
            .map(|(out, layout, svgs)| (out, Some(layout), svgs))
    } else {
        engine
            .render(&render_input, &options)
            .map(|out| (out, None, Vec::new()))
    };

    match result {
        Ok((out, maybe_layout, svgs)) => {
            if let Err(err) = write_output_bytes(&output_str, out.pdf.as_bytes()) {
                let error = RenderError::new(
                    ErrorCode::IoError,
                    PipelineStage::Serialization,
                    format!(
                        "failed to write PDF output: {}",
                        ferrink::security::sanitize_for_log(&err.to_string())
                    ),
                    out.diagnostics.clone(),
                );
                if let Some(path) = &diag_json {
                    let report = DiagnosticsReport {
                        status: "failed",
                        mode,
                        diagnostics: &error.diagnostics,
                        error: Some(&error),
                    };
                    if let Err(write_err) = write_json_file(path, &report) {
                        eprintln!(
                            "ferrink render: failed to write diagnostics JSON: {}",
                            ferrink::security::sanitize_for_log(&write_err.to_string())
                        );
                    }
                }
                eprintln!(
                    "ferrink render: {}",
                    ferrink::security::sanitize_for_log(&error.to_string())
                );
                return ExitCode::FAILURE;
            }

            if let (Some(layout_path), Some(layout)) = (&layout_json, &maybe_layout)
                && let Err(err) = write_json_file(layout_path, layout)
            {
                let message = format!(
                    "failed to write layout JSON: {}",
                    ferrink::security::sanitize_for_log(&err.to_string())
                );
                write_failed_report(&diag_json, mode, &out.diagnostics, &message);
                eprintln!("ferrink render: {message}");
                return ExitCode::FAILURE;
            }

            if let Some(svg_dir) = &preview_svg_dir {
                if let Err(err) = fs::create_dir_all(svg_dir) {
                    let message = format!(
                        "failed to create preview SVG directory: {}",
                        ferrink::security::sanitize_for_log(&err.to_string())
                    );
                    write_failed_report(&diag_json, mode, &out.diagnostics, &message);
                    eprintln!("ferrink render: {message}");
                    return ExitCode::FAILURE;
                }
                for (idx, svg) in svgs.iter().enumerate() {
                    let page_path = svg_dir.join(format!("page-{:04}.svg", idx + 1));
                    if let Err(err) = fs::write(&page_path, svg.as_bytes()) {
                        let message = format!(
                            "failed to write {}: {}",
                            ferrink::security::sanitize_for_log(&page_path.display().to_string()),
                            ferrink::security::sanitize_for_log(&err.to_string())
                        );
                        write_failed_report(&diag_json, mode, &out.diagnostics, &message);
                        eprintln!("ferrink render: {message}");
                        return ExitCode::FAILURE;
                    }
                }
            }

            if let Some(diag_path) = &diag_json {
                let status =
                    if out.diagnostics.iter().any(|d| {
                        matches!(d.kind, DiagnosticKind::Unsupported | DiagnosticKind::Error)
                    }) {
                        "rendered_with_warnings"
                    } else {
                        "rendered_ok"
                    };
                let payload = DiagnosticsReport {
                    status,
                    mode,
                    diagnostics: &out.diagnostics,
                    error: None,
                };
                if let Err(err) = write_json_file(diag_path, &payload) {
                    eprintln!(
                        "ferrink render: failed to write diagnostics JSON: {}",
                        ferrink::security::sanitize_for_log(&err.to_string())
                    );
                    return ExitCode::FAILURE;
                }
            }

            for diag in &out.diagnostics {
                if matches!(
                    diag.kind,
                    DiagnosticKind::Unsupported | DiagnosticKind::Error
                ) {
                    eprintln!(
                        "warning: {}",
                        ferrink::security::sanitize_for_log(&diag.to_string())
                    );
                }
            }

            ExitCode::SUCCESS
        }
        Err(err) => {
            if let Some(diag_path) = &diag_json {
                let payload = DiagnosticsReport {
                    status: "failed",
                    mode,
                    diagnostics: &err.diagnostics,
                    error: Some(&err),
                };
                if let Err(write_err) = write_json_file(diag_path, &payload) {
                    eprintln!(
                        "ferrink render: failed to write diagnostics JSON: {}",
                        ferrink::security::sanitize_for_log(&write_err.to_string())
                    );
                }
            }
            eprintln!(
                "ferrink render: {}",
                ferrink::security::sanitize_for_log(&err.to_string())
            );
            ExitCode::FAILURE
        }
    }
}

fn cmd_inspect(args: &[String]) -> ExitCode {
    let mut input_arg: Option<String> = None;
    let mut output_arg = "-".to_string();
    let mut mode = CompatibilityMode::Strict;
    let mut mode_set = false;
    let mut allow_dir: Option<PathBuf> = None;
    #[cfg(feature = "javascript")]
    let mut javascript = false;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "-h" | "--help" => {
                print!("{USAGE}");
                return ExitCode::SUCCESS;
            }
            "-o" | "--output" => {
                let Some(val) = args.get(i + 1) else {
                    eprintln!("ferrink inspect: missing value for {}", args[i]);
                    return ExitCode::from(2);
                };
                output_arg = val.clone();
                i += 2;
            }
            "--strict" => {
                if mode_set && mode != CompatibilityMode::Strict {
                    eprintln!("ferrink inspect: cannot combine --strict and --compatible");
                    return ExitCode::from(2);
                }
                mode = CompatibilityMode::Strict;
                mode_set = true;
                i += 1;
            }
            "--compatible" => {
                if mode_set && mode != CompatibilityMode::Compatible {
                    eprintln!("ferrink inspect: cannot combine --strict and --compatible");
                    return ExitCode::from(2);
                }
                mode = CompatibilityMode::Compatible;
                mode_set = true;
                i += 1;
            }
            #[cfg(feature = "javascript")]
            "--javascript" => {
                javascript = true;
                i += 1;
            }
            "--allow-asset-dir" => {
                let Some(val) = args.get(i + 1) else {
                    eprintln!("ferrink inspect: missing directory for --allow-asset-dir");
                    return ExitCode::from(2);
                };
                allow_dir = Some(PathBuf::from(val));
                i += 2;
            }
            flag if flag.starts_with('-') && flag != "-" => {
                eprintln!("ferrink inspect: unknown option '{flag}'");
                return ExitCode::from(2);
            }
            positional => {
                if input_arg.is_some() {
                    eprintln!("ferrink inspect: unexpected extra argument '{positional}'");
                    return ExitCode::from(2);
                }
                input_arg = Some(positional.to_string());
                i += 1;
            }
        }
    }

    let Some(input_str) = input_arg else {
        eprintln!("ferrink inspect: missing <INPUT|-> argument\n\n{USAGE}");
        return ExitCode::from(2);
    };

    let render_input = match load_render_input(&input_str) {
        Ok(inp) => inp,
        Err(err) => {
            eprintln!("ferrink inspect: failed to read input: {err}");
            return ExitCode::FAILURE;
        }
    };

    let options = build_options(mode, allow_dir, false);
    #[cfg(feature = "javascript")]
    let options = RenderOptions {
        javascript,
        ..options
    };
    let engine = Engine::new();
    match engine.inspect_layout(&render_input, &options) {
        Ok(report) => {
            let mut json = match serde_json::to_vec_pretty(&report) {
                Ok(bytes) => bytes,
                Err(err) => {
                    eprintln!("ferrink inspect: JSON serialization error: {err}");
                    return ExitCode::FAILURE;
                }
            };
            json.push(b'\n');
            if let Err(err) = write_output_bytes(&output_arg, &json) {
                eprintln!("ferrink inspect: failed to write layout JSON: {err}");
                return ExitCode::FAILURE;
            }
            ExitCode::SUCCESS
        }
        Err(err) => {
            eprintln!(
                "ferrink inspect: {}",
                ferrink::security::sanitize_for_log(&err.to_string())
            );
            ExitCode::FAILURE
        }
    }
}

fn cmd_validate(args: &[String]) -> ExitCode {
    let mut input_arg: Option<String> = None;
    let mut as_json = false;
    let mut iso32000 = false;

    for arg in args {
        match arg.as_str() {
            "-h" | "--help" => {
                print!("{USAGE}");
                return ExitCode::SUCCESS;
            }
            "--json" => as_json = true,
            "--iso32000" => iso32000 = true,
            flag if flag.starts_with('-') && flag != "-" => {
                eprintln!("ferrink validate: unknown option '{flag}'");
                return ExitCode::from(2);
            }
            positional => {
                if input_arg.is_some() {
                    eprintln!("ferrink validate: unexpected extra argument '{positional}'");
                    return ExitCode::from(2);
                }
                input_arg = Some(positional.to_string());
            }
        }
    }

    let Some(input_str) = input_arg else {
        eprintln!("ferrink validate: missing <INPUT.pdf|-> argument\n\n{USAGE}");
        return ExitCode::from(2);
    };

    let bytes = match read_raw_bytes(&input_str) {
        Ok(b) => b,
        Err(err) => {
            eprintln!("ferrink validate: failed to read PDF: {err}");
            return ExitCode::FAILURE;
        }
    };

    if iso32000 {
        let report = validate_pdf_iso32000(&bytes);
        if as_json {
            match serde_json::to_string_pretty(&report) {
                Ok(s) => println!("{s}"),
                Err(err) => {
                    eprintln!("ferrink validate: JSON error: {err}");
                    return ExitCode::FAILURE;
                }
            }
        } else if report.valid {
            println!(
                "PDF passed ISO 32000 structural checks: {} ({} bytes, {} objects, {} streams, {} pages, {} warnings)",
                report.pdf_version.as_deref().unwrap_or("unknown"),
                report.byte_len,
                report.object_count,
                report.stream_count,
                report
                    .page_count
                    .map_or_else(|| "?".to_string(), |n| n.to_string()),
                report.findings.len()
            );
            for finding in &report.findings {
                eprintln!(
                    "  - warning {} ({}): {}",
                    finding.code, finding.clause, finding.message
                );
            }
        } else {
            eprintln!("PDF failed ISO 32000 structural checks:");
            for finding in &report.findings {
                let object = finding
                    .object
                    .map_or_else(|| "?".to_string(), |id| id.to_string());
                eprintln!(
                    "  - {:?} {} (object {}, {}): {}",
                    finding.severity, finding.code, object, finding.clause, finding.message
                );
            }
        }
        return if report.valid {
            ExitCode::SUCCESS
        } else {
            ExitCode::FAILURE
        };
    }

    let report = validate_pdf(&bytes);
    if as_json {
        match serde_json::to_string_pretty(&report) {
            Ok(s) => println!("{s}"),
            Err(err) => {
                eprintln!("ferrink validate: JSON error: {err}");
                return ExitCode::FAILURE;
            }
        }
    } else if report.valid {
        println!(
            "PDF passed limited framing and classic xref checks: {} ({} bytes, {} objects, {} pages)",
            report.pdf_version.as_deref().unwrap_or("unknown"),
            report.byte_len,
            report.object_count,
            report
                .page_count
                .map_or_else(|| "?".to_string(), |n| n.to_string())
        );
    } else {
        eprintln!(
            "PDF failed limited checks ({} errors):",
            report.errors.len()
        );
        for err in &report.errors {
            eprintln!("  - {err}");
        }
    }

    if report.valid {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

fn cmd_coverage(args: &[String]) -> ExitCode {
    let mut as_json = false;
    for arg in args {
        match arg.as_str() {
            "-h" | "--help" => {
                print!("{USAGE}");
                return ExitCode::SUCCESS;
            }
            "--json" => as_json = true,
            other => {
                eprintln!("ferrink coverage: unknown option '{other}'");
                return ExitCode::from(2);
            }
        }
    }

    let entries = coverage_matrix();
    if as_json {
        match serde_json::to_string_pretty(entries) {
            Ok(s) => println!("{s}"),
            Err(err) => {
                eprintln!("ferrink coverage: JSON error: {err}");
                return ExitCode::FAILURE;
            }
        }
    } else {
        for entry in entries {
            println!(
                "{:<12} {:<34} {:<24} {}",
                entry.category,
                entry.feature,
                format!("{:?}", entry.status),
                entry.notes
            );
        }
    }
    ExitCode::SUCCESS
}

fn load_render_input(input_str: &str) -> io::Result<RenderInput> {
    if input_str == "-" {
        let limit = RenderOptions::default().limits.max_input_bytes;
        let buf = read_limited(io::stdin().lock(), limit)?;
        Ok(RenderInput::from_bytes(buf))
    } else {
        let path = match fs::canonicalize(input_str) {
            Ok(p) => p,
            Err(err) if err.kind() == io::ErrorKind::Unsupported => PathBuf::from(input_str),
            Err(err) => return Err(err),
        };
        Ok(RenderInput::from_file(path))
    }
}

const MAX_SCREEN_PDF_BYTES: usize = 256 * 1024 * 1024;

fn read_limited(input: impl Read, limit: usize) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    input.take(limit as u64 + 1).read_to_end(&mut bytes)?;
    if bytes.len() > limit {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "input exceeds byte limit",
        ));
    }
    Ok(bytes)
}

fn read_raw_bytes(input_str: &str) -> io::Result<Vec<u8>> {
    if input_str == "-" {
        read_limited(io::stdin().lock(), MAX_SCREEN_PDF_BYTES)
    } else {
        read_limited(fs::File::open(input_str)?, MAX_SCREEN_PDF_BYTES)
    }
}

fn build_options(
    mode: CompatibilityMode,
    allow_dir: Option<PathBuf>,
    deterministic: bool,
) -> RenderOptions {
    let mut options = RenderOptions {
        mode,
        deterministic,
        ..RenderOptions::default()
    };
    if let Some(dir) = allow_dir {
        options.resolver = Arc::new(AuthorizedFileResolver::with_directory(dir));
    }
    options
}

fn write_output_bytes(output_str: &str, bytes: &[u8]) -> io::Result<()> {
    if output_str == "-" {
        let mut out = io::stdout().lock();
        out.write_all(bytes)?;
        out.flush()
    } else {
        let path = Path::new(output_str);
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            fs::create_dir_all(parent)?;
        }
        fs::write(path, bytes)
    }
}

fn write_failed_report(
    path: &Option<PathBuf>,
    mode: CompatibilityMode,
    diagnostics: &[Diagnostic],
    message: &str,
) {
    if let Some(path) = path {
        let error = RenderError::new(
            ErrorCode::IoError,
            PipelineStage::Serialization,
            message,
            diagnostics.to_vec(),
        );
        let report = DiagnosticsReport {
            status: "failed",
            mode,
            diagnostics: &error.diagnostics,
            error: Some(&error),
        };
        if let Err(err) = write_json_file(path, &report) {
            eprintln!("ferrink render: failed to write diagnostics JSON: {err}");
        }
    }
}

fn write_json_file<T: Serialize>(path: &Path, value: &T) -> io::Result<()> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)?;
    }
    let mut encoded = serde_json::to_vec_pretty(value)
        .map_err(|err| io::Error::new(io::ErrorKind::InvalidData, err))?;
    encoded.push(b'\n');
    fs::write(path, encoded)
}

#[cfg(test)]
mod tests {
    use super::read_limited;

    #[test]
    fn bounded_read_accepts_exact_limit_and_rejects_the_next_byte() {
        assert_eq!(read_limited(&b"abcd"[..], 4).unwrap(), b"abcd");
        assert!(read_limited(&b"abcde"[..], 4).is_err());
        assert!(read_limited(&b""[..], 0).unwrap().is_empty());
    }
}
