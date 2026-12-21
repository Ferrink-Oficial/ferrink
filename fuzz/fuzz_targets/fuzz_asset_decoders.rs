#![no_main]

use std::collections::BTreeSet;

use libfuzzer_sys::fuzz_target;
use render_core::assets::{decode_image, parse_data_uri};
use render_core::font_subset::subset_truetype_deterministic;
use render_core::fonts::{FontCatalog, FontStyle, FontWeight};
use render_core::options::RenderLimits;

fuzz_target!(|data: &[u8]| {
    if data.len() > 64 * 1024 {
        return;
    }
    let limits = RenderLimits {
        max_resource_bytes: 64 * 1024,
        max_image_pixels: 65_536,
        max_decoded_image_bytes: 262_144,
        ..RenderLimits::default()
    };

    // 1. Direct raster image decoding (PNG / JPEG / malformed headers).
    let mut decoded_bytes = 0usize;
    let _ = decode_image(data, &limits, &mut decoded_bytes);

    // 2. Direct `data:` URI parsing when input is valid UTF-8.
    if let Ok(text) = std::str::from_utf8(data) {
        let _ = parse_data_uri(text, limits.max_resource_bytes);
    }

    // 3. Direct TrueType/OpenType font parsing and deterministic subsetting.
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
