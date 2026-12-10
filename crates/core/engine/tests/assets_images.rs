use std::fs;
use std::io::Cursor;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use render_core::assets::{ImageColorSpace, ImageFormat, ImagePixelData};
use render_core::draw::DrawOp;
use render_core::native::NativeRenderer;
use render_core::{
    AuthorizedFileResolver, CompatibilityMode, Engine, ErrorCode, RenderInput, RenderLimits,
    RenderOptions, Renderer,
};

fn temp_dir(prefix: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("{prefix}-{}-{nanos}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn encode_base64(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b0 = chunk[0];
        let b1 = *chunk.get(1).unwrap_or(&0);
        let b2 = *chunk.get(2).unwrap_or(&0);
        let n = (u32::from(b0) << 16) | (u32::from(b1) << 8) | u32::from(b2);
        out.push(TABLE[((n >> 18) & 63) as usize] as char);
        out.push(TABLE[((n >> 12) & 63) as usize] as char);
        out.push(if chunk.len() > 1 {
            TABLE[((n >> 6) & 63) as usize] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            TABLE[(n & 63) as usize] as char
        } else {
            '='
        });
    }
    out
}

fn make_png(width: u32, height: u32, color_type: png::ColorType, pixels: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(Cursor::new(&mut out), width, height);
    encoder.set_color(color_type);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().unwrap();
    writer.write_image_data(pixels).unwrap();
    drop(writer);
    out
}

fn make_indexed_png_with_trns(width: u32, height: u32) -> Vec<u8> {
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(Cursor::new(&mut out), width, height);
    encoder.set_color(png::ColorType::Indexed);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.set_palette(vec![255, 0, 0, 0, 0, 255]);
    encoder.set_trns(vec![128, 255]);
    let mut writer = encoder.write_header().unwrap();
    let data = vec![0u8; (width * height) as usize];
    writer.write_image_data(&data).unwrap();
    drop(writer);
    out
}

