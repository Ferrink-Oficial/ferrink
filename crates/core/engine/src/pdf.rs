//! Stage 7: Deterministic PDF 1.7 serialization with embedded TrueType fonts,
//! `/FlateDecode` streams, `/ToUnicode` CMaps, metadata escaping, and exact xref offsets.

mod ua;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::io::Write as _;
use std::sync::Arc;

use flate2::Compression;
use flate2::write::ZlibEncoder;

use crate::Pdf;
use crate::assets::{ContentHash, DecodedImage, ImageColorSpace, ImagePixelData};
use crate::diagnostics::{ErrorCode, PipelineStage, RenderError};
use crate::draw::{DisplayList, DrawOp};
use crate::fonts::{FontCatalog, FontFaceData, FontId};
use crate::fragment::LinkTarget;
use crate::options::{PdfTimestamp, RenderLimits, XmlRelationship};
use crate::svg::{
    GradientStop, LineCap, LineJoin, PathSegment, Transform2D, VectorPaint, VectorStroke,
};

struct UsedFontInfo {
    pdf_name: String,
    used_gids: BTreeMap<u16, String>,
}

/// Serializes a [`DisplayList`] into a structurally valid, deterministic PDF 1.7 binary.
pub fn serialize_pdf(
    display_list: &DisplayList,
    fonts: &FontCatalog,
    clock: PdfTimestamp,
    limits: &RenderLimits,
    deterministic: bool,
) -> Result<Pdf, RenderError> {
    serialize_pdf_with_options(
        display_list,
        fonts,
        clock,
        limits,
        deterministic,
        None,
        None,
    )
}

