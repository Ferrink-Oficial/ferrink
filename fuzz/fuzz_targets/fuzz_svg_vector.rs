#![no_main]

use ferrink::options::{RenderInput, RenderLimits, RenderOptions};
use ferrink::{CompatibilityMode, Engine};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    if data.len() > 32 * 1024 {
        return;
    }
    let Ok(svg_fragment) = std::str::from_utf8(data) else {
        return;
    };
    let html = format!(
        "<!doctype html><html><body><svg width=\"200\" height=\"200\" viewBox=\"0 0 200 200\">{svg_fragment}</svg></body></html>"
    );
    let engine = Engine::new();
    let opts = RenderOptions {
        mode: CompatibilityMode::Compatible,
        limits: RenderLimits {
            max_svg_nodes: 256,
            max_pages: 4,
            ..RenderLimits::default()
        },
        ..RenderOptions::default()
    };
    let _ = engine.render(&RenderInput::from_bytes(html.as_bytes()), &opts);
});
