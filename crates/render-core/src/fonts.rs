//! Immutable pinned font catalog, family/weight/style selection, and glyph lookup.

use std::sync::Arc;

use ttf_parser::Face;

/// CSS font weight (100..=900).
#[derive(Debug, Clone, Copy, Eq, PartialEq, Ord, PartialOrd, Hash)]
pub struct FontWeight(pub u16);

impl FontWeight {
    pub const NORMAL: Self = Self(400);
    pub const BOLD: Self = Self(700);
}

impl Default for FontWeight {
    fn default() -> Self {
        Self::NORMAL
    }
}

/// CSS font style.
#[derive(Debug, Clone, Copy, Default, Eq, PartialEq, Ord, PartialOrd, Hash)]
pub enum FontStyle {
    #[default]
    Normal,
    Italic,
    Oblique,
}

/// Handle referencing a font face in a [`FontCatalog`].
#[derive(Debug, Clone, Copy, Eq, PartialEq, Ord, PartialOrd, Hash)]
pub struct FontId(pub usize);

/// Metadata and raw TrueType bytes for a pinned font face.
#[derive(Debug, Clone)]
pub struct FontFaceData {
    pub id: FontId,
    pub family: String,
    pub generic_family: Option<String>,
    pub weight: FontWeight,
    pub style: FontStyle,
    pub license: String,
    pub postscript_name: String,
    pub units_per_em: u16,
    pub ascender: i16,
    pub descender: i16,
    pub line_gap: i16,
    pub bbox: [i16; 4],
    pub italic_angle: i32,
    pub cap_height: i16,
    pub stem_v: i16,
    pub bytes: Arc<Vec<u8>>,
}

impl FontFaceData {
    pub fn ttf_face(&self) -> Option<Face<'_>> {
        Face::parse(&self.bytes, 0).ok()
    }

    pub fn rustybuzz_face(&self) -> Option<rustybuzz::Face<'_>> {
        rustybuzz::Face::from_slice(&self.bytes, 0)
    }

    pub fn has_glyph(&self, ch: char) -> bool {
        self.ttf_face()
            .and_then(|face| face.glyph_index(ch))
            .is_some_and(|gid| gid.0 != 0)
    }
}

/// Immutable catalog of pinned fonts reusable across rendering jobs.
#[derive(Debug, Clone)]
pub struct FontCatalog {
    faces: Arc<Vec<FontFaceData>>,
}

impl Default for FontCatalog {
    fn default() -> Self {
        Self::bundled()
    }
}

struct BundledFontSpec {
    bytes: &'static [u8],
    family: &'static str,
    generic: &'static str,
    weight: u16,
    style: FontStyle,
    license: &'static str,
}

const DEJAVU_LICENSE: &str = "Bitstream Vera / DejaVu";
const LIBERATION_LICENSE: &str = "SIL Open Font License 1.1";