pub(crate) fn serialize_pdf_with_options(
    display_list: &DisplayList,
    fonts: &FontCatalog,
    clock: PdfTimestamp,
    limits: &RenderLimits,
    deterministic: bool,
    options: Option<&crate::RenderOptions>,
    source: Option<&crate::semantics::SemanticNode>,
) -> Result<Pdf, RenderError> {
    let attachment = options.and_then(|o| o.xml_attachment.as_ref());
    let pdfa3b_rgb_icc = options.and_then(|o| o.pdfa3b_rgb_icc.as_deref());
    let identify = options.is_some_and(|o| o.pdfa3b_identification);
    if identify && pdfa3b_rgb_icc.is_none() {
        return Err(RenderError::new(
            ErrorCode::InvalidInput,
            PipelineStage::Serialization,
            "PDF/A identification requires RGB ICC",
            vec![],
        ));
    }
    let flags = if identify { " /F 4" } else { "" };
    let print = options.map(|o| o.page.print).unwrap_or_default();
    if !print.bleed_pt.is_finite() || !(0.0..=144.0).contains(&print.bleed_pt) {
        return Err(RenderError::new(
            ErrorCode::InvalidInput,
            PipelineStage::Serialization,
            "print bleed must be finite and between 0 and 144 points",
            Vec::new(),
        ));
    }
    if let Some(a) = attachment {
        if a.filename.len() > 255
            || !a.filename.ends_with(".xml")
            || a.filename.len() <= 4
            || !a
                .filename
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
            || a.bytes.is_empty()
        {
            return Err(RenderError::new(
                ErrorCode::InvalidInput,
                PipelineStage::Serialization,
                "invalid XML attachment filename or empty content",
                Vec::new(),
            ));
        }
        if a.bytes.len() > limits.max_resource_bytes || a.bytes.len() > limits.max_pdf_bytes {
            return Err(RenderError::new(
                ErrorCode::LimitExceeded,
                PipelineStage::Serialization,
                "XML attachment exceeds configured byte limit",
                Vec::new(),
            ));
        }
    }
    if let Some(icc) = pdfa3b_rgb_icc {
        if icc.len() > limits.max_resource_bytes || icc.len() > limits.max_pdf_bytes {
            return Err(RenderError::new(
                ErrorCode::LimitExceeded,
                PipelineStage::Serialization,
                "ICC profile exceeds configured byte limit",
                Vec::new(),
            ));
        }
        if identify && !valid_icc_directory(icc)
            || icc.len() < 128
            || &icc[16..20] != b"RGB "
            || &icc[36..40] != b"acsp"
            || u32::from_be_bytes(icc[0..4].try_into().unwrap()) as usize != icc.len()
        {
            return Err(RenderError::new(
                ErrorCode::InvalidInput,
                PipelineStage::Serialization,
                "invalid RGB ICC profile header",
                Vec::new(),
            ));
        }
    }
    let mut used_fonts: BTreeMap<FontId, UsedFontInfo> = BTreeMap::new();
    let mut used_images: BTreeMap<ContentHash, (String, Arc<DecodedImage>)> = BTreeMap::new();
    let mut used_ext_gstates: BTreeMap<(u16, u16), String> = BTreeMap::new();
    for page in &display_list.pages {
        for op in &page.ops {
            match op {
                DrawOp::TextRun {
                    font_id, glyphs, ..
                } => {
                    let entry = used_fonts.entry(*font_id).or_insert_with(|| UsedFontInfo {
                        pdf_name: String::new(),
                        used_gids: BTreeMap::new(),
                    });
                    for g in glyphs {
                        entry
                            .used_gids
                            .entry(g.glyph_id)
                            .or_insert_with(|| g.unicode.clone());
                    }
                }
                DrawOp::Image { image, .. } => {
                    used_images
                        .entry(image.hash)
                        .or_insert_with(|| (String::new(), image.clone()));
                }
                DrawOp::SetExtGState {
                    fill_alpha,
                    stroke_alpha,
                } => {
                    let key = ext_gstate_key(*fill_alpha, *stroke_alpha);
                    used_ext_gstates.entry(key).or_default();
                }
                _ => {}
            }
        }
    }

    // Assign PDF resource names in canonical sorted BTreeMap key order rather than encounter order.
    for (idx, info) in used_fonts.values_mut().enumerate() {
        info.pdf_name = format!("F{idx}");
    }
    for (idx, (pdf_name, _)) in used_images.values_mut().enumerate() {
        *pdf_name = format!("Im{idx}");
    }
    for (idx, pdf_name) in used_ext_gstates.values_mut().enumerate() {
        *pdf_name = format!("GS{idx}");
    }

    // Object numbering:
    // 1: Catalog
    // 2: Pages
    // 3: Info
    // 4..: Font objects (5 objects per used font)
    // Next..: Page + Content stream pairs (2 objects per page)
    let mut objects: Vec<Vec<u8>> = Vec::new();
    // Placeholders for Catalog (1), Pages (2), Info (3)
    objects.push(Vec::new());
    objects.push(Vec::new());
    objects.push(Vec::new());

    let mut font_obj_ids: BTreeMap<FontId, (usize, String)> = BTreeMap::new();
    let mut font_gid_maps: BTreeMap<FontId, BTreeMap<u16, u16>> = BTreeMap::new();
    for (font_id, info) in &used_fonts {
        let face = fonts.get(*font_id).ok_or_else(|| {
            RenderError::new(
                ErrorCode::InvalidPdf,
                PipelineStage::Serialization,
                format!("referenced font id {} missing from catalog", font_id.0),
                Vec::new(),
            )
        })?;
        let type0_id = objects.len() + 1;
        let cid_id = type0_id + 1;
        let desc_id = type0_id + 2;
        let stream_id = type0_id + 3;
        let tounicode_id = type0_id + 4;

        let base_ps_name = sanitize_pdf_name(&face.postscript_name);
        let subset_fonts = deterministic || options.is_none_or(|o| o.subset_fonts);
        let (ps_name, font_bytes, gid_map) = if subset_fonts {
            let gid_set: BTreeSet<u16> = info.used_gids.keys().copied().collect();
            if let Some(subset) = crate::font_subset::subset_truetype_deterministic(face, &gid_set)
            {
                (
                    format!("{}+{base_ps_name}", subset.subset_tag),
                    subset.bytes,
                    Some(subset.gid_map),
                )
            } else {
                (base_ps_name, face.bytes.as_ref().clone(), None)
            }
        } else {
            (base_ps_name, face.bytes.as_ref().clone(), None)
        };

        let (tounicode_stream, w_array) = if let Some(ref map) = gid_map {
            let remapped_gids: BTreeMap<u16, String> = info
                .used_gids
                .iter()
                .filter_map(|(&old_gid, text)| {
                    map.get(&old_gid).map(|&new_gid| (new_gid, text.clone()))
                })
                .collect();
            let w_pairs: Vec<(u16, u16)> = info
                .used_gids
                .keys()
                .filter_map(|&old_gid| map.get(&old_gid).map(|&new_gid| (new_gid, old_gid)))
                .collect();
            (
                build_tounicode_stream(&remapped_gids),
                build_widths_array_mapped(face, &w_pairs),
            )
        } else {
            (
                build_tounicode_stream(&info.used_gids),
                build_widths_array(face, &info.used_gids),
            )
        };
        let compressed_font = deflate_bytes(&font_bytes)?;

        objects.push(
            format!(
                "<< /Type /Font /Subtype /Type0 /BaseFont /{ps_name} /Encoding /Identity-H /DescendantFonts [{cid_id} 0 R] /ToUnicode {tounicode_id} 0 R >>"
            )
            .into_bytes(),
        );
        objects.push(
            format!(
                "<< /Type /Font /Subtype /CIDFontType2 /BaseFont /{ps_name} /CIDSystemInfo << /Registry (Adobe) /Ordering (Identity) /Supplement 0 >> /FontDescriptor {desc_id} 0 R /CIDToGIDMap /Identity /DW 1000 /W [{w_array}] >>"
            )
            .into_bytes(),
        );
        objects.push(
            format!(
                "<< /Type /FontDescriptor /FontName /{ps_name} /Flags 32 /FontBBox [{} {} {} {}] /ItalicAngle {} /Ascent {} /Descent {} /CapHeight {} /StemV {} /FontFile2 {stream_id} 0 R >>",
                face.bbox[0],
                face.bbox[1],
                face.bbox[2],
                face.bbox[3],
                face.italic_angle,
                face.ascender,
                face.descender,
                face.cap_height,
                face.stem_v,
            )
            .into_bytes(),
        );
        objects.push(build_stream_object(
            &compressed_font,
            &[
                ("/Filter", "/FlateDecode".to_string()),
                ("/Length1", font_bytes.len().to_string()),
            ],
        ));
        objects.push(build_stream_object(&tounicode_stream, &[]));

        if let Some(map) = gid_map {
            font_gid_maps.insert(*font_id, map);
        }
        font_obj_ids.insert(*font_id, (type0_id, info.pdf_name.clone()));
    }

    let mut image_obj_ids: BTreeMap<ContentHash, (usize, String)> = BTreeMap::new();
    for (hash, (pdf_name, image)) in &used_images {
        let cs = match image.color_space {
            ImageColorSpace::DeviceRgb => "/DeviceRGB",
            ImageColorSpace::DeviceGray => "/DeviceGray",
        };
        let (filter, data_bytes, smask_id) = match &image.data {
            ImagePixelData::JpegPassthrough(raw) => ("/DCTDecode", raw.as_ref().clone(), None),
            ImagePixelData::FlateRgb { pixels, alpha }
            | ImagePixelData::FlateGray { pixels, alpha } => {
                let smask = if let Some(alpha_plane) = alpha {
                    let compressed_alpha = deflate_bytes(alpha_plane)?;
                    let id = objects.len() + 1;
                    objects.push(build_stream_object(
                        &compressed_alpha,
                        &[
                            ("/Type", "/XObject".to_string()),
                            ("/Subtype", "/Image".to_string()),
                            ("/Width", image.width_px.to_string()),
                            ("/Height", image.height_px.to_string()),
                            ("/ColorSpace", "/DeviceGray".to_string()),
                            ("/BitsPerComponent", "8".to_string()),
                            ("/Filter", "/FlateDecode".to_string()),
                        ],
                    ));
                    Some(id)
                } else {
                    None
                };
                ("/FlateDecode", deflate_bytes(pixels)?, smask)
            }
        };

        let img_id = objects.len() + 1;
        let mut entries = vec![
            ("/Type", "/XObject".to_string()),
            ("/Subtype", "/Image".to_string()),
            ("/Width", image.width_px.to_string()),
            ("/Height", image.height_px.to_string()),
            ("/ColorSpace", cs.to_string()),
            ("/BitsPerComponent", "8".to_string()),
            ("/Filter", filter.to_string()),
        ];
        if let Some(mask_id) = smask_id {
            entries.push(("/SMask", format!("{mask_id} 0 R")));
        }
        objects.push(build_stream_object(&data_bytes, &entries));
        image_obj_ids.insert(*hash, (img_id, pdf_name.clone()));
    }

    let mut ext_gstate_obj_ids: BTreeMap<(u16, u16), (usize, String)> = BTreeMap::new();
    for (&key, pdf_name) in &used_ext_gstates {
        let gs_id = objects.len() + 1;
        let ca = f32::from(key.0) / 1000.0;
        let big_ca = f32::from(key.1) / 1000.0;
        objects.push(
            format!(
                "<< /Type /ExtGState /ca {} /CA {} >>",
                fmt_f32(ca),
                fmt_f32(big_ca)
            )
            .into_bytes(),
        );
        ext_gstate_obj_ids.insert(key, (gs_id, pdf_name.clone()));
    }

    // Pre-allocate object IDs for all Page dictionaries so link annotations,
    // named destinations, and outlines can reference target pages cleanly.
    let mut page_obj_ids = Vec::with_capacity(display_list.pages.len());
    for _ in &display_list.pages {
        let page_id = objects.len() + 1;
        objects.push(Vec::new());
        page_obj_ids.push(page_id);
    }

    // Candidate annotations are reserved before tagging so OBJR references and
    // ParentTree entries can point to their final object IDs.
    let mut tagged_annotation_ids = Vec::new();
    if source.is_some() {
        for page in &display_list.pages {
            let mut ids = Vec::new();
            for _ in &page.links {
                ids.push(objects.len() + 1);
                objects.push(Vec::new());
            }
            tagged_annotation_ids.push(ids);
        }
    }
    let tag_info = if let Some(source) = source {
        Some(ua::build(
            source,
            display_list,
            fonts,
            &page_obj_ids,
            &tagged_annotation_ids,
            &mut objects,
        )?)
    } else {
        None
    };
    let tags = tag_info.as_ref().map_or("", |info| info.catalog.as_str());
    let dest_lookup: BTreeMap<&str, (usize, f32)> = display_list
        .destinations
        .iter()
        .filter_map(|d| {
            page_obj_ids
                .get(d.page_index)
                .map(|&pid| (d.id.as_str(), (pid, d.y_pt)))
        })
        .collect();

    for (page_idx, page) in display_list.pages.iter().enumerate() {
        let page_id = page_obj_ids[page_idx];
        let struct_parent = if source.is_some() {
            format!(" /StructParents {page_idx} /Tabs /S")
        } else {
            String::new()
        };
        let mut page_shadings: Vec<(String, usize)> = Vec::new();
        let mut op_shading_names: Vec<Option<String>> = vec![None; page.ops.len()];
        for (op_idx, op) in page.ops.iter().enumerate() {
            if let DrawOp::DrawPath {
                fill:
                    Some(
                        paint @ (VectorPaint::LinearGradient { .. }
                        | VectorPaint::RadialGradient { .. }),
                    ),
                ..
            } = op
                && let Some(sh_id) = build_shading_object(paint, &mut objects)
            {
                let sh_name = format!("Sh{}", page_shadings.len());
                page_shadings.push((sh_name.clone(), sh_id));
                op_shading_names[op_idx] = Some(sh_name);
            }
        }

        let mut annot_ids = Vec::new();
        for (link_idx, link) in page.links.iter().enumerate() {
            let action_or_dest = match &link.target {
                LinkTarget::Uri(uri) => {
                    format!(
                        "/A << /Type /Action /S /URI /URI {} >>",
                        format_pdf_byte_string(uri)
                    )
                }
                LinkTarget::Internal(id) => {
                    let Some(&(target_page_id, target_y)) = dest_lookup.get(id.as_str()) else {
                        continue;
                    };
                    format!(
                        "/Dest [{target_page_id} 0 R /XYZ null {} null]",
                        fmt_f32(target_y)
                    )
                }
            };
            let annotation = if let Some(info) = &tag_info {
                let binding = &info.annotations[page_idx][link_idx];
                format!(
                    " /F 4 /P {page_id} 0 R /StructParent {} /Contents {}",
                    binding.parent_key,
                    format_pdf_text_string(&binding.label)
                )
            } else {
                flags.to_string()
            };
            let bytes = format!(
                "<< /Type /Annot /Subtype /Link{annotation} /Rect [{} {} {} {}] /Border [0 0 0] {action_or_dest} >>",
                fmt_f32(link.x1_pt), fmt_f32(link.y1_pt), fmt_f32(link.x2_pt), fmt_f32(link.y2_pt),
            ).into_bytes();
            let annot_id = if source.is_some() {
                let id = tagged_annotation_ids[page_idx][link_idx];
                objects[id - 1] = bytes;
                id
            } else {
                let id = objects.len() + 1;
                objects.push(bytes);
                id
            };
            annot_ids.push(annot_id);
        }

        let content_id = objects.len() + 1;
        let mut raw_content = build_page_content(
            page,
            fonts,
            &font_obj_ids,
            &font_gid_maps,
            &image_obj_ids,
            &ext_gstate_obj_ids,
            &op_shading_names,
            source.is_some(),
        );
        if print.crop_marks {
            // Each line ends 6 pt beyond the bleed edge; marks are 12 pt long.
            let near = print.bleed_pt + 6.0;
            let far = near + 12.0;
            let w = page.width_pt;
            let h = page.height_pt;
            raw_content.splice(0..0, b"q\n".iter().copied());
            let mut marks = String::from("\nQ\nq 0 G 0.25 w\n");
            for y in [0.0, h] {
                let _ = writeln!(
                    marks,
                    "{} {} m {} {} l S",
                    fmt_f32(-far),
                    fmt_f32(y),
                    fmt_f32(-near),
                    fmt_f32(y)
                );
                let _ = writeln!(
                    marks,
                    "{} {} m {} {} l S",
                    fmt_f32(w + near),
                    fmt_f32(y),
                    fmt_f32(w + far),
                    fmt_f32(y)
                );
            }
            for x in [0.0, w] {
                let _ = writeln!(
                    marks,
                    "{} {} m {} {} l S",
                    fmt_f32(x),
                    fmt_f32(-far),
                    fmt_f32(x),
                    fmt_f32(-near)
                );
                let _ = writeln!(
                    marks,
                    "{} {} m {} {} l S",
                    fmt_f32(x),
                    fmt_f32(h + near),
                    fmt_f32(x),
                    fmt_f32(h + far)
                );
            }
            marks.push_str("Q\n");
            raw_content.extend_from_slice(marks.as_bytes());
        }
        let compressed_content = deflate_bytes(&raw_content)?;
        objects.push(build_stream_object(
            &compressed_content,
            &[("/Filter", "/FlateDecode".to_string())],
        ));

        let mut page_fonts = BTreeSet::new();
        let mut page_images = BTreeSet::new();
        let mut page_gs = BTreeSet::new();
        for op in &page.ops {
            match op {
                DrawOp::TextRun { font_id, .. } => {
                    page_fonts.insert(*font_id);
                }
                DrawOp::Image { image, .. } => {
                    page_images.insert(image.hash);
                }
                DrawOp::SetExtGState {
                    fill_alpha,
                    stroke_alpha,
                } => {
                    page_gs.insert(ext_gstate_key(*fill_alpha, *stroke_alpha));
                }
                _ => {}
            }
        }
        let mut font_res = String::new();
        for fid in page_fonts {
            if let Some((obj_id, pdf_name)) = font_obj_ids.get(&fid) {
                let _ = write!(font_res, "/{pdf_name} {obj_id} 0 R ");
            }
        }
        let mut xobject_res = String::new();
        for hash in page_images {
            if let Some((obj_id, pdf_name)) = image_obj_ids.get(&hash) {
                let _ = write!(xobject_res, "/{pdf_name} {obj_id} 0 R ");
            }
        }
        let xobject_entry = if xobject_res.is_empty() {
            String::new()
        } else {
            format!(" /XObject << {xobject_res}>>")
        };
        let mut gs_res = String::new();
        for key in page_gs {
            if let Some((obj_id, pdf_name)) = ext_gstate_obj_ids.get(&key) {
                let _ = write!(gs_res, "/{pdf_name} {obj_id} 0 R ");
            }
        }
        let gs_entry = if gs_res.is_empty() {
            String::new()
        } else {
            format!(" /ExtGState << {gs_res}>>")
        };
        let mut sh_res = String::new();
        for (sh_name, sh_id) in &page_shadings {
            let _ = write!(sh_res, "/{sh_name} {sh_id} 0 R ");
        }
        let sh_entry = if sh_res.is_empty() {
            String::new()
        } else {
            format!(" /Shading << {sh_res}>>")
        };
        let annots_entry = if annot_ids.is_empty() {
            String::new()
        } else {
            let refs = annot_ids
                .iter()
                .map(|id| format!("{id} 0 R"))
                .collect::<Vec<_>>()
                .join(" ");
            format!(" /Annots [{refs}]")
        };

        let bleed = print.bleed_pt;
        let extra = bleed + if print.crop_marks { 18.125 } else { 0.0 };
        let boxes = if extra > 0.0 {
            format!(
                " /TrimBox [0 0 {} {}] /BleedBox [{} {} {} {}]",
                fmt_f32(page.width_pt),
                fmt_f32(page.height_pt),
                fmt_f32(-bleed),
                fmt_f32(-bleed),
                fmt_f32(page.width_pt + bleed),
                fmt_f32(page.height_pt + bleed)
            )
        } else {
            String::new()
        };
        let page_dict = format!(
            "<< /Type /Page{struct_parent} /Parent 2 0 R /MediaBox [{} {} {} {}]{boxes} /Resources << /Font << {font_res}>>{xobject_entry}{gs_entry}{sh_entry} >>{annots_entry} /Contents {content_id} 0 R >>",
            fmt_f32(-extra),
            fmt_f32(-extra),
            fmt_f32(page.width_pt + extra),
            fmt_f32(page.height_pt + extra),
        );
        objects[page_id - 1] = page_dict.into_bytes();
    }

    // A single Names dictionary may contain both destinations and embedded files.
    let mut name_entries = Vec::new();
    if !dest_lookup.is_empty() {
        let mut pairs = Vec::with_capacity(dest_lookup.len());
        for (id, (pid, y_pt)) in &dest_lookup {
            pairs.push(format!(
                "{} [{pid} 0 R /XYZ null {} null]",
                format_pdf_text_string(id),
                fmt_f32(*y_pt)
            ));
        }
        let dests_id = objects.len() + 1;
        objects.push(format!("<< /Names [{}] >>", pairs.join(" ")).into_bytes());
        name_entries.push(format!("/Dests {dests_id} 0 R"));
    }
    let mut af_entry = String::new();
    if let Some(a) = attachment {
        let stream_id = objects.len() + 1;
        let mut stream = format!("<< /Type /EmbeddedFile /Subtype /application#2Fxml /Length {} /Params << /Size {} >> >>\nstream\n", a.bytes.len(), a.bytes.len()).into_bytes();
        stream.extend_from_slice(&a.bytes);
        stream.extend_from_slice(b"\nendstream");
        objects.push(stream);
        let filespec_id = objects.len() + 1;
        let name = format_pdf_text_string(&a.filename);
        let relationship = match a.relationship {
            XmlRelationship::Source => "Source",
            XmlRelationship::Data => "Data",
            XmlRelationship::Alternative => "Alternative",
            XmlRelationship::Supplement => "Supplement",
        };
        objects.push(format!("<< /Type /Filespec /F {name} /UF {name} /AFRelationship /{relationship} /EF << /F {stream_id} 0 R /UF {stream_id} 0 R >> >>").into_bytes());
        let tree_id = objects.len() + 1;
        objects.push(format!("<< /Names [{name} {filespec_id} 0 R] >>").into_bytes());
        name_entries.push(format!("/EmbeddedFiles {tree_id} 0 R"));
        af_entry = format!(" /AF [{filespec_id} 0 R]");
    }
    let names_obj_id = if name_entries.is_empty() {
        None
    } else {
        let id = objects.len() + 1;
        objects.push(format!("<< {} >>", name_entries.join(" ")).into_bytes());
        Some(id)
    };

    // Build hierarchical /Outlines tree when headings and bookmarks are enabled.
    let outlines_obj_id = if display_list.generate_bookmarks {
        build_outlines_tree(&display_list.bookmarks, &page_obj_ids, &mut objects)
    } else {
        None
    };

    let mut archival_entries = String::new();
    if let Some(icc) = pdfa3b_rgb_icc {
        let icc_id = objects.len() + 1;
        let mut stream = format!("<< /N 3 /Length {} >>\nstream\n", icc.len()).into_bytes();
        stream.extend_from_slice(icc);
        stream.extend_from_slice(b"\nendstream");
        objects.push(stream);
        let intent_id = objects.len() + 1;
        objects.push(format!("<< /Type /OutputIntent /S /GTS_PDFA1 /OutputConditionIdentifier (Custom RGB) /DestOutputProfile {icc_id} 0 R >>").into_bytes());
        let xmp = archival_xmp(display_list, clock, deterministic, identify)?;
        let metadata_id = objects.len() + 1;
        let mut metadata = format!(
            "<< /Type /Metadata /Subtype /XML /Length {} >>\nstream\n",
            xmp.len()
        )
        .into_bytes();
        metadata.extend_from_slice(xmp.as_bytes());
        metadata.extend_from_slice(b"\nendstream");
        objects.push(metadata);
        archival_entries = format!(" /Metadata {metadata_id} 0 R /OutputIntents [{intent_id} 0 R]");
    }

    // Populate Catalog (obj 1), Pages (obj 2), Info (obj 3)
    let lang_entry = display_list
        .lang
        .as_deref()
        .map(|l| format!(" /Lang {}", format_pdf_text_string(l)))
        .unwrap_or_default();
    let names_entry = names_obj_id
        .map(|id| format!(" /Names {id} 0 R"))
        .unwrap_or_default();
    let outlines_entry = outlines_obj_id
        .map(|id| format!(" /Outlines {id} 0 R /PageMode /UseOutlines"))
        .unwrap_or_default();
    // Literal prefixes preserve CSS alphabetic numbering (which differs from PDF's
    // alphabetic numbering after Z), zero and leading-zero values exactly.
    let labels_entry = display_list
        .page_labels
        .as_ref()
        .filter(|labels| labels.len() == display_list.pages.len() && !labels.is_empty())
        .map(|labels| {
            let entries = labels
                .iter()
                .enumerate()
                .map(|(idx, label)| format!("{idx} << /P {} >>", format_pdf_text_string(label)))
                .collect::<Vec<_>>()
                .join(" ");
            format!(" /PageLabels << /Nums [{entries}] >>")
        })
        .unwrap_or_default();
    objects[0] = format!(
        "<< /Type /Catalog /Pages 2 0 R{lang_entry}{names_entry}{outlines_entry}{af_entry}{archival_entries}{tags}{labels_entry} >>"
    )
    .into_bytes();

    let kids = page_obj_ids
        .iter()
        .map(|id| format!("{id} 0 R"))
        .collect::<Vec<_>>()
        .join(" ");
    objects[1] = format!(
        "<< /Type /Pages /Count {} /Kids [{kids}] >>",
        page_obj_ids.len()
    )
    .into_bytes();

    let mut info_dict = if deterministic {
        format!(
            "<< /Producer {} /Creator {}",
            format_pdf_text_string("Ferrink"),
            format_pdf_text_string("Ferrink"),
        )
    } else {
        let date_str = clock.format_pdf_date();
        format!(
            "<< /Producer {} /Creator {} /CreationDate ({date_str}) /ModDate ({date_str})",
            format_pdf_text_string("Ferrink (render-core)"),
            format_pdf_text_string(&display_list.creator),
        )
    };
    if let Some(title) = &display_list.title {
        let _ = write!(info_dict, " /Title {}", format_pdf_text_string(title));
    }
    if let Some(author) = &display_list.author {
        let _ = write!(info_dict, " /Author {}", format_pdf_text_string(author));
    }
    if let Some(subject) = &display_list.subject {
        let _ = write!(info_dict, " /Subject {}", format_pdf_text_string(subject));
    }
    if !display_list.keywords.is_empty() {
        let kw = display_list.keywords.join(", ");
        let _ = write!(info_dict, " /Keywords {}", format_pdf_text_string(&kw));
    }
    info_dict.push_str(" >>");
    objects[2] = info_dict.into_bytes();

    // Serialize PDF bytes
    let mut pdf = b"%PDF-1.7\n%\xE2\xE3\xCF\xD3\n".to_vec();
    let mut offsets = Vec::with_capacity(objects.len());
    for (idx, obj) in objects.iter().enumerate() {
        offsets.push(pdf.len());
        pdf.extend_from_slice(format!("{} 0 obj\n", idx + 1).as_bytes());
        pdf.extend_from_slice(obj);
        pdf.extend_from_slice(b"\nendobj\n");
        if pdf.len() > limits.max_pdf_bytes {
            return Err(RenderError::new(
                ErrorCode::LimitExceeded,
                PipelineStage::Serialization,
                format!(
                    "serialized PDF exceeds max_pdf_bytes ({})",
                    limits.max_pdf_bytes
                ),
                Vec::new(),
            ));
        }
    }

    let doc_id_hex = if deterministic {
        let digest = crate::assets::sha256(&pdf);
        digest.to_string()[..32].to_string()
    } else {
        deterministic_doc_id(&pdf)
    };
    let xref_offset = pdf.len();
    pdf.extend_from_slice(
        format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1).as_bytes(),
    );
    for offset in offsets {
        pdf.extend_from_slice(format!("{offset:010} 00000 n \n").as_bytes());
    }
    pdf.extend_from_slice(
        format!(
            "trailer\n<< /Size {} /Root 1 0 R /Info 3 0 R /ID [<{doc_id_hex}> <{doc_id_hex}>] >>\nstartxref\n{xref_offset}\n%%EOF\n",
            objects.len() + 1
        )
        .as_bytes(),
    );

    if pdf.len() > limits.max_pdf_bytes {
        return Err(RenderError::new(
            ErrorCode::LimitExceeded,
            PipelineStage::Serialization,
            format!(
                "serialized PDF ({} bytes) exceeds max_pdf_bytes ({})",
                pdf.len(),
                limits.max_pdf_bytes
            ),
            Vec::new(),
        ));
    }

    Pdf::from_bytes(pdf).map_err(|e| {
        RenderError::new(
            ErrorCode::InvalidPdf,
            PipelineStage::Serialization,
            e.to_string(),
            Vec::new(),
        )
    })
}

