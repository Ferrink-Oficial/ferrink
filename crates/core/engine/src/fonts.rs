//! Immutable pinned font catalog, family/weight/style selection, and glyph lookup.

use std::fmt;
use std::sync::Arc;

use skrifa::Font;
use skrifa::raw::types::NameId;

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
#[derive(Clone)]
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
    font: Font,
}

impl PartialEq for FontFaceData {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
            && self.family == other.family
            && self.generic_family == other.generic_family
            && self.weight == other.weight
            && self.style == other.style
            && self.postscript_name == other.postscript_name
            && self.bytes == other.bytes
    }
}

impl fmt::Debug for FontFaceData {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FontFaceData")
            .field("id", &self.id)
            .field("family", &self.family)
            .field("weight", &self.weight)
            .field("style", &self.style)
            .field("postscript_name", &self.postscript_name)
            .finish_non_exhaustive()
    }
}

impl FontFaceData {
    pub fn with_descriptor(&self, family: String, weight: FontWeight, style: FontStyle) -> Self {
        let mut cloned = self.clone();
        cloned.family = family;
        cloned.weight = weight;
        cloned.style = style;
        cloned
    }

    pub fn skrifa_font(&self) -> &Font {
        &self.font
    }

    pub fn has_glyph(&self, ch: char) -> bool {
        self.font
            .charmap()
            .map_unicode(ch)
            .is_some_and(|gid| gid.to_u32() != 0)
    }

