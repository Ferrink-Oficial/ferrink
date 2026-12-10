#![no_main]

use ferrink::options::{RenderInput, RenderLimits, RenderOptions};
use ferrink::{CompatibilityMode, Engine};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    if data.len() > 32 * 1024 {
        return;
    }
    let Ok(css) = std::str::from_utf8(data) else {
        return;
    };
    let html = format!("<!doctype html><html><head><style>{css}</style></head><body><p>Fuzz</p></body></html>");
    let engine = Engine::new();
    let opts = RenderOptions {
        mode: CompatibilityMode::Compatible,
        limits: RenderLimits {
            max_css_bytes: 32 * 1024,
            max_pages: 8,
            ..RenderLimits::default()
        },
        ..RenderOptions::default()
    };
    let _ = engine.render(&RenderInput::from_bytes(html.as_bytes()), &opts);
});