fn ext_gstate_key(fill_alpha: f32, stroke_alpha: f32) -> (u16, u16) {
    (
        (fill_alpha.clamp(0.0, 1.0) * 1000.0).round() as u16,
        (stroke_alpha.clamp(0.0, 1.0) * 1000.0).round() as u16,
    )
}

fn build_gradient_function(stops: &[GradientStop], objects: &mut Vec<Vec<u8>>) -> Option<usize> {
    if stops.is_empty() {
        return None;
    }
    let blend = |s: &GradientStop| -> (f32, f32, f32) {
        let a = s.opacity.clamp(0.0, 1.0);
        (
            s.color.r * a + (1.0 - a),
            s.color.g * a + (1.0 - a),
            s.color.b * a + (1.0 - a),
        )
    };
    let mut norm: Vec<(f32, (f32, f32, f32))> = stops
        .iter()
        .map(|s| (s.offset.clamp(0.0, 1.0), blend(s)))
        .collect();
    if norm[0].0 > 0.0 {
        norm.insert(0, (0.0, norm[0].1));
    }
    if norm.last().unwrap().0 < 1.0 {
        let c = norm.last().unwrap().1;
        norm.push((1.0, c));
    }
    // Deduplicate consecutive identical offsets keeping small strict increments for PDF Type 3 Bounds.
    let mut clean: Vec<(f32, (f32, f32, f32))> = Vec::with_capacity(norm.len());
    for (off, col) in norm {
        if let Some(prev) = clean.last()
            && (off - prev.0).abs() < 1e-5
        {
            if clean.len() == 1 {
                continue;
            }
            let adjusted = (prev.0 + 1e-4).min(1.0);
            if adjusted > prev.0 {
                clean.push((adjusted, col));
            }
        } else {
            clean.push((off, col));
        }
    }
    if clean.len() < 2 {
        let c = clean[0].1;
        clean = vec![(0.0, c), (1.0, c)];
    }

    if clean.len() == 2 {
        let (r0, g0, b0) = clean[0].1;
        let (r1, g1, b1) = clean[1].1;
        let fn_id = objects.len() + 1;
        objects.push(
            format!(
                "<< /FunctionType 2 /Domain [0 1] /C0 [{} {} {}] /C1 [{} {} {}] /N 1 >>",
                fmt_f32(r0),
                fmt_f32(g0),
                fmt_f32(b0),
                fmt_f32(r1),
                fmt_f32(g1),
                fmt_f32(b1),
            )
            .into_bytes(),
        );
        return Some(fn_id);
    }

    let mut sub_ids = Vec::with_capacity(clean.len() - 1);
    for pair in clean.windows(2) {
        let (r0, g0, b0) = pair[0].1;
        let (r1, g1, b1) = pair[1].1;
        let id = objects.len() + 1;
        objects.push(
            format!(
                "<< /FunctionType 2 /Domain [0 1] /C0 [{} {} {}] /C1 [{} {} {}] /N 1 >>",
                fmt_f32(r0),
                fmt_f32(g0),
                fmt_f32(b0),
                fmt_f32(r1),
                fmt_f32(g1),
                fmt_f32(b1),
            )
            .into_bytes(),
        );
        sub_ids.push(id);
    }
    let funcs_str = sub_ids
        .iter()
        .map(|id| format!("{id} 0 R"))
        .collect::<Vec<_>>()
        .join(" ");
    let bounds_str = clean[1..clean.len() - 1]
        .iter()
        .map(|(off, _)| fmt_f32(*off))
        .collect::<Vec<_>>()
        .join(" ");
    let encode_str = vec!["0 1"; sub_ids.len()].join(" ");
    let stitch_id = objects.len() + 1;
    objects.push(
        format!(
            "<< /FunctionType 3 /Domain [0 1] /Functions [{funcs_str}] /Bounds [{bounds_str}] /Encode [{encode_str}] >>"
        )
        .into_bytes(),
    );
    Some(stitch_id)
}