const BUNDLED_FONTS: &[BundledFontSpec] = &[
    BundledFontSpec {
        bytes: include_bytes!("../../../assets/fonts/DejaVuSans.ttf"),
        family: "DejaVu Sans",
        generic: "sans-serif",
        weight: 400,
        style: FontStyle::Normal,
        license: DEJAVU_LICENSE,
    },
    BundledFontSpec {
        bytes: include_bytes!("../../../assets/fonts/DejaVuSans-Bold.ttf"),
        family: "DejaVu Sans",
        generic: "sans-serif",
        weight: 700,
        style: FontStyle::Normal,
        license: DEJAVU_LICENSE,
    },
    BundledFontSpec {
        bytes: include_bytes!("../../../assets/fonts/DejaVuSerif.ttf"),
        family: "DejaVu Serif",
        generic: "serif",
        weight: 400,
        style: FontStyle::Normal,
        license: DEJAVU_LICENSE,
    },
    BundledFontSpec {
        bytes: include_bytes!("../../../assets/fonts/DejaVuSerif-Bold.ttf"),
        family: "DejaVu Serif",
        generic: "serif",
        weight: 700,
        style: FontStyle::Normal,
        license: DEJAVU_LICENSE,
    },
    BundledFontSpec {
        bytes: include_bytes!("../../../assets/fonts/DejaVuSansMono.ttf"),
        family: "DejaVu Sans Mono",
        generic: "monospace",
        weight: 400,
        style: FontStyle::Normal,
        license: DEJAVU_LICENSE,
    },
    BundledFontSpec {
        bytes: include_bytes!("../../../assets/fonts/DejaVuSansMono-Bold.ttf"),
        family: "DejaVu Sans Mono",
        generic: "monospace",
        weight: 700,
        style: FontStyle::Normal,
        license: DEJAVU_LICENSE,
    },
    BundledFontSpec {
        bytes: include_bytes!("../../../assets/fonts/DejaVuSansMono-Oblique.ttf"),
        family: "DejaVu Sans Mono",
        generic: "monospace",
        weight: 400,
        style: FontStyle::Oblique,
        license: DEJAVU_LICENSE,
    },
    BundledFontSpec {
        bytes: include_bytes!("../../../assets/fonts/LiberationSans-Regular.ttf"),
        family: "Liberation Sans",
        generic: "sans-serif",
        weight: 400,
        style: FontStyle::Normal,
        license: LIBERATION_LICENSE,
    },
    BundledFontSpec {
        bytes: include_bytes!("../../../assets/fonts/LiberationSans-Bold.ttf"),
        family: "Liberation Sans",
        generic: "sans-serif",
        weight: 700,
        style: FontStyle::Normal,
        license: LIBERATION_LICENSE,
    },
    BundledFontSpec {
        bytes: include_bytes!("../../../assets/fonts/LiberationSans-Italic.ttf"),
        family: "Liberation Sans",
        generic: "sans-serif",
        weight: 400,
        style: FontStyle::Italic,
        license: LIBERATION_LICENSE,
    },
    BundledFontSpec {
        bytes: include_bytes!("../../../assets/fonts/LiberationSans-BoldItalic.ttf"),
        family: "Liberation Sans",
        generic: "sans-serif",
        weight: 700,
        style: FontStyle::Italic,
        license: LIBERATION_LICENSE,
    },
];

impl FontCatalog {
    /// Empty catalog, useful for negative tests (e.g., missing-glyph handling).
    pub fn empty() -> Self {
        Self {
            faces: Arc::new(Vec::new()),
        }
    }

    /// Loads the pinned open-license fonts bundled in `assets/fonts/`.
    pub fn bundled() -> Self {
        let mut faces = Vec::with_capacity(BUNDLED_FONTS.len());
        for spec in BUNDLED_FONTS {
            if let Ok(face) = build_face_data(
                FontId(faces.len()),
                spec.bytes.to_vec(),
                spec.family.to_string(),
                Some(spec.generic.to_string()),
                FontWeight(spec.weight),
                spec.style,
                spec.license.to_string(),
            ) {
                faces.push(face);
            }
        }
        Self {
            faces: Arc::new(faces),
        }
    }

    /// Creates a new catalog with an additional TrueType/OpenType font face.
    pub fn with_font_bytes(
        &self,
        bytes: Vec<u8>,
        family: impl Into<String>,
        generic_family: Option<String>,
        weight: FontWeight,
        style: FontStyle,
        license: impl Into<String>,
    ) -> Result<Self, String> {
        let mut next = (*self.faces).clone();
        let data = build_face_data(
            FontId(next.len()),
            bytes,
            family.into(),
            generic_family,
            weight,
            style,
            license.into(),
        )?;
        next.push(data);
        Ok(Self {
            faces: Arc::new(next),
        })
    }

    pub fn faces(&self) -> &[FontFaceData] {
        &self.faces
    }

    pub fn get(&self, id: FontId) -> Option<&FontFaceData> {
        self.faces.get(id.0)
    }