    pub fn glyph_hor_advance(&self, gid: u16) -> f32 {
        self.font
            .glyph_metrics()
            .h_advance(skrifa::GlyphId::from(gid))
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
        bytes: include_bytes!("../../../../assets/fonts/DejaVuSans.ttf"),
        family: "DejaVu Sans",
        generic: "sans-serif",
        weight: 400,
        style: FontStyle::Normal,
        license: DEJAVU_LICENSE,
    },
    BundledFontSpec {
        bytes: include_bytes!("../../../../assets/fonts/DejaVuSans-Bold.ttf"),
        family: "DejaVu Sans",
        generic: "sans-serif",
        weight: 700,
        style: FontStyle::Normal,
        license: DEJAVU_LICENSE,
    },
    BundledFontSpec {
        bytes: include_bytes!("../../../../assets/fonts/DejaVuSerif.ttf"),
        family: "DejaVu Serif",
        generic: "serif",
        weight: 400,
        style: FontStyle::Normal,
        license: DEJAVU_LICENSE,
    },
    BundledFontSpec {
        bytes: include_bytes!("../../../../assets/fonts/DejaVuSerif-Bold.ttf"),
        family: "DejaVu Serif",
        generic: "serif",
        weight: 700,
        style: FontStyle::Normal,
        license: DEJAVU_LICENSE,
    },
    BundledFontSpec {
        bytes: include_bytes!("../../../../assets/fonts/DejaVuSansMono.ttf"),
        family: "DejaVu Sans Mono",
        generic: "monospace",
        weight: 400,
        style: FontStyle::Normal,
        license: DEJAVU_LICENSE,
    },
    BundledFontSpec {
        bytes: include_bytes!("../../../../assets/fonts/DejaVuSansMono-Bold.ttf"),
        family: "DejaVu Sans Mono",
        generic: "monospace",
        weight: 700,
        style: FontStyle::Normal,
        license: DEJAVU_LICENSE,
    },
    BundledFontSpec {
        bytes: include_bytes!("../../../../assets/fonts/DejaVuSansMono-Oblique.ttf"),
        family: "DejaVu Sans Mono",
        generic: "monospace",
        weight: 400,
        style: FontStyle::Oblique,
        license: DEJAVU_LICENSE,
    },
    BundledFontSpec {
        bytes: include_bytes!("../../../../assets/fonts/LiberationSans-Regular.ttf"),
        family: "Liberation Sans",
        generic: "sans-serif",
        weight: 400,
        style: FontStyle::Normal,
        license: LIBERATION_LICENSE,
    },
    BundledFontSpec {
        bytes: include_bytes!("../../../../assets/fonts/LiberationSans-Bold.ttf"),
        family: "Liberation Sans",
        generic: "sans-serif",
        weight: 700,
        style: FontStyle::Normal,
        license: LIBERATION_LICENSE,
    },
    BundledFontSpec {
        bytes: include_bytes!("../../../../assets/fonts/LiberationSans-Italic.ttf"),
        family: "Liberation Sans",
        generic: "sans-serif",
        weight: 400,
        style: FontStyle::Italic,
        license: LIBERATION_LICENSE,
    },
    BundledFontSpec {
        bytes: include_bytes!("../../../../assets/fonts/LiberationSans-BoldItalic.ttf"),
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

    /// Parses and validates a TrueType/OpenType font face from bytes.
    pub fn parse_face_bytes(
        bytes: Vec<u8>,
        family: impl Into<String>,
        generic_family: Option<String>,
        weight: FontWeight,
        style: FontStyle,
        license: impl Into<String>,
    ) -> Result<FontFaceData, String> {
        build_face_data(
            FontId(0),
            bytes,
            family.into(),
            generic_family,
            weight,
            style,
            license.into(),
        )
    }

    /// Creates a new catalog extending `self` with validated custom font faces
    /// (for example from `@font-face`), assigning deterministic sequential [`FontId`]s.
    pub fn with_extra_faces(&self, extra: Vec<FontFaceData>) -> Self {
        if extra.is_empty() {
            return self.clone();
        }
        let mut next = (*self.faces).clone();
        for mut face in extra {
            face.id = FontId(next.len());
            next.push(face);
        }
        Self {
            faces: Arc::new(next),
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

    /// Returns `true` when `requested` asks for italic/oblique styling but `font_id`
    /// is an upright (`Normal`) face that requires synthetic oblique slanting.
    pub fn needs_synthetic_oblique(&self, font_id: FontId, requested: FontStyle) -> bool {
        matches!(requested, FontStyle::Italic | FontStyle::Oblique)
            && self
                .get(font_id)
                .is_some_and(|face| face.style == FontStyle::Normal)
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
    let bytes_arc = Arc::new(bytes);
    let blob_src: Arc<dyn AsRef<[u8]> + Send + Sync> = bytes_arc.clone();
    let font = Font::new(blob_src, 0).ok_or_else(|| "invalid font bytes".to_string())?;
    let metrics = font.metrics();
    let units_per_em = metrics.units_per_em;
    if units_per_em == 0 {
        return Err("font units_per_em is 0".to_string());
    }
    let scale = 1000.0 / f32::from(units_per_em);
    let bbox = [
        (metrics.bounds.x_min.to_f32() * scale).round() as i16,
        (metrics.bounds.y_min.to_f32() * scale).round() as i16,
        (metrics.bounds.x_max.to_f32() * scale).round() as i16,
        (metrics.bounds.y_max.to_f32() * scale).round() as i16,
    ];
    let h_line = font.metrics().h_line();
    let ascender = h_line
        .map(|l| (l.ascender.to_f32() * scale).round() as i16)
        .unwrap_or(800);
    let descender = h_line
        .map(|l| (l.descender.to_f32() * scale).round() as i16)
        .unwrap_or(-200);
    let line_gap = h_line
        .map(|l| (l.line_gap.to_f32() * scale).round() as i16)
        .unwrap_or(0);
    let cap_height = metrics
        .cap_height
        .map(|h| (h.to_f32() * scale).round() as i16)
        .unwrap_or(ascender);
    let italic_angle = font
        .style_metrics()
        .italic_angle
        .map(|a| a.to_f32().round() as i32)
        .unwrap_or(0);
    let postscript_name = font
        .names()
        .get(NameId::POSTSCRIPT_NAME)
        .and_then(|n| n.english_or_first())
        .map(|s| s.name().to_string())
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
        bytes: bytes_arc,
        font,
    })
}