fn build_shading_object(paint: &VectorPaint, objects: &mut Vec<Vec<u8>>) -> Option<usize> {
    match paint {
        VectorPaint::Solid(_) => None,
        VectorPaint::LinearGradient {
            x1,
            y1,
            x2,
            y2,
            stops,
            ..
        } => {
            let fn_id = build_gradient_function(stops, objects)?;
            let sh_id = objects.len() + 1;
            objects.push(
                format!(
                    "<< /ShadingType 2 /ColorSpace /DeviceRGB /Coords [{} {} {} {}] /Function {fn_id} 0 R /Extend [true true] >>",
                    fmt_f32(*x1),
                    fmt_f32(*y1),
                    fmt_f32(*x2),
                    fmt_f32(*y2),
                )
                .into_bytes(),
            );
            Some(sh_id)
        }
        VectorPaint::RadialGradient {
            cx,
            cy,
            r,
            fx,
            fy,
            stops,
            ..
        } => {
            let fn_id = build_gradient_function(stops, objects)?;
            let sh_id = objects.len() + 1;
            objects.push(
                format!(
                    "<< /ShadingType 3 /ColorSpace /DeviceRGB /Coords [{} {} 0 {} {} {}] /Function {fn_id} 0 R /Extend [true true] >>",
                    fmt_f32(*fx),
                    fmt_f32(*fy),
                    fmt_f32(*cx),
                    fmt_f32(*cy),
                    fmt_f32(*r),
                )
                .into_bytes(),
            );
            Some(sh_id)
        }
    }
}

