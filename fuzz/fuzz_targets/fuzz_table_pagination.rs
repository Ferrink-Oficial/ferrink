#![no_main]

use ferrink::options::{RenderInput, RenderLimits, RenderOptions};
use ferrink::{CompatibilityMode, Engine};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    if data.len() > 32 * 1024 {
        return;
    }
    let Ok(rows) = std::str::from_utf8(data) else {
        return;
    };
    let html = format!(
        "<!doctype html><html><head><style>@page {{ size: 220pt 120pt; margin: 10pt; }}</style></head><body><table><thead><tr><th>H1</th><th>H2</th></tr></thead><tbody>{rows}</tbody></table></body></html>"
    );
    let engine = Engine::new();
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
    let _ = engine.render(&RenderInput::from_bytes(html.as_bytes()), &opts);
});
