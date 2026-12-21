#![no_main]

use ferrink::options::{RenderInput, RenderLimits, RenderOptions};
use ferrink::{CompatibilityMode, Engine};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    if data.len() > 64 * 1024 {
        return;
    }
    let engine = Engine::new();
    let limits = RenderLimits {
        max_input_bytes: 64 * 1024,
        max_dom_nodes: 2_000,
        max_dom_depth: 64,
        max_pages: 16,
        max_glyphs: 20_000,
        max_table_cells: 4_096,
        ..RenderLimits::default()
    };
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