fn write_path_segments(out: &mut String, segments: &[PathSegment]) {
    for seg in segments {
        match *seg {
            PathSegment::MoveTo(x, y) => {
                let _ = writeln!(out, "{} {} m", fmt_f32(x), fmt_f32(y));
            }
            PathSegment::LineTo(x, y) => {
                let _ = writeln!(out, "{} {} l", fmt_f32(x), fmt_f32(y));
            }
            PathSegment::CurveTo(x1, y1, x2, y2, x, y) => {
                let _ = writeln!(
                    out,
                    "{} {} {} {} {} {} c",
                    fmt_f32(x1),
                    fmt_f32(y1),
                    fmt_f32(x2),
                    fmt_f32(y2),
                    fmt_f32(x),
                    fmt_f32(y),
                );
            }
            PathSegment::Close => {
                out.push_str("h\n");
            }
        }
    }
}

fn write_stroke_style(out: &mut String, stroke: &VectorStroke) {
    let cap = match stroke.line_cap {
        LineCap::Butt => 0,
        LineCap::Round => 1,
        LineCap::Square => 2,
    };
    let join = match stroke.line_join {
        LineJoin::Miter => 0,
        LineJoin::Round => 1,
        LineJoin::Bevel => 2,
    };
    let _ = writeln!(
        out,
        "{} {} {} RG {} w {cap} J {join} j {} M",
        fmt_f32(stroke.color.r),
        fmt_f32(stroke.color.g),
        fmt_f32(stroke.color.b),
        fmt_f32(stroke.width_pt),
        fmt_f32(stroke.miter_limit),
    );
    if !stroke.dash_array.is_empty() {
        let dashes = stroke
            .dash_array
            .iter()
            .map(|d| fmt_f32(*d))
            .collect::<Vec<_>>()
            .join(" ");
        let _ = writeln!(out, "[{dashes}] {} d", fmt_f32(stroke.dash_offset));
    }
}

fn gradient_matrix(paint: &VectorPaint) -> Option<Transform2D> {
    let (object_bbox, transform, bbox) = match *paint {
        VectorPaint::Solid(_) => return None,
        VectorPaint::LinearGradient {
            object_bbox,
            transform,
            bbox,
            ..
        }
        | VectorPaint::RadialGradient {
            object_bbox,
            transform,
            bbox,
            ..
        } => (object_bbox, transform, bbox),
    };
    if object_bbox {
        if bbox[2].abs() < 1e-6 || bbox[3].abs() < 1e-6 {
            return None;
        }
        let bbox_m = Transform2D([bbox[2], 0.0, 0.0, bbox[3], bbox[0], bbox[1]]);
        Some(bbox_m.concat(transform))
    } else {
        Some(transform)
    }
}

