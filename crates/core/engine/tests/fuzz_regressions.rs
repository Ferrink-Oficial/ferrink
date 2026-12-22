//! Stable-Rust replay of every versioned seed and minimized regression under `fuzz/`.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use render_core::assets::{decode_image, parse_data_uri, resolve_asset_uri};
use render_core::font_subset::subset_truetype_deterministic;
use render_core::fonts::{FontCatalog, FontStyle, FontWeight};
use render_core::{CompatibilityMode, Engine, RenderInput, RenderLimits, RenderOptions};

fn fuzz_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../fuzz")
}

fn collect_inputs(target: &str) -> Vec<PathBuf> {
    let root = fuzz_root();
    let mut files = Vec::new();
    for subdir in ["corpus", "regressions"] {
        let dir = root.join(subdir).join(target);
        assert!(dir.is_dir(), "missing fuzz directory: {}", dir.display());
        let mut dir_files = Vec::new();
        for entry in fs::read_dir(&dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_file() {
                dir_files.push(path);
            }
        }
        assert!(
            !dir_files.is_empty(),
            "fuzz directory must not be empty: {}",
            dir.display()
        );
        files.extend(dir_files);
    }
    files.sort();
    files
}

fn replay_file(path: &Path, f: impl Fn(&[u8])) {
    let data = fs::read(path).unwrap_or_else(|e| panic!("failed reading {}: {e}", path.display()));
    f(&data);
}

#[test]
fn replay_fuzz_html_render_corpus_and_regressions() {
    let engine = Engine::default();
    let limits = RenderLimits {
        max_input_bytes: 64 * 1024,
        max_dom_nodes: 2_000,
        max_dom_depth: 64,
        max_pages: 16,
        max_glyphs: 20_000,
        max_table_cells: 4_096,
        ..RenderLimits::default()
    };
    for path in collect_inputs("fuzz_html_render") {
        replay_file(&path, |data| {
            for (mode, deterministic) in [
                (CompatibilityMode::Strict, false),
                (CompatibilityMode::Compatible, true),
            ] {
                let opts = RenderOptions {
                    mode,
                    limits,
                    deterministic,
                    ..RenderOptions::default()
                };
                let _ = engine.render(&RenderInput::from_bytes(data), &opts);
            }
        });
    }
}

#[test]
fn replay_fuzz_css_styles_corpus_and_regressions() {
    let engine = Engine::default();
    let opts = RenderOptions {
        mode: CompatibilityMode::Compatible,
        limits: RenderLimits {
            max_css_bytes: 32 * 1024,
            max_pages: 8,
            ..RenderLimits::default()
        },
        ..RenderOptions::default()
    };
    for path in collect_inputs("fuzz_css_styles") {
        replay_file(&path, |data| {
            if let Ok(css) = std::str::from_utf8(data) {
                let html = format!(
                    "<!doctype html><html><head><style>{css}</style></head><body><p>Fuzz</p></body></html>"
                );
                let _ = engine.render(&RenderInput::from_bytes(html.as_bytes()), &opts);
            }
        });
    }
}

#[test]
fn replay_fuzz_svg_vector_corpus_and_regressions() {
    let engine = Engine::default();
    let opts = RenderOptions {
        mode: CompatibilityMode::Compatible,
        limits: RenderLimits {
            max_svg_nodes: 256,
            max_pages: 4,
            ..RenderLimits::default()
        },
        ..RenderOptions::default()
    };
    for path in collect_inputs("fuzz_svg_vector") {
        replay_file(&path, |data| {
            if let Ok(svg_fragment) = std::str::from_utf8(data) {
                let html = format!(
                    "<!doctype html><html><body><svg width=\"200\" height=\"200\" viewBox=\"0 0 200 200\">{svg_fragment}</svg></body></html>"
                );
                let _ = engine.render(&RenderInput::from_bytes(html.as_bytes()), &opts);
            }
        });
    }
}

#[test]
fn replay_fuzz_table_pagination_corpus_and_regressions() {
    let engine = Engine::default();
    let opts = RenderOptions {
        mode: CompatibilityMode::Compatible,
        limits: RenderLimits {
            max_pages: 16,
            max_dom_nodes: 1_500,
            max_dom_depth: 32,
            max_table_cells: 4_096,
            ..RenderLimits::default()
        },
        ..RenderOptions::default()
    };
    for path in collect_inputs("fuzz_table_pagination") {
        replay_file(&path, |data| {
            if let Ok(rows) = std::str::from_utf8(data) {
                let html = format!(
                    "<!doctype html><html><head><style>@page {{ size: 220pt 120pt; margin: 10pt; }}</style></head><body><table><thead><tr><th>H1</th><th>H2</th></tr></thead><tbody>{rows}</tbody></table></body></html>"
                );
                let _ = engine.render(&RenderInput::from_bytes(html.as_bytes()), &opts);
            }
        });
    }
}

#[test]
fn replay_fuzz_asset_decoders_corpus_and_regressions() {
    let limits = RenderLimits {
        max_resource_bytes: 64 * 1024,
        max_image_pixels: 65_536,
        max_decoded_image_bytes: 262_144,
        ..RenderLimits::default()
    };
    for path in collect_inputs("fuzz_asset_decoders") {
        replay_file(&path, |data| {
            let mut decoded_bytes = 0usize;
            let _ = decode_image(data, &limits, &mut decoded_bytes);
            if let Ok(text) = std::str::from_utf8(data) {
                let _ = parse_data_uri(text, limits.max_resource_bytes);
                let _ = resolve_asset_uri(
                    text,
                    None,
                    &render_core::DenyAllResolver,
                    limits.max_resource_bytes,
                );
                let _ = render_core::security::sanitize_uri_for_log(text);
            }
            if let Ok(face) = FontCatalog::parse_face_bytes(
                data.to_vec(),
                "FuzzFont",
                None,
                FontWeight::NORMAL,
                FontStyle::Normal,
                "test",
            ) {
                let gids: BTreeSet<u16> = [0u16, 1, 2, 3, 42].into_iter().collect();
                let _ = subset_truetype_deterministic(&face, &gids);
            }
        });
    }
}

#[test]
fn data_uri_utf8_boundary_does_not_panic() {
    let input = "data\u{0187}ext/plain;SGVsbG8=";
    assert!(parse_data_uri(input, 1024).is_err());
    assert!(resolve_asset_uri(input, None, &render_core::DenyAllResolver, 1024).is_err());
    let sanitized = render_core::security::sanitize_uri_for_log(input);
    assert!(!sanitized.is_empty());
}
