//! Candidate only: validate output with veraPDF and validate XML separately.
use render_core::{Engine, RenderInput, RenderOptions, XmlAttachment, XmlRelationship};
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = std::env::args_os().collect();
    if args.len() != 4 {
        return Err("usage: pdfa3b_candidate RGB.icc invoice.xml output.pdf".into());
    }
    let options = RenderOptions {
        pdfa3b_rgb_icc: Some(std::fs::read(&args[1])?),
        xml_attachment: Some(XmlAttachment {
            filename: "invoice.xml".into(),
            bytes: std::fs::read(&args[2])?,
            relationship: XmlRelationship::Alternative,
        }),
        ..Default::default()
    };
    let pdf = Engine::default()
        .render(&RenderInput::from_bytes(b"<h1>Invoice</h1>"), &options)?
        .pdf;
    std::fs::write(&args[3], pdf.as_bytes())?;
    Ok(())
}