#[allow(clippy::too_many_arguments)]
fn build_page_content(
    page: &crate::draw::PageDisplayList,
    fonts: &FontCatalog,
    font_obj_ids: &BTreeMap<FontId, (usize, String)>,
    font_gid_maps: &BTreeMap<FontId, BTreeMap<u16, u16>>,
    image_obj_ids: &BTreeMap<ContentHash, (usize, String)>,
    ext_gstate_obj_ids: &BTreeMap<(u16, u16), (usize, String)>,
    op_shading_names: &[Option<String>],
    tagged: bool,
) -> Vec<u8> {
    let mut out = String::new();
    let mut current_fill_color: Option<(f32, f32, f32)> = None;

    let mut mcid = 0usize;
    for (op_idx, op) in page.ops.iter().enumerate() {
        match op {
            DrawOp::SaveState => {
                out.push_str("q\n");
                current_fill_color = None;
            }
            DrawOp::RestoreState => {
                out.push_str("Q\n");
                current_fill_color = None;
            }
            DrawOp::ConcatMatrix(m) => {
                let _ = writeln!(
                    out,
                    "{} {} {} {} {} {} cm",
                    fmt_f32(m[0]),
                    fmt_f32(m[1]),
                    fmt_f32(m[2]),
                    fmt_f32(m[3]),
                    fmt_f32(m[4]),
                    fmt_f32(m[5]),
                );
            }
            DrawOp::SetExtGState {
                fill_alpha,
                stroke_alpha,
            } => {
                let key = ext_gstate_key(*fill_alpha, *stroke_alpha);
                if let Some((_, gs_name)) = ext_gstate_obj_ids.get(&key) {
                    let _ = writeln!(out, "/{gs_name} gs");
                }
            }
            DrawOp::ClipPath { segments, even_odd } => {
                write_path_segments(&mut out, segments);
                out.push_str(if *even_odd { "W* n\n" } else { "W n\n" });
            }
            DrawOp::DrawPath {
                segments,
                fill,
                stroke,
                even_odd,
            } => {
                current_fill_color = None;
                match (fill, stroke) {
                    (Some(VectorPaint::Solid(c)), Some(st)) => {
                        let _ = writeln!(
                            out,
                            "q {} {} {} rg",
                            fmt_f32(c.r),
                            fmt_f32(c.g),
                            fmt_f32(c.b)
                        );
                        write_stroke_style(&mut out, st);
                        write_path_segments(&mut out, segments);
                        out.push_str(if *even_odd { "B*\nQ\n" } else { "B\nQ\n" });
                    }
                    (Some(VectorPaint::Solid(c)), None) => {
                        let _ =
                            writeln!(out, "{} {} {} rg", fmt_f32(c.r), fmt_f32(c.g), fmt_f32(c.b));
                        write_path_segments(&mut out, segments);
                        out.push_str(if *even_odd { "f*\n" } else { "f\n" });
                    }
                    (Some(grad), maybe_st) => {
                        if let Some(sh_name) =
                            op_shading_names.get(op_idx).and_then(|s| s.as_deref())
                            && let Some(gm) = gradient_matrix(grad)
                            && gm.det().abs() > 1e-9
                        {
                            out.push_str("q\n");
                            write_path_segments(&mut out, segments);
                            out.push_str(if *even_odd { "W* n\n" } else { "W n\n" });
                            if gm != Transform2D::IDENTITY {
                                let _ = writeln!(
                                    out,
                                    "{} {} {} {} {} {} cm",
                                    fmt_f32(gm.0[0]),
                                    fmt_f32(gm.0[1]),
                                    fmt_f32(gm.0[2]),
                                    fmt_f32(gm.0[3]),
                                    fmt_f32(gm.0[4]),
                                    fmt_f32(gm.0[5]),
                                );
                            }
                            let _ = writeln!(out, "/{sh_name} sh\nQ");
                        }
                        if let Some(st) = maybe_st {
                            out.push_str("q\n");
                            write_stroke_style(&mut out, st);
                            write_path_segments(&mut out, segments);
                            out.push_str("S\nQ\n");
                        }
                    }
                    (None, Some(st)) => {
                        out.push_str("q\n");
                        write_stroke_style(&mut out, st);
                        write_path_segments(&mut out, segments);
                        out.push_str("S\nQ\n");
                    }
                    (None, None) => {}
                }
            }
            DrawOp::FillRect {
                x_pt,
                y_pt,
                width_pt,
                height_pt,
                color,
            } => {
                let rgb = (color.r, color.g, color.b);
                if current_fill_color != Some(rgb) {
                    let _ = writeln!(
                        out,
                        "{} {} {} rg",
                        fmt_f32(color.r),
                        fmt_f32(color.g),
                        fmt_f32(color.b)
                    );
                    current_fill_color = Some(rgb);
                }
                let _ = writeln!(
                    out,
                    "{} {} {} {} re f",
                    fmt_f32(*x_pt),
                    fmt_f32(*y_pt),
                    fmt_f32(*width_pt),
                    fmt_f32(*height_pt),
                );
            }
            DrawOp::StrokeLine {
                x1_pt,
                y1_pt,
                x2_pt,
                y2_pt,
                width_pt,
                color,
            } => {
                if tagged {
                    out.push_str("/Artifact BMC\n");
                }
                let _ = writeln!(
                    out,
                    "q {} {} {} RG {} w {} {} m {} {} l S Q",
                    fmt_f32(color.r),
                    fmt_f32(color.g),
                    fmt_f32(color.b),
                    fmt_f32(*width_pt),
                    fmt_f32(*x1_pt),
                    fmt_f32(*y1_pt),
                    fmt_f32(*x2_pt),
                    fmt_f32(*y2_pt),
                );
                if tagged {
                    out.push_str("EMC\n");
                }
            }
            DrawOp::Image {
                x_pt,
                y_pt,
                width_pt,
                height_pt,
                image,
            } => {
                if let Some((_, pdf_img_name)) = image_obj_ids.get(&image.hash) {
                    let _ = writeln!(
                        out,
                        "q {} 0 0 {} {} {} cm /{pdf_img_name} Do Q",
                        fmt_f32(*width_pt),
                        fmt_f32(*height_pt),
                        fmt_f32(*x_pt),
                        fmt_f32(*y_pt),
                    );
                }
            }
            DrawOp::TextRun {
                x_pt,
                baseline_y_pt,
                font_id,
                font_size_pt,
                color,
                glyphs,
                y_flip,
                synthetic_oblique,
                margin_artifact,
            } => {
                if glyphs.is_empty() {
                    continue;
                }
                let Some((_, pdf_font_name)) = font_obj_ids.get(font_id) else {
                    continue;
                };
                if tagged {
                    if let Some(kind) = margin_artifact {
                        let subtype = match kind {
                            crate::fragment::MarginArtifact::Header => "Header",
                            crate::fragment::MarginArtifact::Footer => "Footer",
                        };
                        let _ = writeln!(
                            out,
                            "/Artifact << /Type /Pagination /Subtype /{subtype} >> BDC"
                        );
                    } else {
                        let _ = writeln!(out, "/Span << /MCID {mcid} >> BDC");
                        mcid += 1;
                    }
                }
                let face = fonts.get(*font_id);
                let units_per_em = face.map(|f| f.units_per_em).unwrap_or(1000);

                let rgb = (color.r, color.g, color.b);
                if current_fill_color != Some(rgb) {
                    let _ = writeln!(
                        out,
                        "{} {} {} rg",
                        fmt_f32(color.r),
                        fmt_f32(color.g),
                        fmt_f32(color.b)
                    );
                    current_fill_color = Some(rgb);
                }

                let y_scale = if *y_flip { -1 } else { 1 };
                let skew = if *synthetic_oblique {
                    if *y_flip { "-0.2126" } else { "0.2126" }
                } else {
                    "0"
                };
                let _ = writeln!(
                    out,
                    "BT /{pdf_font_name} {} Tf 1 0 {skew} {y_scale} {} {} Tm",
                    fmt_f32(*font_size_pt),
                    fmt_f32(*x_pt),
                    fmt_f32(*baseline_y_pt),
                );

                let gid_map = font_gid_maps.get(font_id);
                let has_y_offsets = glyphs.iter().any(|g| g.y_offset_pt.abs() > 1e-3);
                if !has_y_offsets {
                    let mut tj = String::from("[");
                    for g in glyphs {
                        let nominal_pt = face
                            .map(|f| {
                                f.glyph_hor_advance(g.glyph_id) * *font_size_pt
                                    / f32::from(units_per_em)
                            })
                            .unwrap_or(g.x_advance_pt);
                        let pre_1000 = (-g.x_offset_pt / *font_size_pt * 1000.0).round() as i32;
                        if pre_1000 != 0 {
                            let _ = write!(tj, "{pre_1000} ");
                        }
                        let emitted_gid = gid_map
                            .and_then(|m| m.get(&g.glyph_id).copied())
                            .unwrap_or(g.glyph_id);
                        let _ = write!(tj, "<{:04X}>", emitted_gid);
                        let post_1000 = ((nominal_pt + g.x_offset_pt - g.x_advance_pt)
                            / *font_size_pt
                            * 1000.0)
                            .round() as i32;
                        if post_1000 != 0 {
                            let _ = write!(tj, " {post_1000}");
                        }
                    }
                    tj.push_str("] TJ\n");
                    out.push_str(&tj);
                } else {
                    // Keep the text matrix on the shared line baseline and use PDF Text Rise (`Ts`)
                    // plus `TJ` horizontal adjustments so Poppler, pypdf, and PDFium extract text
                    // in exact logical order without fake line breaks.
                    let mut current_rise = 0.0f32;
                    let mut tj = String::from("[");
                    for g in glyphs {
                        let nominal_pt = face
                            .map(|f| {
                                f.glyph_hor_advance(g.glyph_id) * *font_size_pt
                                    / f32::from(units_per_em)
                            })
                            .unwrap_or(g.x_advance_pt);
                        if (g.y_offset_pt - current_rise).abs() > 1e-3 {
                            if tj.len() > 1 {
                                tj.push_str("] TJ\n");
                                out.push_str(&tj);
                                tj.clear();
                                tj.push('[');
                            }
                            let _ = writeln!(out, "{} Ts", fmt_f32(g.y_offset_pt));
                            current_rise = g.y_offset_pt;
                        }
                        let pre_1000 = (-g.x_offset_pt / *font_size_pt * 1000.0).round() as i32;
                        if pre_1000 != 0 {
                            let _ = write!(tj, "{pre_1000} ");
                        }
                        let emitted_gid = gid_map
                            .and_then(|m| m.get(&g.glyph_id).copied())
                            .unwrap_or(g.glyph_id);
                        let _ = write!(tj, "<{:04X}>", emitted_gid);
                        let post_1000 = ((nominal_pt + g.x_offset_pt - g.x_advance_pt)
                            / *font_size_pt
                            * 1000.0)
                            .round() as i32;
                        if post_1000 != 0 {
                            let _ = write!(tj, " {post_1000}");
                        }
                    }
                    if tj.len() > 1 {
                        tj.push_str("] TJ\n");
                        out.push_str(&tj);
                    }
                    if current_rise.abs() > 1e-3 {
                        out.push_str("0 Ts\n");
                    }
                }
                out.push_str("ET\n");
                if tagged {
                    out.push_str("EMC\n");
                }
            }
        }
    }

    out.into_bytes()
}

