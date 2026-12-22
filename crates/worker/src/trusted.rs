//! Operator-pinned template for the local file benchmark protocols only.
use render_core::{
    CompatibilityMode, Engine, ErrorCode, Pdf, PipelineStage, RenderError, RenderInput,
    RenderLimits, RenderOptions, RenderOutput, Renderer,
};
use std::{
    fs,
    io::{self, Read},
    path::{Path, PathBuf},
};

pub struct Trusted {
    path: PathBuf,
    approved: Vec<u8>,
    engine: Engine,
}

fn snapshot(path: &Path) -> io::Result<Vec<u8>> {
    let limit = RenderLimits::default().max_input_bytes;
    if !path.is_absolute() || !fs::symlink_metadata(path)?.is_file() {
        return Err(io::Error::other(
            "expected an absolute regular template file",
        ));
    }
    let mut bytes = Vec::new();
    fs::File::open(path)?
        .take(limit as u64 + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() > limit {
        return Err(io::Error::other("template exceeds input limit"));
    }
    Ok(bytes)
}

impl Trusted {
    pub fn new(path: PathBuf) -> io::Result<Self> {
        Ok(Self {
            approved: snapshot(&path)?,
            path,
            engine: Engine::default(),
        })
    }
    pub fn job(&self, path: &Path, mode: CompatibilityMode) -> Result<RenderOutput, RenderError> {
        let javascript = path.as_os_str() == self.path.as_os_str();
        let input = if javascript {
            // Never reopen the path between authorization and execution.
            let bytes = snapshot(path)
                .ok()
                .filter(|b| b == &self.approved)
                .ok_or_else(|| {
                    RenderError::new(
                        ErrorCode::InvalidInput,
                        PipelineStage::Input,
                        "trusted template changed or unavailable",
                        vec![],
                    )
                })?;
            RenderInput::from_bytes(bytes)
        } else {
            RenderInput::from_file(path)
        };
        self.engine.render(
            &input,
            &RenderOptions {
                javascript,
                mode,
                ..Default::default()
            },
        )
    }
}

impl Renderer for Trusted {
    type Error = io::Error;
    fn render_pdf(&mut self, path: &Path) -> io::Result<Pdf> {
        self.job(path, CompatibilityMode::Strict)
            .map(|r| r.pdf)
            .map_err(io::Error::other)
    }
}