/// Minimal deterministic baseline JPEG (SOI + APP0 + DQT + SOF0 + DHT + SOS + ECS + EOI).
fn make_minimal_jpeg(width: u16, height: u16, gray: bool) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(&[0xFF, 0xD8]); // SOI
    // APP0 JFIF
    out.extend_from_slice(&[
        0xFF, 0xE0, 0x00, 0x10, b'J', b'F', b'I', b'F', 0x00, 0x01, 0x01, 0x00, 0x00, 0x01, 0x00,
        0x01, 0x00, 0x00,
    ]);
    // DQT (table 0, all 1s)
    out.extend_from_slice(&[0xFF, 0xDB, 0x00, 0x43, 0x00]);
    out.extend_from_slice(&[1u8; 64]);
    // SOF0
    let comps = if gray { 1u8 } else { 3u8 };
    let sof_len = 8 + 3 * u16::from(comps);
    out.extend_from_slice(&[0xFF, 0xC0]);
    out.extend_from_slice(&sof_len.to_be_bytes());
    out.push(8); // precision
    out.extend_from_slice(&height.to_be_bytes());
    out.extend_from_slice(&width.to_be_bytes());
    out.push(comps);
    for id in 1..=comps {
        out.extend_from_slice(&[id, 0x11, 0x00]);
    }
    // DHT DC table 0: 1 symbol of length 1 (value 0 -> code 0)
    out.extend_from_slice(&[0xFF, 0xC4, 0x00, 0x14, 0x00]);
    out.extend_from_slice(&[1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
    // DHT AC table 0: 1 symbol of length 1 (value 0x00 EOB -> code 0)
    out.extend_from_slice(&[0xFF, 0xC4, 0x00, 0x14, 0x10]);
    out.extend_from_slice(&[1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
    // SOS
    let sos_len = 6 + 2 * u16::from(comps);
    out.extend_from_slice(&[0xFF, 0xDA]);
    out.extend_from_slice(&sos_len.to_be_bytes());
    out.push(comps);
    for id in 1..=comps {
        out.extend_from_slice(&[id, 0x00]);
    }
    out.extend_from_slice(&[0x00, 0x3F, 0x00]);
    // Entropy-coded MCU blocks: each component has DC=0 (1 bit '0') + AC=EOB (1 bit '0') -> 0x00
    let mcu_x = width.div_ceil(8) as usize;
    let mcu_y = height.div_ceil(8) as usize;
    let total_bits = mcu_x * mcu_y * usize::from(comps) * 2;
    let total_bytes = total_bits.div_ceil(8);
    out.resize(out.len() + total_bytes, 0x00);
    out.extend_from_slice(&[0xFF, 0xD9]); // EOI
    out
}

#[test]
fn png_jpeg_transparency_and_xobject_deduplication() {
    let engine = Engine::default();

    let rgba_png = make_png(
        4,
        2,
        png::ColorType::Rgba,
        &[
            255, 0, 0, 255, 0, 255, 0, 128, 0, 0, 255, 64, 255, 255, 0, 0, //
            255, 0, 0, 255, 0, 255, 0, 128, 0, 0, 255, 64, 255, 255, 0, 0,
        ],
    );
    let indexed_png = make_indexed_png_with_trns(2, 2);
    let gray_png = make_png(2, 2, png::ColorType::Grayscale, &[10, 20, 30, 40]);
    let rgb_jpeg = make_minimal_jpeg(16, 8, false);
    let gray_jpeg = make_minimal_jpeg(8, 8, true);

    let html = format!(
        r#"<!doctype html><html><body>
        <p><img src="data:image/png;base64,{rgba}">
           <img src="data:image/png;base64,{rgba}">
           <img src="data:image/png;base64,{indexed}">
           <img src="data:image/png;base64,{gray}">
           <img src="data:image/jpeg;base64,{jpeg_rgb}">
           <img src="data:image/jpeg;base64,{jpeg_gray}"></p>
        </body></html>"#,
        rgba = encode_base64(&rgba_png),
        indexed = encode_base64(&indexed_png),
        gray = encode_base64(&gray_png),
        jpeg_rgb = encode_base64(&rgb_jpeg),
        jpeg_gray = encode_base64(&gray_jpeg),
    );

    let out = engine
        .render_debug(
            &RenderInput::from_bytes(html.as_bytes()),
            &RenderOptions::default(),
        )
        .unwrap();
    let pdf_str = String::from_utf8_lossy(out.pdf.as_bytes());

    // 5 unique images (rgba appears twice -> deduplicated)
    assert_eq!(engine.asset_cache().len_images(), 5);
    assert!(pdf_str.contains("/Im0 "));
    assert!(pdf_str.contains("/Im4 "));
    assert!(!pdf_str.contains("/Im5 "));
    // RGBA and Indexed+tRNS emit /SMask, JPEGs emit /DCTDecode, Grayscale uses /DeviceGray
    assert!(pdf_str.contains("/SMask "));
    assert!(pdf_str.contains("/Filter /DCTDecode"));
    assert!(pdf_str.contains("/ColorSpace /DeviceGray"));
    assert!(pdf_str.contains("/ColorSpace /DeviceRGB"));

    // DisplayList has 6 Image draw ops
    let image_ops: Vec<_> = out.artifacts.display_list.pages[0]
        .ops
        .iter()
        .filter(|op| matches!(op, DrawOp::Image { .. }))
        .collect();
    assert_eq!(image_ops.len(), 6);
}

#[test]
fn image_dimensions_aspect_ratio_and_block_layout() {
    let engine = Engine::default();
    let rgb_jpeg = make_minimal_jpeg(160, 80, false); // 2:1 aspect ratio, intrinsic 120pt x 60pt
    let b64 = encode_base64(&rgb_jpeg);

    let html = format!(
        r#"<!doctype html><html><style>
        .w-only {{ width: 80pt; }}
        .h-only {{ height: 30pt; }}
        .clamped {{ max-width: 60pt; }}
        .blk {{ display: block; width: 40pt; margin-top: 10pt; }}
        </style><body>
        <p><img class="w-only" src="data:image/jpeg;base64,{b64}"></p>
        <p><img class="h-only" src="data:image/jpeg;base64,{b64}"></p>
        <p><img class="clamped" src="data:image/jpeg;base64,{b64}"></p>
        <p><img width="100" src="data:image/jpeg;base64,{b64}"></p>
        <img class="blk" src="data:image/jpeg;base64,{b64}">
        </body></html>"#
    );

    let out = engine
        .render_debug(
            &RenderInput::from_bytes(html.as_bytes()),
            &RenderOptions::default(),
        )
        .unwrap();

    let dims: Vec<(f32, f32)> = out.artifacts.display_list.pages[0]
        .ops
        .iter()
        .filter_map(|op| match op {
            DrawOp::Image {
                width_pt,
                height_pt,
                ..
            } => Some((*width_pt, *height_pt)),
            _ => None,
        })
        .collect();

    assert_eq!(dims.len(), 5);
    assert!((dims[0].0 - 80.0).abs() < 1e-3 && (dims[0].1 - 40.0).abs() < 1e-3);
    assert!((dims[1].0 - 60.0).abs() < 1e-3 && (dims[1].1 - 30.0).abs() < 1e-3);
    assert!((dims[2].0 - 60.0).abs() < 1e-3 && (dims[2].1 - 30.0).abs() < 1e-3);
    // HTML width="100" -> 75pt x 37.5pt
    assert!((dims[3].0 - 75.0).abs() < 1e-3 && (dims[3].1 - 37.5).abs() < 1e-3);
    assert!((dims[4].0 - 40.0).abs() < 1e-3 && (dims[4].1 - 20.0).abs() < 1e-3);
}

#[test]
fn relative_paths_authorized_dir_link_css_and_font_face() {
    let dir = temp_dir("render-core-assets-assets");
    let sub = dir.join("sub");
    fs::create_dir_all(&sub).unwrap();

    let png_bytes = make_png(4, 4, png::ColorType::Rgb, &[120u8; 4 * 4 * 3]);
    fs::write(sub.join("logo.png"), &png_bytes).unwrap();
    fs::write(
        dir.join("style.css"),
        r#"@font-face { font-family: "CustomBrand"; src: url("brand.ttf") format("truetype"); }
           body { font-family: "CustomBrand", sans-serif; }
           img { width: 48pt; }"#,
    )
    .unwrap();
    let font_bytes = include_bytes!("../../../../assets/fonts/LiberationSans-Regular.ttf");
    fs::write(dir.join("brand.ttf"), font_bytes).unwrap();

    let html_path = dir.join("doc.html");
    fs::write(
        &html_path,
        r#"<!doctype html><html><head>
        <link rel="stylesheet" href="style.css">
        </head><body>
        <p>Brand font text</p>
        <figure><img src="sub/logo.png" alt="Logo"><figcaption>Caption</figcaption></figure>
        </body></html>"#,
    )
    .unwrap();

    // Denied by default under DenyAllResolver
    let engine = Engine::default();
    let err = engine
        .render(
            &RenderInput::from_file(&html_path),
            &RenderOptions::default(),
        )
        .unwrap_err();
    assert_eq!(err.code, ErrorCode::ResourceDenied);

    // Allowed with AuthorizedFileResolver::with_directory and NativeRenderer::with_asset_dir
    let opts = RenderOptions {
        resolver: Arc::new(AuthorizedFileResolver::with_directory(dir.clone())),
        ..RenderOptions::default()
    };
    let out = engine
        .render(&RenderInput::from_file(&html_path), &opts)
        .unwrap();
    assert_eq!(engine.asset_cache().len_fonts(), 1);
    assert_eq!(engine.asset_cache().len_images(), 1);
    let pdf_str = String::from_utf8_lossy(out.pdf.as_bytes());
    assert!(pdf_str.contains("/Im0 "));

    // NativeRenderer::with_asset_dir produces identical PDF
    let mut nr = NativeRenderer::with_asset_dir(dir);
    let nr_pdf = nr.render_pdf(&html_path).unwrap();
    assert_eq!(out.pdf.as_bytes(), nr_pdf.as_bytes());
    let (profiled_pdf, profile) = nr.render_profiled(&html_path).unwrap();
    assert_eq!(nr_pdf.as_bytes(), profiled_pdf.as_bytes());
    assert_eq!(profile.stages.len(), 7);
    assert!(NativeRenderer.render_profiled(&html_path).is_err());
}

#[test]
fn data_uri_font_face_works_under_default_resolver() {
    let engine = Engine::default();
    let font_b64 = encode_base64(include_bytes!("../../../../assets/fonts/DejaVuSerif.ttf"));
    let html = format!(
        r#"<!doctype html><html><head><style>
        @font-face {{ font-family: "InlineSerif"; src: url("data:font/ttf;base64,{font_b64}") format("truetype"); }}
        p {{ font-family: "InlineSerif"; }}
        </style></head><body><p>Hello @font-face</p></body></html>"#
    );
    let out = engine
        .render_debug(
            &RenderInput::from_bytes(html.as_bytes()),
            &RenderOptions::default(),
        )
        .unwrap();
    assert!(!out.artifacts.styled.custom_fonts.is_empty());
    assert!(out.pdf.as_bytes().starts_with(b"%PDF-1.7"));
}

#[test]
fn image_corruption_zero_dimensions_limits_and_security_boundaries() {
    let engine = Engine::default();

    // 1. Corrupt PNG and JPEG
    for (mime, payload) in [
        ("image/png", b"\x89PNG\r\n\x1a\ncorrupt".as_slice()),
        ("image/jpeg", b"\xFF\xD8\xFF\xE0corrupt".as_slice()),
    ] {
        let html = format!(
            r#"<img src="data:{mime};base64,{}">"#,
            encode_base64(payload)
        );
        let err = engine
            .render(
                &RenderInput::from_bytes(html.as_bytes()),
                &RenderOptions::default(),
            )
            .unwrap_err();
        assert_eq!(err.code, ErrorCode::InvalidInput);
    }

    // 2. 0x0 PNG dimensions (manually patched IHDR with 0 width/height)
    let mut zero_png = make_png(1, 1, png::ColorType::Grayscale, &[0]);
    zero_png[16..20].copy_from_slice(&0u32.to_be_bytes());
    let zero_html = format!(
        r#"<img src="data:image/png;base64,{}">"#,
        encode_base64(&zero_png)
    );
    assert_eq!(
        engine
            .render(
                &RenderInput::from_bytes(zero_html.as_bytes()),
                &RenderOptions::default()
            )
            .unwrap_err()
            .code,
        ErrorCode::InvalidInput
    );

    // 3. Pixel count limit: exact boundary passes, +1 fails
    let png_4x4 = make_png(4, 4, png::ColorType::Grayscale, &[0u8; 16]);
    let img_html = format!(
        r#"<img src="data:image/png;base64,{}">"#,
        encode_base64(&png_4x4)
    );
    let at_limit = RenderOptions {
        limits: RenderLimits {
            max_image_pixels: 16,
            ..Default::default()
        },
        ..Default::default()
    };
    assert!(
        engine
            .render(&RenderInput::from_bytes(img_html.as_bytes()), &at_limit)
            .is_ok()
    );
    let over_limit = RenderOptions {
        limits: RenderLimits {
            max_image_pixels: 15,
            ..Default::default()
        },
        ..Default::default()
    };
    assert_eq!(
        engine
            .render(&RenderInput::from_bytes(img_html.as_bytes()), &over_limit)
            .unwrap_err()
            .code,
        ErrorCode::LimitExceeded
    );

    // 4. Decoded image byte limit (decompression bomb guard even on cached re-use!)
    let bomb_limit = RenderOptions {
        limits: RenderLimits {
            max_decoded_image_bytes: 15,
            ..Default::default()
        },
        ..Default::default()
    };
    assert_eq!(
        engine
            .render(&RenderInput::from_bytes(img_html.as_bytes()), &bomb_limit)
            .unwrap_err()
            .code,
        ErrorCode::LimitExceeded
    );

    // 5. max_images limit
    let two_imgs = format!(
        r#"<img src="data:image/png;base64,{b}"><img src="data:image/png;base64,{b}">"#,
        b = encode_base64(&png_4x4)
    );
    let one_img_limit = RenderOptions {
        limits: RenderLimits {
            max_images: 1,
            ..Default::default()
        },
        ..Default::default()
    };
    assert_eq!(
        engine
            .render(
                &RenderInput::from_bytes(two_imgs.as_bytes()),
                &one_img_limit
            )
            .unwrap_err()
            .code,
        ErrorCode::LimitExceeded
    );

    // 6. Missing local file fails Strict mode
    let dir = temp_dir("render-core-assets-sec");
    let outside_dir = temp_dir("render-core-assets-outside");
    let secret = outside_dir.join("secret.png");
    fs::write(&secret, &png_4x4).unwrap();

    let dir_opts = RenderOptions {
        resolver: Arc::new(AuthorizedFileResolver::with_directory(dir.clone())),
        ..RenderOptions::default()
    };
    let missing_err = engine
        .render(
            &RenderInput::from_bytes(b"<img src=\"missing.png\">"),
            &dir_opts,
        )
        .unwrap_err();
    assert_eq!(missing_err.code, ErrorCode::UnsupportedFeature);
    assert!(
        engine
            .render(
                &RenderInput::from_bytes(b"<img src=\"missing.png\" alt=\"Fallback\">"),
                &RenderOptions {
                    mode: CompatibilityMode::BestEffort,
                    ..dir_opts.clone()
                },
            )
            .is_ok()
    );

    // 7. Path traversal and escaping symlink blocked by AuthorizedFileResolver::with_directory
    let traversal_err = engine
        .render(
            &RenderInput::from_bytes(
                format!(
                    r#"<img src="../{}/secret.png">"#,
                    outside_dir.file_name().unwrap().to_string_lossy()
                )
                .as_bytes(),
            ),
            &dir_opts,
        )
        .unwrap_err();
    assert_eq!(traversal_err.code, ErrorCode::ResourceDenied);

    #[cfg(unix)]
    {
        let link_path = dir.join("escape.png");
        std::os::unix::fs::symlink(&secret, &link_path).unwrap();
        let sym_err = engine
            .render(
                &RenderInput::from_bytes(b"<img src=\"escape.png\">"),
                &dir_opts,
            )
            .unwrap_err();
        assert_eq!(sym_err.code, ErrorCode::ResourceDenied);
    }

    // 8. HTTP URL denied under both DenyAllResolver and AuthorizedFileResolver
    assert_eq!(
        engine
            .render(
                &RenderInput::from_bytes(b"<img src=\"https://example.com/a.png\">"),
                &dir_opts,
            )
            .unwrap_err()
            .code,
        ErrorCode::ResourceDenied
    );
}

#[test]
fn image_pixel_data_variants_exercise_internal_types() {
    let png_rgb = make_png(
        2,
        2,
        png::ColorType::Rgb,
        &[1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12],
    );
    let mut total = 0;
    let decoded =
        render_core::assets::decode_image(&png_rgb, &RenderLimits::default(), &mut total).unwrap();
    assert_eq!(decoded.format, ImageFormat::Png);
    assert_eq!(decoded.color_space, ImageColorSpace::DeviceRgb);
    assert!(matches!(
        decoded.data,
        ImagePixelData::FlateRgb { alpha: None, .. }
    ));
    assert_eq!(total, 12);
}