fn build_widths_array(face: &FontFaceData, used_gids: &BTreeMap<u16, String>) -> String {
    let scale = 1000.0 / f32::from(face.units_per_em);
    let mut parts = Vec::new();
    for &gid in used_gids.keys() {
        let adv = face.glyph_hor_advance(gid);
        let w = (adv * scale).round() as i32;
        parts.push(format!("{gid} [{w}]"));
    }
    parts.join(" ")
}

fn build_widths_array_mapped(face: &FontFaceData, mapped_pairs: &[(u16, u16)]) -> String {
    let scale = 1000.0 / f32::from(face.units_per_em);
    let mut sorted = mapped_pairs.to_vec();
    sorted.sort_by_key(|&(new_gid, _)| new_gid);
    let mut parts = Vec::new();
    for (new_gid, old_gid) in sorted {
        let adv = face.glyph_hor_advance(old_gid);
        let w = (adv * scale).round() as i32;
        parts.push(format!("{new_gid} [{w}]"));
    }
    parts.join(" ")
}

fn build_tounicode_stream(used_gids: &BTreeMap<u16, String>) -> Vec<u8> {
    let entries: Vec<(u16, String)> = used_gids
        .iter()
        .filter(|(_, text)| !text.is_empty())
        .map(|(&gid, text)| (gid, encode_utf16be_hex(text)))
        .collect();

    let mut cmap = String::from(
        "/CIDInit /ProcSet findresource begin\n\
         12 dict begin\n\
         begincmap\n\
         /CIDSystemInfo << /Registry (Adobe) /Ordering (UCS) /Supplement 0 >> def\n\
         /CMapName /Adobe-Identity-UCS def\n\
         /CMapType 2 def\n\
         1 begincodespacerange\n\
         <0000> <FFFF>\n\
         endcodespacerange\n",
    );

    for chunk in entries.chunks(100) {
        let _ = writeln!(cmap, "{} beginbfchar", chunk.len());
        for (gid, hex) in chunk {
            let _ = writeln!(cmap, "<{gid:04X}> <{hex}>");
        }
        cmap.push_str("endbfchar\n");
    }

    cmap.push_str(
        "endcmap\n\
         CMapName currentdict /CMap defineresource pop\n\
         end\n\
         end\n",
    );
    cmap.into_bytes()
}

fn encode_utf16be_hex(text: &str) -> String {
    let mut hex = String::new();
    for unit in text.encode_utf16() {
        let _ = write!(hex, "{unit:04X}");
    }
    hex
}

fn format_pdf_byte_string(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    out.push('(');
    for b in text.bytes() {
        match b {
            b'(' | b')' | b'\\' => {
                out.push('\\');
                out.push(b as char);
            }
            0x20..=0x7E => out.push(b as char),
            other => {
                let _ = write!(out, "\\{other:03o}");
            }
        }
    }
    out.push(')');
    out
}

fn format_pdf_text_string(text: &str) -> String {
    if text.bytes().all(|b| (0x20..=0x7E).contains(&b)) {
        let mut out = String::with_capacity(text.len() + 2);
        out.push('(');
        for ch in text.chars() {
            if matches!(ch, '(' | ')' | '\\') {
                out.push('\\');
            }
            out.push(ch);
        }
        out.push(')');
        out
    } else {
        let mut hex = String::from("<FEFF");
        for unit in text.encode_utf16() {
            let _ = write!(hex, "{unit:04X}");
        }
        hex.push('>');
        hex
    }
}

fn sanitize_pdf_name(name: &str) -> String {
    let mut out = String::new();
    for ch in name.chars() {
        if ch.is_ascii_alphanumeric() || matches!(ch, '-' | '+' | '_' | '.') {
            out.push(ch);
        }
    }
    if out.is_empty() {
        "EmbeddedFont".to_string()
    } else {
        out
    }
}

fn build_stream_object(data: &[u8], extra_entries: &[(&str, String)]) -> Vec<u8> {
    let mut dict = format!("<< /Length {}", data.len());
    for (k, v) in extra_entries {
        let _ = write!(dict, " {k} {v}");
    }
    dict.push_str(" >>\nstream\n");
    let mut out = dict.into_bytes();
    out.extend_from_slice(data);
    out.extend_from_slice(b"\nendstream");
    out
}

fn deflate_bytes(data: &[u8]) -> Result<Vec<u8>, RenderError> {
    let mut encoder = ZlibEncoder::new(Vec::new(), Compression::default());
    encoder.write_all(data).map_err(|e| {
        RenderError::new(
            ErrorCode::InvalidPdf,
            PipelineStage::Serialization,
            format!("compression error: {e}"),
            Vec::new(),
        )
    })?;
    encoder.finish().map_err(|e| {
        RenderError::new(
            ErrorCode::InvalidPdf,
            PipelineStage::Serialization,
            format!("compression finish error: {e}"),
            Vec::new(),
        )
    })
}

fn deterministic_doc_id(bytes: &[u8]) -> String {
    let mut h1: u64 = 0xcbf29ce484222325;
    let mut h2: u64 = 0xaf63bd4c8601b7df;
    for &b in bytes {
        h1 ^= u64::from(b);
        h1 = h1.wrapping_mul(0x100000001b3);
        h2 ^= u64::from(b).wrapping_add(0x9e);
        h2 = h2.wrapping_mul(0x100000001b3);
    }
    format!("{h1:016x}{h2:016x}")
}

