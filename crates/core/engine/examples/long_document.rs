//! Synthetic long-document probe. The production page limit remains unchanged.
use render_core::{Engine, RenderInput, RenderOptions};
use std::fmt::Write;
use std::io::{self, Write as _};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut html = String::from("<style>@page {size: A5 landscape} p {break-before: page}</style>");
    for number in 1..=2000 {
        write!(html, "<p>Record{number:04}</p>")?;
    }
    let mut options = RenderOptions::default();
    options.limits.max_pages = 2000;
    options.deterministic = true;
    let output = Engine::default().render(&RenderInput::from_bytes(html.as_bytes()), &options)?;
    io::stdout().lock().write_all(output.pdf.as_bytes())?;
    Ok(())
}