    /// Returns a deterministic ordered fallback chain of fonts matching requested
    /// families, style, and weight.
    pub fn fallback_chain(
        &self,
        families: &[String],
        weight: FontWeight,
        style: FontStyle,
    ) -> Vec<FontId> {
        let mut chain = Vec::new();
        for req in families {
            let norm_req = normalize_family_name(req);
            let mut matching: Vec<(u32, FontId)> = self
                .faces
                .iter()
                .filter(|face| {
                    normalize_family_name(&face.family) == norm_req
                        || face
                            .generic_family
                            .as_deref()
                            .is_some_and(|g| normalize_family_name(g) == norm_req)
                })
                .map(|face| {
                    let family_penalty = if normalize_family_name(&face.family) == norm_req {
                        0
                    } else {
                        10_000
                    };
                    let style_penalty = style_distance(style, face.style) * 1_000;
                    let weight_penalty = u32::from(weight.0.abs_diff(face.weight.0));
                    (
                        family_penalty + style_penalty + weight_penalty + face.id.0 as u32,
                        face.id,
                    )
                })
                .collect();
            matching.sort_by_key(|(score, id)| (*score, id.0));
            for (_, id) in matching {
                if !chain.contains(&id) {
                    chain.push(id);
                }
            }
        }
        // Append remaining catalog faces sorted by style/weight closeness as global fallback.
        let mut rest: Vec<(u32, FontId)> = self
            .faces
            .iter()
            .filter(|face| !chain.contains(&face.id))
            .map(|face| {
                let style_penalty = style_distance(style, face.style) * 1_000;
                let weight_penalty = u32::from(weight.0.abs_diff(face.weight.0));
                (style_penalty + weight_penalty + face.id.0 as u32, face.id)
            })
            .collect();
        rest.sort_by_key(|(score, id)| (*score, id.0));
        for (_, id) in rest {
            chain.push(id);
        }
        chain
    }

    /// Selects the primary font face for a style request.
    pub fn select_font(
        &self,
        families: &[String],
        weight: FontWeight,
        style: FontStyle,
    ) -> Option<FontId> {
        self.fallback_chain(families, weight, style)
            .into_iter()
            .next()
    }

    /// Finds the first font in `chain` that provides a non-`.notdef` glyph for `ch`.
    pub fn find_glyph_font(&self, ch: char, chain: &[FontId]) -> Option<FontId> {
        for &id in chain {
            if let Some(face) = self.get(id)
                && face.has_glyph(ch)
            {
                return Some(id);
            }
        }
        None
    }
}

fn normalize_family_name(name: &str) -> String {
    let trimmed = name.trim().trim_matches(|c| c == '\'' || c == '"');
    match trimmed.to_ascii_lowercase().as_str() {
        "helvetica" | "arial" => "liberation sans".to_string(),
        "times" | "times new roman" => "serif".to_string(),
        "courier" | "courier new" => "monospace".to_string(),
        other => other.to_string(),
    }
}

fn style_distance(wanted: FontStyle, actual: FontStyle) -> u32 {
    match (wanted, actual) {
        (a, b) if a == b => 0,
        (FontStyle::Italic, FontStyle::Oblique) | (FontStyle::Oblique, FontStyle::Italic) => 1,
        _ => 2,
    }
}

fn build_face_data(
    id: FontId,
    bytes: Vec<u8>,
    family: String,
    generic_family: Option<String>,
    weight: FontWeight,
    style: FontStyle,
    license: String,
) -> Result<FontFaceData, String> {
    let face = Face::parse(&bytes, 0).map_err(|e| format!("invalid font bytes: {e}"))?;
    let units_per_em = face.units_per_em();
    if units_per_em == 0 {
        return Err("font units_per_em is 0".to_string());
    }
    let scale = 1000.0 / f32::from(units_per_em);
    let bbox_rect = face.global_bounding_box();
    let bbox = [
        (f32::from(bbox_rect.x_min) * scale).round() as i16,
        (f32::from(bbox_rect.y_min) * scale).round() as i16,
        (f32::from(bbox_rect.x_max) * scale).round() as i16,
        (f32::from(bbox_rect.y_max) * scale).round() as i16,
    ];
    let ascender = (f32::from(face.ascender()) * scale).round() as i16;
    let descender = (f32::from(face.descender()) * scale).round() as i16;
    let line_gap = (f32::from(face.line_gap()) * scale).round() as i16;
    let cap_height = face
        .capital_height()
        .map(|h| (f32::from(h) * scale).round() as i16)
        .unwrap_or(ascender);
    let italic_angle = face.italic_angle().round() as i32;
    let postscript_name = face
        .names()
        .into_iter()
        .find(|n| n.name_id == ttf_parser::name_id::POST_SCRIPT_NAME)
        .and_then(|n| n.to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| family.replace(' ', "-"));
    let stem_v = if weight.0 >= 700 { 140 } else { 80 };
    Ok(FontFaceData {
        id,
        family,
        generic_family,
        weight,
        style,
        license,
        postscript_name,
        units_per_em,
        ascender,
        descender,
        line_gap,
        bbox,
        italic_angle,
        cap_height,
        stem_v,
        bytes: Arc::new(bytes),
    })
}