fn build_outlines_tree(
    bookmarks: &[crate::draw::PdfBookmark],
    page_obj_ids: &[usize],
    objects: &mut Vec<Vec<u8>>,
) -> Option<usize> {
    if bookmarks.is_empty() {
        return None;
    }

    struct OutlineNode {
        level: u8,
        title: String,
        page_obj_id: usize,
        y_pt: f32,
        parent: usize,
        children: Vec<usize>,
        prev: Option<usize>,
        next: Option<usize>,
        descendant_count: usize,
    }

    let mut nodes = vec![OutlineNode {
        level: 0,
        title: String::new(),
        page_obj_id: 0,
        y_pt: 0.0,
        parent: 0,
        children: Vec::new(),
        prev: None,
        next: None,
        descendant_count: 0,
    }];

    let mut stack: Vec<usize> = vec![0];
    for bm in bookmarks {
        let Some(&page_obj_id) = page_obj_ids.get(bm.page_index) else {
            continue;
        };
        let level = bm.level.max(1);
        while stack.len() > 1 && nodes[*stack.last().unwrap()].level >= level {
            stack.pop();
        }
        let parent = *stack.last().unwrap();
        let node_idx = nodes.len();
        let prev = nodes[parent].children.last().copied();
        if let Some(p_idx) = prev {
            nodes[p_idx].next = Some(node_idx);
        }
        nodes[parent].children.push(node_idx);
        nodes.push(OutlineNode {
            level,
            title: bm.title.clone(),
            page_obj_id,
            y_pt: bm.y_pt,
            parent,
            children: Vec::new(),
            prev,
            next: None,
            descendant_count: 0,
        });
        stack.push(node_idx);
    }

    if nodes[0].children.is_empty() {
        return None;
    }

    // Bottom-up descendant counts for `/Count`.
    for idx in (0..nodes.len()).rev() {
        let count: usize = nodes[idx]
            .children
            .iter()
            .map(|&c| 1 + nodes[c].descendant_count)
            .sum();
        nodes[idx].descendant_count = count;
    }

    let base_id = objects.len() + 1;
    let obj_id = |idx: usize| base_id + idx;

    let root = &nodes[0];
    let root_dict = format!(
        "<< /Type /Outlines /First {} 0 R /Last {} 0 R /Count {} >>",
        obj_id(*root.children.first().unwrap()),
        obj_id(*root.children.last().unwrap()),
        root.descendant_count
    );
    objects.push(root_dict.into_bytes());

    for node in nodes.iter().skip(1) {
        let mut dict = format!(
            "<< /Title {} /Parent {} 0 R /Dest [{} 0 R /XYZ null {} null]",
            format_pdf_text_string(&node.title),
            obj_id(node.parent),
            node.page_obj_id,
            fmt_f32(node.y_pt),
        );
        if let Some(prev) = node.prev {
            let _ = write!(dict, " /Prev {} 0 R", obj_id(prev));
        }
        if let Some(next) = node.next {
            let _ = write!(dict, " /Next {} 0 R", obj_id(next));
        }
        if !node.children.is_empty() {
            let _ = write!(
                dict,
                " /First {} 0 R /Last {} 0 R /Count {}",
                obj_id(*node.children.first().unwrap()),
                obj_id(*node.children.last().unwrap()),
                node.descendant_count
            );
        }
        dict.push_str(" >>");
        objects.push(dict.into_bytes());
    }

    Some(obj_id(0))
}

fn fmt_f32(v: f32) -> String {
    let s = format!("{v:.3}");
    let trimmed = s.trim_end_matches('0').trim_end_matches('.');
    if trimmed == "-0" || trimmed.is_empty() {
        "0".to_string()
    } else {
        trimmed.to_string()
    }
}

fn archival_xmp(
    doc: &DisplayList,
    clock: PdfTimestamp,
    deterministic: bool,
    identify: bool,
) -> Result<String, RenderError> {
    if !identify {
        return Ok(r#"<?xpacket begin="" id="W5M0MpCehiHzreSzNTczkc9d"?>
<x:xmpmeta xmlns:x="adobe:ns:meta/"><rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#"><rdf:Description rdf:about="" xmlns:xmp="http://ns.adobe.com/xap/1.0/"><xmp:CreatorTool>Ferrink</xmp:CreatorTool></rdf:Description></rdf:RDF></x:xmpmeta>
<?xpacket end="w"?>"#.to_owned());
    }
    fn escape(s: &str) -> Result<String, RenderError> {
        if s.chars().any(|c| {
            matches!(c, '\u{fffe}' | '\u{ffff}') || (c < ' ' && !matches!(c, '\n' | '\r' | '\t'))
        }) {
            return Err(RenderError::new(
                ErrorCode::InvalidInput,
                PipelineStage::Serialization,
                "metadata contains an invalid XML character",
                vec![],
            ));
        }
        Ok(s.replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
            .replace('\r', "&#13;"))
    }
    let mut xml = String::from(
        r#"<?xpacket begin="" id="W5M0MpCehiHzreSzNTczkc9d"?>
<x:xmpmeta xmlns:x="adobe:ns:meta/"><rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#"><rdf:Description rdf:about="" xmlns:xmp="http://ns.adobe.com/xap/1.0/" xmlns:pdf="http://ns.adobe.com/pdf/1.3/" xmlns:dc="http://purl.org/dc/elements/1.1/">"#,
    );
    let (producer, creator) = if deterministic {
        ("Ferrink", "Ferrink")
    } else {
        ("Ferrink (render-core)", doc.creator.as_str())
    };
    let _ = write!(
        xml,
        "<pdf:Producer>{producer}</pdf:Producer><xmp:CreatorTool>{}</xmp:CreatorTool><dc:format>application/pdf</dc:format>",
        escape(creator)?
    );
    if !deterministic {
        let date = format!(
            "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}Z",
            clock.year, clock.month, clock.day, clock.hour, clock.minute, clock.second
        );
        let _ = write!(
            xml,
            "<xmp:CreateDate>{date}</xmp:CreateDate><xmp:ModifyDate>{date}</xmp:ModifyDate>"
        );
    }
    for (key, value) in [("title", &doc.title), ("description", &doc.subject)] {
        if let Some(text) = value {
            let _ = write!(
                xml,
                r#"<dc:{key}><rdf:Alt><rdf:li xml:lang="x-default">{}</rdf:li></rdf:Alt></dc:{key}>"#,
                escape(text)?
            );
        }
    }
    if let Some(author) = &doc.author {
        let _ = write!(
            xml,
            "<dc:creator><rdf:Seq><rdf:li>{}</rdf:li></rdf:Seq></dc:creator>",
            escape(author)?
        );
    }
    if !doc.keywords.is_empty() {
        let _ = write!(
            xml,
            "<pdf:Keywords>{}</pdf:Keywords>",
            escape(&doc.keywords.join(", "))?
        );
    }
    xml.push_str("</rdf:Description>");
    if identify {
        xml.push_str(r#"<rdf:Description rdf:about="" xmlns:pdfaid="http://www.aiim.org/pdfa/ns/id/"><pdfaid:part>3</pdfaid:part><pdfaid:conformance>B</pdfaid:conformance></rdf:Description>"#);
    }
    xml.push_str(r#"</rdf:RDF></x:xmpmeta><?xpacket end="w"?>"#);
    Ok(xml)
}

// Check the directory bounds before writing identification. Color semantics
// still require an independent ICC validator.
fn valid_icc_directory(data: &[u8]) -> bool {
    if data.len() < 132 || !matches!(data[8], 2 | 4) {
        return false;
    }
    let word = |b: &[u8]| u32::from_be_bytes(b.try_into().unwrap()) as usize;
    let count = word(&data[128..132]);
    if count == 0 || count > (data.len() - 132) / 12 {
        return false;
    }
    let end = 132 + count * 12;
    data[132..end].chunks_exact(12).all(|tag| {
        let offset = word(&tag[4..8]);
        let size = word(&tag[8..12]);
        offset >= end
            && offset.is_multiple_of(4)
            && size >= 8
            && size <= data.len().saturating_sub(offset)
    })
}
