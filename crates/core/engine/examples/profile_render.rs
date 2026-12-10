//! Render a document with timing and width measurement instrumentation.
use std::{env, error::Error, fs, path::Path, time::Instant};

use render_core::{Engine, RenderInput, RenderOptions};

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<_> = env::args_os().skip(1).collect();
    let [mode, input, output] = args.as_slice() else {
        return Err("usage: profile_render cached|uncached INPUT.html OUTPUT.pdf".into());
    };
    let cache = match mode.to_str() {
        Some("cached") => true,
        Some("uncached") => false,
        _ => return Err("expected cached or uncached".into()),
    };

    let engine = Engine::default();
    let options = RenderOptions::default();
    let input = RenderInput::from_file(Path::new(input));
    let start = Instant::now();
    let (render, profile) = engine.render_profiled(&input, &options, cache)?;
    let total = start.elapsed();
    fs::write(output, render.pdf.as_bytes())?;

    println!("total_ns\t{}", total.as_nanos());
    for (stage, elapsed) in profile.stages {
        println!("{}_ns\t{}", stage.as_str(), elapsed.as_nanos());
    }
    println!("text_ns\t{}", profile.text.elapsed.as_nanos());
    println!("width_requests\t{}", profile.text.width_requests);
    println!("width_cache_hits\t{}", profile.text.width_cache_hits);
    println!("width_shapes\t{}", profile.text.width_shapes);
    Ok(())
}
