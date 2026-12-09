//! Bounded vector SVG parser, path/transform geometry, gradients, clipping, and text shaping.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::f32::consts::PI;

use crate::diagnostics::{ErrorCode, PipelineStage, RenderError};
use crate::fonts::{FontCatalog, FontStyle, FontWeight};
use crate::layout::ShapedGlyph;
use crate::options::RenderLimits;
use crate::parse::{DomNode, DomNodeKind};
use crate::styles::{Color, ComputedStyle};

/// 2D affine transformation matrix `[a, b, c, d, e, f]`:
/// `x' = a*x + c*y + e`, `y' = b*x + d*y + f`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Transform2D(pub [f32; 6]);

impl Default for Transform2D {
    fn default() -> Self {
        Self::IDENTITY
    }
}

impl Transform2D {
    pub const IDENTITY: Self = Self([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);

    pub fn translate(tx: f32, ty: f32) -> Self {
        Self([1.0, 0.0, 0.0, 1.0, tx, ty])
    }

    pub fn scale(sx: f32, sy: f32) -> Self {
        Self([sx, 0.0, 0.0, sy, 0.0, 0.0])
    }

    pub fn rotate(deg: f32) -> Self {
        let rad = deg * PI / 180.0;
        let (s, c) = rad.sin_cos();
        Self([c, s, -s, c, 0.0, 0.0])
    }

    pub fn concat(self, rhs: Self) -> Self {
        let [a1, b1, c1, d1, e1, f1] = self.0;
        let [a2, b2, c2, d2, e2, f2] = rhs.0;
        Self([
            a1 * a2 + c1 * b2,
            b1 * a2 + d1 * b2,
            a1 * c2 + c1 * d2,
            b1 * c2 + d1 * d2,
            a1 * e2 + c1 * f2 + e1,
            b1 * e2 + d1 * f2 + f1,
        ])
    }

    pub fn apply(self, x: f32, y: f32) -> (f32, f32) {
        let [a, b, c, d, e, f] = self.0;
        (a * x + c * y + e, b * x + d * y + f)
    }

    pub fn det(self) -> f32 {
        self.0[0] * self.0[3] - self.0[1] * self.0[2]
    }
}

/// Vector path segment in local coordinates.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PathSegment {
    MoveTo(f32, f32),
    LineTo(f32, f32),
    CurveTo(f32, f32, f32, f32, f32, f32),
    Close,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum LineCap {
    Butt,
    Round,
    Square,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum LineJoin {
    Miter,
    Round,
    Bevel,
}

#[derive(Debug, Clone, PartialEq)]
pub struct GradientStop {
    pub offset: f32,
    pub color: Color,
    pub opacity: f32,
}

#[derive(Debug, Clone, PartialEq)]
pub enum VectorPaint {
    Solid(Color),
    LinearGradient {
        x1: f32,
        y1: f32,
        x2: f32,
        y2: f32,
        object_bbox: bool,
        transform: Transform2D,
        bbox: [f32; 4],
        stops: Vec<GradientStop>,
    },
    RadialGradient {
        cx: f32,
        cy: f32,
        r: f32,
        fx: f32,
        fy: f32,
        object_bbox: bool,
        transform: Transform2D,
        bbox: [f32; 4],
        stops: Vec<GradientStop>,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub struct VectorStroke {
    pub color: Color,
    pub width_pt: f32,
    pub line_cap: LineCap,
    pub line_join: LineJoin,
    pub miter_limit: f32,
    pub dash_array: Vec<f32>,
    pub dash_offset: f32,
}

/// Vector drawing command in SVG root coordinates (before placement into PDF page space).
#[derive(Debug, Clone, PartialEq)]
pub enum SvgCommand {
    PushState,
    PopState,
    Transform(Transform2D),
    SetOpacity {
        fill_alpha: f32,
        stroke_alpha: f32,
    },
    ClipPath {
        segments: Vec<PathSegment>,
        even_odd: bool,
    },
    Path {
        segments: Vec<PathSegment>,
        fill: Option<VectorPaint>,
        stroke: Option<VectorStroke>,
        even_odd: bool,
    },
    TextRun {
        x: f32,
        y: f32,
        font_id: crate::fonts::FontId,
        font_size: f32,
        color: Color,
        glyphs: Vec<ShapedGlyph>,
    },
}

/// Raw parsed SVG DOM tree stored in Stage 2/3 IR before text shaping and lowering.
#[derive(Debug, Clone, PartialEq)]
pub struct SvgTree {
    pub root: SvgElement,
    pub intrinsic_width_pt: Option<f32>,
    pub intrinsic_height_pt: Option<f32>,
    pub view_box: Option<[f32; 4]>,
}

/// Child node of an [`SvgElement`], preserving interleaved text and `<tspan>` order.
#[derive(Debug, Clone, PartialEq)]
pub enum SvgChild {
    Text(String),
    Element(SvgElement),
}

/// An SVG XML element with lowercased tag/attribute names.
#[derive(Debug, Clone, PartialEq)]
pub struct SvgElement {
    pub tag: String,
    pub attrs: BTreeMap<String, String>,
    pub children: Vec<SvgChild>,
}

impl SvgElement {
    fn child_elements(&self) -> impl Iterator<Item = &SvgElement> {
        self.children.iter().filter_map(|c| match c {
            SvgChild::Element(e) => Some(e),
            SvgChild::Text(_) => None,
        })
    }
}

/// Lowered vector SVG scene ready for pagination and PDF drawing.
#[derive(Debug, Clone, PartialEq)]
pub struct SvgPicture {
    pub view_box: [f32; 4],
    pub preserve_aspect_ratio: String,
    pub commands: Vec<SvgCommand>,
}

impl SvgPicture {
    pub fn glyph_count(&self) -> usize {
        self.commands
            .iter()
            .map(|c| match c {
                SvgCommand::TextRun { glyphs, .. } => glyphs.len(),
                _ => 0,
            })
            .sum()
    }
}

impl SvgTree {
    /// Converts a Stage 1 `DomNode` (`<svg>`) into a validated [`SvgTree`].
    pub fn from_dom_node(node: &DomNode, limits: &RenderLimits) -> Result<Self, RenderError> {
        let mut count = 0usize;
        let root = convert_dom_svg(node, 0, limits, &mut count)?;
        Self::from_root(root)
    }

    /// Parses standalone SVG XML bytes safely without DTD/entity expansion.
    pub fn from_xml_bytes(bytes: &[u8], limits: &RenderLimits) -> Result<Self, RenderError> {
        if bytes.len() > limits.max_resource_bytes {
            return Err(RenderError::new(
                ErrorCode::LimitExceeded,
                PipelineStage::Normalization,
                format!(
                    "SVG resource ({} bytes) exceeds max_resource_bytes ({})",
                    bytes.len(),
                    limits.max_resource_bytes
                ),
                Vec::new(),
            ));
        }
        let xml = std::str::from_utf8(bytes).map_err(|_| {
            RenderError::new(
                ErrorCode::InvalidEncoding,
                PipelineStage::Normalization,
                "SVG document is not valid UTF-8",
                Vec::new(),
            )
        })?;
        let root = parse_svg_xml(xml, limits)?;
        Self::from_root(root)
    }

    fn from_root(root: SvgElement) -> Result<Self, RenderError> {
        if root.tag != "svg" {
            return Err(RenderError::new(
                ErrorCode::InvalidInput,
                PipelineStage::Normalization,
                format!("expected <svg> root element, found <{}>", root.tag),
                Vec::new(),
            ));
        }
        let view_box = match root.attrs.get("viewbox") {
            Some(vb) => Some(parse_view_box(vb)?),
            None => None,
        };
        let intrinsic_width_pt = root
            .attrs
            .get("width")
            .and_then(|v| parse_svg_viewport_length(v));
        let intrinsic_height_pt = root
            .attrs
            .get("height")
            .and_then(|v| parse_svg_viewport_length(v));
        Ok(Self {
            root,
            intrinsic_width_pt,
            intrinsic_height_pt,
            view_box,
        })
    }

    /// Computes intrinsic `(width_pt, height_pt)` when CSS/HTML dimensions are `auto`.
    pub fn intrinsic_size_pt(&self) -> (f32, f32) {
        let vb = self.view_box;
        match (self.intrinsic_width_pt, self.intrinsic_height_pt) {
            (Some(w), Some(h)) => (w.max(1.0), h.max(1.0)),
            (Some(w), None) => {
                let h = vb
                    .filter(|v| v[2] > 0.0)
                    .map_or(150.0 * 0.75, |v| w * (v[3] / v[2]));
                (w.max(1.0), h.max(1.0))
            }
            (None, Some(h)) => {
                let w = vb
                    .filter(|v| v[3] > 0.0)
                    .map_or(300.0 * 0.75, |v| h * (v[2] / v[3]));
                (w.max(1.0), h.max(1.0))
            }
            (None, None) => {
                if let Some(v) = vb {
                    ((v[2] * 0.75).max(1.0), (v[3] * 0.75).max(1.0))
                } else {
                    (300.0 * 0.75, 150.0 * 0.75)
                }
            }
        }
    }

    /// Lowers the SVG tree to vector commands and shapes SVG `<text>` using `fonts`.
    pub fn lower(
        &self,
        parent_style: &ComputedStyle,
        fonts: &FontCatalog,
    ) -> Result<SvgPicture, RenderError> {
        self.lower_with_limit(parent_style, fonts, 50_000)
    }

    /// Lowers the SVG tree with an explicit expanded-node budget (`limits.max_svg_nodes`).
    pub fn lower_with_limit(
        &self,
        parent_style: &ComputedStyle,
        fonts: &FontCatalog,
        max_expanded_nodes: usize,
    ) -> Result<SvgPicture, RenderError> {
        let (intr_w, intr_h) = self.intrinsic_size_pt();
        let view_box = self
            .view_box
            .unwrap_or([0.0, 0.0, intr_w / 0.75, intr_h / 0.75]);
        let preserve_aspect_ratio = self
            .root
            .attrs
            .get("preserveaspectratio")
            .cloned()
            .unwrap_or_else(|| "xMidYMid meet".to_string());

        let mut defs: HashMap<String, SvgElement> = HashMap::new();
        collect_defs(&self.root, &mut defs);

        let initial_state = SvgPaintState::from_computed(parent_style);
        let mut commands = Vec::new();
        let mut use_stack = HashSet::new();
        let mut ctx = LowerContext {
            defs: &defs,
            fonts,
            view_box,
            commands: &mut commands,
            use_stack: &mut use_stack,
            expanded_nodes: 0,
            max_expanded_nodes,
        };
        lower_children(&self.root.children, &initial_state, &mut ctx, 0)?;

        Ok(SvgPicture {
            view_box,
            preserve_aspect_ratio,
            commands,
        })
    }
}

/// Computes the SVG viewBox -> placed box `(0..target_w, 0..target_h)` affine matrix
/// respecting `preserveAspectRatio`.
pub fn viewbox_to_box_transform(
    view_box: [f32; 4],
    preserve_aspect_ratio: &str,
    target_w: f32,
    target_h: f32,
) -> Transform2D {
    let [vb_x, vb_y, vb_w, vb_h] = view_box;
    if vb_w <= 0.0 || vb_h <= 0.0 || target_w <= 0.0 || target_h <= 0.0 {
        return Transform2D::IDENTITY;
    }
    let tokens: Vec<&str> = preserve_aspect_ratio.split_whitespace().collect();
    let align = tokens.first().copied().unwrap_or("xMidYMid");
    let meet_or_slice = tokens.get(1).copied().unwrap_or("meet");

    if align.eq_ignore_ascii_case("none") {
        let sx = target_w / vb_w;
        let sy = target_h / vb_h;
        return Transform2D([sx, 0.0, 0.0, sy, -vb_x * sx, -vb_y * sy]);
    }

    let scale = if meet_or_slice.eq_ignore_ascii_case("slice") {
        (target_w / vb_w).max(target_h / vb_h)
    } else {
        (target_w / vb_w).min(target_h / vb_h)
    };
    let scaled_w = vb_w * scale;
    let scaled_h = vb_h * scale;
    let align_lower = align.to_ascii_lowercase();
    let tx = if align_lower.starts_with("xmin") {
        0.0
    } else if align_lower.starts_with("xmax") {
        target_w - scaled_w
    } else {
        (target_w - scaled_w) * 0.5
    };
    let ty = if align_lower.ends_with("ymin") {
        0.0
    } else if align_lower.ends_with("ymax") {
        target_h - scaled_h
    } else {
        (target_h - scaled_h) * 0.5
    };
    Transform2D([scale, 0.0, 0.0, scale, tx - vb_x * scale, ty - vb_y * scale])
}

fn convert_dom_svg(
    node: &DomNode,
    depth: usize,
    limits: &RenderLimits,
    count: &mut usize,
) -> Result<SvgElement, RenderError> {
    if depth > limits.max_dom_depth {
        return Err(RenderError::new(
            ErrorCode::LimitExceeded,
            PipelineStage::Normalization,
            "SVG nesting exceeds max_dom_depth",
            Vec::new(),
        ));
    }
    *count += 1;
    if *count > limits.max_svg_nodes {
        return Err(RenderError::new(
            ErrorCode::LimitExceeded,
            PipelineStage::Normalization,
            format!(
                "SVG node count exceeds max_svg_nodes ({})",
                limits.max_svg_nodes
            ),
            Vec::new(),
        ));
    }
    let DomNodeKind::Element { tag, attrs } = &node.kind else {
        return Err(RenderError::new(
            ErrorCode::InvalidInput,
            PipelineStage::Normalization,
            "expected SVG element node",
            Vec::new(),
        ));
    };
    let mut attr_map = BTreeMap::new();
    for attr in attrs {
        attr_map.insert(attr.name.to_ascii_lowercase(), attr.value.clone());
    }
    let mut children = Vec::new();
    for child in &node.children {
        match &child.kind {
            DomNodeKind::Text(t) => children.push(SvgChild::Text(t.clone())),
            DomNodeKind::Element { .. } => {
                children.push(SvgChild::Element(convert_dom_svg(
                    child,
                    depth + 1,
                    limits,
                    count,
                )?));
            }
            DomNodeKind::Comment | DomNodeKind::Document | DomNodeKind::Doctype { .. } => {}
        }
    }
    Ok(SvgElement {
        tag: tag.to_ascii_lowercase(),
        attrs: attr_map,
        children,
    })
}

fn parse_svg_xml(xml: &str, limits: &RenderLimits) -> Result<SvgElement, RenderError> {
    let trimmed = xml.strip_prefix('\u{FEFF}').unwrap_or(xml);
    let lower = trimmed.to_ascii_lowercase();
    if lower.contains("<!doctype") || lower.contains("<!entity") || lower.contains("<!attlist") {
        return Err(RenderError::new(
            ErrorCode::InvalidInput,
            PipelineStage::Normalization,
            "DTD/ENTITY declarations are forbidden in SVG input",
            Vec::new(),
        ));
    }

    let bytes = trimmed.as_bytes();
    let mut pos = 0usize;
    let mut stack: Vec<SvgElement> = Vec::new();
    let mut root: Option<SvgElement> = None;
    let mut node_count = 0usize;

    while pos < bytes.len() {
        if let Some(lt) = trimmed[pos..].find('<') {
            let text_chunk = &trimmed[pos..pos + lt];
            if !text_chunk.is_empty()
                && let Some(top) = stack.last_mut()
            {
                top.children
                    .push(SvgChild::Text(decode_xml_entities(text_chunk)));
            }
            pos += lt;
        } else {
            break;
        }

        if trimmed[pos..].starts_with("<!--") {
            let Some(end) = trimmed[pos + 4..].find("-->") else {
                return Err(svg_xml_err("unterminated XML comment"));
            };
            pos += 4 + end + 3;
            continue;
        }
        if trimmed[pos..].starts_with("<?") {
            let Some(end) = trimmed[pos + 2..].find("?>") else {
                return Err(svg_xml_err("unterminated XML processing instruction"));
            };
            pos += 2 + end + 2;
            continue;
        }
        if trimmed[pos..].starts_with("<![CDATA[") {
            let Some(end) = trimmed[pos + 9..].find("]]>") else {
                return Err(svg_xml_err("unterminated XML CDATA section"));
            };
            if let Some(top) = stack.last_mut() {
                top.children
                    .push(SvgChild::Text(trimmed[pos + 9..pos + 9 + end].to_string()));
            }
            pos += 9 + end + 3;
            continue;
        }
        if trimmed[pos..].starts_with("</") {
            let Some(gt) = trimmed[pos + 2..].find('>') else {
                return Err(svg_xml_err("unterminated closing tag"));
            };
            let close_name =
                strip_xml_ns(trimmed[pos + 2..pos + 2 + gt].trim()).to_ascii_lowercase();
            pos += 2 + gt + 1;
            let Some(elem) = stack.pop() else {
                return Err(svg_xml_err("unexpected closing tag"));
            };
            if elem.tag != close_name {
                return Err(svg_xml_err(&format!(
                    "mismatched closing tag </{close_name}> for <{}>",
                    elem.tag
                )));
            }
            if let Some(parent) = stack.last_mut() {
                parent.children.push(SvgChild::Element(elem));
            } else if root.is_none() {
                root = Some(elem);
            }
            continue;
        }

        // Opening tag
        let (raw_tag, attrs, self_closing, next_pos) = parse_xml_start_tag(trimmed, pos)?;
        pos = next_pos;
        node_count += 1;
        if node_count > limits.max_svg_nodes {
            return Err(RenderError::new(
                ErrorCode::LimitExceeded,
                PipelineStage::Normalization,
                format!(
                    "SVG node count exceeds max_svg_nodes ({})",
                    limits.max_svg_nodes
                ),
                Vec::new(),
            ));
        }
        if stack.len() > limits.max_dom_depth {
            return Err(RenderError::new(
                ErrorCode::LimitExceeded,
                PipelineStage::Normalization,
                "SVG nesting exceeds max_dom_depth",
                Vec::new(),
            ));
        }
        let elem = SvgElement {
            tag: strip_xml_ns(&raw_tag).to_ascii_lowercase(),
            attrs,
            children: Vec::new(),
        };
        if self_closing {
            if let Some(parent) = stack.last_mut() {
                parent.children.push(SvgChild::Element(elem));
            } else if root.is_none() {
                root = Some(elem);
            }
        } else {
            stack.push(elem);
        }
    }

    if !stack.is_empty() {
        return Err(svg_xml_err("unclosed SVG element"));
    }
    root.ok_or_else(|| svg_xml_err("empty SVG document"))
}

fn svg_xml_err(msg: &str) -> RenderError {
    RenderError::new(
        ErrorCode::InvalidInput,
        PipelineStage::Normalization,
        msg,
        Vec::new(),
    )
}

fn strip_xml_ns(name: &str) -> &str {
    if name.eq_ignore_ascii_case("xlink:href") {
        return "xlink:href";
    }
    name.rsplit_once(':').map_or(name, |(_, local)| local)
}

fn parse_xml_start_tag(
    src: &str,
    start: usize,
) -> Result<(String, BTreeMap<String, String>, bool, usize), RenderError> {
    let bytes = src.as_bytes();
    let mut i = start + 1; // skip '<'
    while i < bytes.len() && bytes[i].is_ascii_whitespace() {
        i += 1;
    }
    let name_start = i;
    while i < bytes.len() && !bytes[i].is_ascii_whitespace() && bytes[i] != b'>' && bytes[i] != b'/'
    {
        i += 1;
    }
    if i == name_start {
        return Err(svg_xml_err("empty SVG tag name"));
    }
    let tag_name = src[name_start..i].to_string();
    let mut attrs = BTreeMap::new();

    loop {
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() {
            return Err(svg_xml_err("unterminated SVG start tag"));
        }
        if bytes[i] == b'>' {
            return Ok((tag_name, attrs, false, i + 1));
        }
        if i + 1 < bytes.len() && bytes[i] == b'/' && bytes[i + 1] == b'>' {
            return Ok((tag_name, attrs, true, i + 2));
        }

        let attr_start = i;
        while i < bytes.len()
            && !bytes[i].is_ascii_whitespace()
            && bytes[i] != b'='
            && bytes[i] != b'>'
            && bytes[i] != b'/'
        {
            i += 1;
        }
        let attr_name = strip_xml_ns(&src[attr_start..i]).to_ascii_lowercase();
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        let attr_val = if i < bytes.len() && bytes[i] == b'=' {
            i += 1;
            while i < bytes.len() && bytes[i].is_ascii_whitespace() {
                i += 1;
            }
            if i < bytes.len() && (bytes[i] == b'"' || bytes[i] == b'\'') {
                let quote = bytes[i];
                i += 1;
                let v_start = i;
                while i < bytes.len() && bytes[i] != quote {
                    i += 1;
                }
                if i >= bytes.len() {
                    return Err(svg_xml_err("unterminated SVG attribute quote"));
                }
                let val = decode_xml_entities(&src[v_start..i]);
                i += 1;
                val
            } else {
                let v_start = i;
                while i < bytes.len() && !bytes[i].is_ascii_whitespace() && bytes[i] != b'>' {
                    i += 1;
                }
                decode_xml_entities(&src[v_start..i])
            }
        } else {
            String::new()
        };
        if !attr_name.is_empty() {
            attrs.insert(attr_name, attr_val);
        }
    }
}

fn decode_xml_entities(input: &str) -> String {
    if !input.contains('&') {
        return input.to_string();
    }
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(amp) = rest.find('&') {
        out.push_str(&rest[..amp]);
        rest = &rest[amp..];
        if let Some(semi) = rest.find(';') {
            let ent = &rest[1..semi];
            let decoded = match ent {
                "lt" => Some('<'),
                "gt" => Some('>'),
                "amp" => Some('&'),
                "quot" => Some('"'),
                "apos" => Some('\''),
                _ if ent.starts_with("#x") || ent.starts_with("#X") => {
                    u32::from_str_radix(&ent[2..], 16)
                        .ok()
                        .and_then(char::from_u32)
                }
                _ if ent.starts_with('#') => ent[1..].parse::<u32>().ok().and_then(char::from_u32),
                _ => None,
            };
            if let Some(ch) = decoded {
                out.push(ch);
                rest = &rest[semi + 1..];
                continue;
            }
        }
        out.push('&');
        rest = &rest[1..];
    }
    out.push_str(rest);
    out
}

fn parse_view_box(val: &str) -> Result<[f32; 4], RenderError> {
    let nums = parse_number_list(val);
    if nums.len() != 4 || nums[2] < 0.0 || nums[3] < 0.0 {
        return Err(RenderError::new(
            ErrorCode::InvalidInput,
            PipelineStage::Normalization,
            format!("invalid SVG viewBox '{val}'"),
            Vec::new(),
        ));
    }
    Ok([nums[0], nums[1], nums[2], nums[3]])
}

fn collect_defs(elem: &SvgElement, defs: &mut HashMap<String, SvgElement>) {
    if let Some(id) = elem.attrs.get("id").filter(|s| !s.is_empty()) {
        defs.insert(id.clone(), elem.clone());
    }
    for child in elem.child_elements() {
        collect_defs(child, defs);
    }
}

#[derive(Debug, Clone)]
enum SvgPaintSpec {
    None,
    CurrentColor,
    Solid(Color),
    Url(String),
}

#[derive(Debug, Clone)]
struct SvgPaintState {
    color: Color,
    fill: SvgPaintSpec,
    fill_opacity: f32,
    fill_even_odd: bool,
    stroke: SvgPaintSpec,
    stroke_width: f32,
    stroke_opacity: f32,
    stroke_linecap: LineCap,
    stroke_linejoin: LineJoin,
    stroke_miterlimit: f32,
    stroke_dasharray: Vec<f32>,
    stroke_dashoffset: f32,
    opacity: f32,
    font_family: Vec<String>,
    font_size: f32,
    font_weight: FontWeight,
    font_style: FontStyle,
    text_anchor: TextAnchor,
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
enum TextAnchor {
    Start,
    Middle,
    End,
}

impl SvgPaintState {
    fn from_computed(style: &ComputedStyle) -> Self {
        Self {
            color: style.color,
            fill: SvgPaintSpec::Solid(Color::BLACK),
            fill_opacity: 1.0,
            fill_even_odd: false,
            stroke: SvgPaintSpec::None,
            stroke_width: 1.0,
            stroke_opacity: 1.0,
            stroke_linecap: LineCap::Butt,
            stroke_linejoin: LineJoin::Miter,
            stroke_miterlimit: 4.0,
            stroke_dasharray: Vec::new(),
            stroke_dashoffset: 0.0,
            opacity: 1.0,
            font_family: style.font_family.clone(),
            font_size: 16.0,
            font_weight: style.font_weight,
            font_style: style.font_style,
            text_anchor: TextAnchor::Start,
        }
    }

    fn apply_element(&self, elem: &SvgElement, vb_size: (f32, f32)) -> Self {
        let mut next = self.clone();
        // Opacity is NOT inherited in SVG; group opacity wraps via PushState/SetOpacity.
        next.opacity = 1.0;

        let mut props: Vec<(String, String)> = Vec::new();
        for (k, v) in &elem.attrs {
            if k != "style" {
                props.push((k.clone(), v.clone()));
            }
        }
        if let Some(style_str) = elem.attrs.get("style") {
            for decl in style_str.split(';') {
                if let Some((k, v)) = decl.split_once(':') {
                    props.push((k.trim().to_ascii_lowercase(), v.trim().to_string()));
                }
            }
        }

        for (k, v) in props {
            match k.as_str() {
                "color" => {
                    if let Some(c) = parse_svg_color(&v) {
                        next.color = c;
                    }
                }
                "fill" => {
                    if let Some(p) = parse_svg_paint(&v) {
                        next.fill = p;
                    }
                }
                "fill-opacity" => {
                    if let Ok(a) = v.trim().parse::<f32>() {
                        next.fill_opacity = a.clamp(0.0, 1.0);
                    }
                }
                "fill-rule" => {
                    next.fill_even_odd = v.trim().eq_ignore_ascii_case("evenodd");
                }
                "stroke" => {
                    if let Some(p) = parse_svg_paint(&v) {
                        next.stroke = p;
                    }
                }
                "stroke-width" => {
                    if let Some(w) =
                        parse_svg_length(&v, vb_size.0.hypot(vb_size.1) / 2.0f32.sqrt())
                    {
                        next.stroke_width = w.max(0.0);
                    }
                }
                "stroke-opacity" => {
                    if let Ok(a) = v.trim().parse::<f32>() {
                        next.stroke_opacity = a.clamp(0.0, 1.0);
                    }
                }
                "stroke-linecap" => {
                    next.stroke_linecap = match v.trim().to_ascii_lowercase().as_str() {
                        "round" => LineCap::Round,
                        "square" => LineCap::Square,
                        _ => LineCap::Butt,
                    };
                }
                "stroke-linejoin" => {
                    next.stroke_linejoin = match v.trim().to_ascii_lowercase().as_str() {
                        "round" => LineJoin::Round,
                        "bevel" => LineJoin::Bevel,
                        _ => LineJoin::Miter,
                    };
                }
                "stroke-miterlimit" => {
                    if let Ok(m) = v.trim().parse::<f32>()
                        && m >= 1.0
                    {
                        next.stroke_miterlimit = m;
                    }
                }
                "stroke-dasharray" => {
                    if v.trim().eq_ignore_ascii_case("none") {
                        next.stroke_dasharray.clear();
                    } else {
                        let arr: Vec<f32> = parse_number_list(&v)
                            .into_iter()
                            .filter(|&x| x >= 0.0)
                            .collect();
                        if arr.iter().any(|&x| x > 0.0) {
                            next.stroke_dasharray = arr;
                        }
                    }
                }
                "stroke-dashoffset" => {
                    if let Some(d) = parse_svg_length(&v, vb_size.0) {
                        next.stroke_dashoffset = d;
                    }
                }
                "opacity" => {
                    if let Ok(a) = v.trim().parse::<f32>() {
                        next.opacity = a.clamp(0.0, 1.0);
                    }
                }
                "font-family" => {
                    let fams: Vec<String> = v
                        .split(',')
                        .map(|s| s.trim().trim_matches(['\'', '"']).to_string())
                        .filter(|s| !s.is_empty())
                        .collect();
                    if !fams.is_empty() {
                        next.font_family = fams;
                    }
                }
                "font-size" => {
                    if let Some(sz) = parse_svg_font_size(&v, self.font_size) {
                        next.font_size = sz.max(1.0);
                    }
                }
                "font-weight" => match v.trim().to_ascii_lowercase().as_str() {
                    "bold" => next.font_weight = FontWeight::BOLD,
                    "normal" => next.font_weight = FontWeight::NORMAL,
                    other => {
                        if let Ok(w) = other.parse::<u16>()
                            && (1..=1000).contains(&w)
                        {
                            next.font_weight = FontWeight(w);
                        }
                    }
                },
                "font-style" => match v.trim().to_ascii_lowercase().as_str() {
                    "italic" => next.font_style = FontStyle::Italic,
                    "oblique" => next.font_style = FontStyle::Oblique,
                    "normal" => next.font_style = FontStyle::Normal,
                    _ => {}
                },
                "text-anchor" => {
                    next.text_anchor = match v.trim().to_ascii_lowercase().as_str() {
                        "middle" => TextAnchor::Middle,
                        "end" => TextAnchor::End,
                        _ => TextAnchor::Start,
                    };
                }
                _ => {}
            }
        }
        next
    }
}

struct LowerContext<'a> {
    defs: &'a HashMap<String, SvgElement>,
    fonts: &'a FontCatalog,
    view_box: [f32; 4],
    commands: &'a mut Vec<SvgCommand>,
    use_stack: &'a mut HashSet<String>,
    expanded_nodes: usize,
    max_expanded_nodes: usize,
}

fn lower_children(
    children: &[SvgChild],
    parent_state: &SvgPaintState,
    ctx: &mut LowerContext<'_>,
    depth: usize,
) -> Result<(), RenderError> {
    for child in children {
        if let SvgChild::Element(elem) = child {
            lower_element(elem, parent_state, ctx, depth)?;
        }
    }
    Ok(())
}

fn lower_element(
    elem: &SvgElement,
    parent_state: &SvgPaintState,
    ctx: &mut LowerContext<'_>,
    depth: usize,
) -> Result<(), RenderError> {
    if depth > 64 {
        return Err(RenderError::new(
            ErrorCode::LimitExceeded,
            PipelineStage::Layout,
            "SVG rendering recursion depth exceeded",
            Vec::new(),
        ));
    }
    ctx.expanded_nodes += 1;
    if ctx.expanded_nodes > ctx.max_expanded_nodes {
        return Err(RenderError::new(
            ErrorCode::LimitExceeded,
            PipelineStage::Layout,
            format!(
                "SVG expanded node count exceeds max_svg_nodes ({})",
                ctx.max_expanded_nodes
            ),
            Vec::new(),
        ));
    }
    match elem.tag.as_str() {
        "defs" | "clippath" | "lineargradient" | "radialgradient" | "title" | "desc"
        | "metadata" => {
            return Ok(());
        }
        _ => {}
    }

    let state = parent_state.apply_element(elem, (ctx.view_box[2], ctx.view_box[3]));
    let transform = elem
        .attrs
        .get("transform")
        .map(|t| parse_transform_list(t))
        .unwrap_or(Transform2D::IDENTITY);
    let clip_id = elem
        .attrs
        .get("clip-path")
        .and_then(|v| extract_url_fragment(v));

    let needs_state =
        transform != Transform2D::IDENTITY || clip_id.is_some() || state.opacity < 1.0 - 1e-4;
    if needs_state {
        ctx.commands.push(SvgCommand::PushState);
        if transform != Transform2D::IDENTITY {
            ctx.commands.push(SvgCommand::Transform(transform));
        }
        if let Some(cid) = clip_id
            && let Some(clip_elem) = ctx.defs.get(&cid)
            && clip_elem.tag == "clippath"
        {
            let shape_segs = build_element_path_or_children(elem, ctx.view_box);
            let bbox = path_bbox(&shape_segs).unwrap_or(ctx.view_box);
            emit_clip_path(clip_elem, bbox, ctx);
        }
    }

    match elem.tag.as_str() {
        "g" | "svg" => {
            if elem.tag == "svg" && depth > 0 {
                let x = attr_len(elem, "x", ctx.view_box[2]).unwrap_or(0.0);
                let y = attr_len(elem, "y", ctx.view_box[3]).unwrap_or(0.0);
                if x != 0.0 || y != 0.0 {
                    ctx.commands
                        .push(SvgCommand::Transform(Transform2D::translate(x, y)));
                }
            }
            lower_children(&elem.children, &state, ctx, depth + 1)?;
        }
        "use" => {
            let href = elem
                .attrs
                .get("href")
                .or_else(|| elem.attrs.get("xlink:href"))
                .and_then(|s| s.strip_prefix('#'))
                .map(str::trim);
            if let Some(target_id) = href {
                if !ctx.use_stack.insert(target_id.to_string()) {
                    return Err(RenderError::new(
                        ErrorCode::InvalidInput,
                        PipelineStage::Layout,
                        format!("cyclic SVG <use> reference to #{target_id}"),
                        Vec::new(),
                    ));
                }
                if let Some(target) = ctx.defs.get(target_id) {
                    let ux = attr_len(elem, "x", ctx.view_box[2]).unwrap_or(0.0);
                    let uy = attr_len(elem, "y", ctx.view_box[3]).unwrap_or(0.0);
                    if ux != 0.0 || uy != 0.0 {
                        ctx.commands.push(SvgCommand::PushState);
                        ctx.commands
                            .push(SvgCommand::Transform(Transform2D::translate(ux, uy)));
                    }
                    lower_element(target, &state, ctx, depth + 1)?;
                    if ux != 0.0 || uy != 0.0 {
                        ctx.commands.push(SvgCommand::PopState);
                    }
                }
                ctx.use_stack.remove(target_id);
            }
        }
        "rect" | "circle" | "ellipse" | "line" | "polyline" | "polygon" | "path" => {
            if let Some(segments) = build_shape_segments(elem, ctx.view_box)?
                && !segments.is_empty()
            {
                let bbox = path_bbox(&segments).unwrap_or([0.0, 0.0, 0.0, 0.0]);
                let fill_alpha = state.fill_opacity * state.opacity;
                let stroke_alpha = state.stroke_opacity * state.opacity;
                let fill = if elem.tag == "line" || elem.tag == "polyline" {
                    // Lines have no interior fill in practice unless closed, wait: polyline CAN fill in SVG!
                    if elem.tag == "line" {
                        None
                    } else {
                        resolve_paint(&state.fill, state.color, bbox, ctx.defs)
                    }
                } else {
                    resolve_paint(&state.fill, state.color, bbox, ctx.defs)
                };
                let stroke = if state.stroke_width > 0.0 {
                    resolve_stroke_color(&state.stroke, state.color, ctx.defs).map(|color| {
                        VectorStroke {
                            color,
                            width_pt: state.stroke_width,
                            line_cap: state.stroke_linecap,
                            line_join: state.stroke_linejoin,
                            miter_limit: state.stroke_miterlimit,
                            dash_array: state.stroke_dasharray.clone(),
                            dash_offset: state.stroke_dashoffset,
                        }
                    })
                } else {
                    None
                };

                if fill.is_some() || stroke.is_some() {
                    let has_opacity = fill_alpha < 1.0 - 1e-4 || stroke_alpha < 1.0 - 1e-4;
                    if has_opacity {
                        ctx.commands.push(SvgCommand::PushState);
                        ctx.commands.push(SvgCommand::SetOpacity {
                            fill_alpha,
                            stroke_alpha,
                        });
                    }
                    ctx.commands.push(SvgCommand::Path {
                        segments,
                        fill,
                        stroke,
                        even_odd: state.fill_even_odd,
                    });
                    if has_opacity {
                        ctx.commands.push(SvgCommand::PopState);
                    }
                }
            }
        }
        "text" => {
            lower_svg_text(elem, &state, ctx)?;
        }
        _ => {}
    }

    if needs_state {
        ctx.commands.push(SvgCommand::PopState);
    }
    Ok(())
}

fn emit_clip_path(clip_elem: &SvgElement, target_bbox: [f32; 4], ctx: &mut LowerContext<'_>) {
    let bbox_units = clip_elem
        .attrs
        .get("clippathunits")
        .is_some_and(|v| v.trim().eq_ignore_ascii_case("objectBoundingBox"));
    let mut combined = Vec::new();
    let mut any_even_odd = false;
    for child in clip_elem.child_elements() {
        if let Ok(Some(mut segs)) = build_shape_segments(child, ctx.view_box) {
            if bbox_units {
                let m = Transform2D([
                    target_bbox[2],
                    0.0,
                    0.0,
                    target_bbox[3],
                    target_bbox[0],
                    target_bbox[1],
                ]);
                transform_segments(&mut segs, m);
            }
            if let Some(t) = child.attrs.get("transform") {
                transform_segments(&mut segs, parse_transform_list(t));
            }
            if child
                .attrs
                .get("clip-rule")
                .is_some_and(|v| v.trim().eq_ignore_ascii_case("evenodd"))
            {
                any_even_odd = true;
            }
            combined.extend(segs);
        }
    }
    if !combined.is_empty() {
        ctx.commands.push(SvgCommand::ClipPath {
            segments: combined,
            even_odd: any_even_odd,
        });
    }
}

fn build_element_path_or_children(elem: &SvgElement, vb: [f32; 4]) -> Vec<PathSegment> {
    if let Ok(Some(segs)) = build_shape_segments(elem, vb) {
        return segs;
    }
    let mut all = Vec::new();
    for ch in elem.child_elements() {
        all.extend(build_element_path_or_children(ch, vb));
    }
    all
}

fn lower_svg_text(
    elem: &SvgElement,
    state: &SvgPaintState,
    ctx: &mut LowerContext<'_>,
) -> Result<(), RenderError> {
    let mut cursor_x = attr_len(elem, "x", ctx.view_box[2]).unwrap_or(0.0);
    let mut cursor_y = attr_len(elem, "y", ctx.view_box[3]).unwrap_or(0.0);

    // Collect text spans (direct text + <tspan> children)
    struct SpanItem {
        text: String,
        state: SvgPaintState,
        x: Option<f32>,
        y: Option<f32>,
        dx: f32,
        dy: f32,
    }
    let mut spans = Vec::new();
    for child in &elem.children {
        match child {
            SvgChild::Text(t) => {
                if !t.is_empty() {
                    spans.push(SpanItem {
                        text: t.clone(),
                        state: state.clone(),
                        x: None,
                        y: None,
                        dx: 0.0,
                        dy: 0.0,
                    });
                }
            }
            SvgChild::Element(sub) if sub.tag == "tspan" => {
                let child_state = state.apply_element(sub, (ctx.view_box[2], ctx.view_box[3]));
                let t = collect_svg_text_recursive(sub);
                if !t.is_empty() {
                    spans.push(SpanItem {
                        text: t,
                        state: child_state,
                        x: attr_len(sub, "x", ctx.view_box[2]),
                        y: attr_len(sub, "y", ctx.view_box[3]),
                        dx: attr_len(sub, "dx", ctx.view_box[2]).unwrap_or(0.0),
                        dy: attr_len(sub, "dy", ctx.view_box[3]).unwrap_or(0.0),
                    });
                }
            }
            SvgChild::Element(_) => {}
        }
    }
    if spans.is_empty() {
        return Ok(());
    }

    // Shape each span and align by text-anchor when spans share baseline/chunk.
    struct ShapedSpan {
        x: f32,
        y: f32,
        runs: Vec<(crate::fonts::FontId, f32, Color, f32, Vec<ShapedGlyph>, f32)>,
        total_w: f32,
        anchor: TextAnchor,
    }

    let mut shaped_spans = Vec::new();
    for span in spans {
        if let Some(sx) = span.x {
            cursor_x = sx;
        }
        if let Some(sy) = span.y {
            cursor_y = sy;
        }
        cursor_x += span.dx;
        cursor_y += span.dy;

        let collapsed = collapse_svg_whitespace(&span.text);
        if collapsed.is_empty() {
            continue;
        }

        let Some(fill_color) = resolve_stroke_color(&span.state.fill, span.state.color, ctx.defs)
        else {
            continue;
        };
        let chain = ctx.fonts.fallback_chain(
            &span.state.font_family,
            span.state.font_weight,
            span.state.font_style,
        );
        if chain.is_empty() {
            continue;
        }
        let mut runs = Vec::new();
        let mut cur_run_font = None;
        let mut cur_run_text = String::new();
        for ch in collapsed.chars() {
            let fid = ctx.fonts.find_glyph_font(ch, &chain).unwrap_or(chain[0]);
            if cur_run_font == Some(fid) {
                cur_run_text.push(ch);
            } else {
                if let Some(prev_fid) = cur_run_font
                    && !cur_run_text.is_empty()
                {
                    let (glyphs, w) =
                        shape_svg_run(ctx.fonts, prev_fid, span.state.font_size, &cur_run_text);
                    runs.push((
                        prev_fid,
                        span.state.font_size,
                        fill_color,
                        span.state.fill_opacity * span.state.opacity,
                        glyphs,
                        w,
                    ));
                }
                cur_run_font = Some(fid);
                cur_run_text.clear();
                cur_run_text.push(ch);
            }
        }
        if let Some(prev_fid) = cur_run_font
            && !cur_run_text.is_empty()
        {
            let (glyphs, w) =
                shape_svg_run(ctx.fonts, prev_fid, span.state.font_size, &cur_run_text);
            runs.push((
                prev_fid,
                span.state.font_size,
                fill_color,
                span.state.fill_opacity * span.state.opacity,
                glyphs,
                w,
            ));
        }
        let total_w: f32 = runs.iter().map(|r| r.5).sum();
        shaped_spans.push(ShapedSpan {
            x: cursor_x,
            y: cursor_y,
            runs,
            total_w,
            anchor: span.state.text_anchor,
        });
        cursor_x += total_w;
    }

    for sp in shaped_spans {
        let anchor_dx = match sp.anchor {
            TextAnchor::Start => 0.0,
            TextAnchor::Middle => -sp.total_w * 0.5,
            TextAnchor::End => -sp.total_w,
        };
        let mut rx = sp.x + anchor_dx;
        for (font_id, font_size, color, alpha, glyphs, w) in sp.runs {
            if !glyphs.is_empty() {
                if alpha < 1.0 - 1e-4 {
                    ctx.commands.push(SvgCommand::PushState);
                    ctx.commands.push(SvgCommand::SetOpacity {
                        fill_alpha: alpha,
                        stroke_alpha: alpha,
                    });
                }
                ctx.commands.push(SvgCommand::TextRun {
                    x: rx,
                    y: sp.y,
                    font_id,
                    font_size,
                    color,
                    glyphs,
                });
                if alpha < 1.0 - 1e-4 {
                    ctx.commands.push(SvgCommand::PopState);
                }
            }
            rx += w;
        }
    }

    Ok(())
}

fn collect_svg_text_recursive(elem: &SvgElement) -> String {
    let mut out = String::new();
    for ch in &elem.children {
        match ch {
            SvgChild::Text(t) => out.push_str(t),
            SvgChild::Element(sub) => out.push_str(&collect_svg_text_recursive(sub)),
        }
    }
    out
}

fn collapse_svg_whitespace(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut prev_ws = false;
    for ch in s.chars() {
        if ch.is_ascii_whitespace() {
            if !prev_ws {
                out.push(' ');
                prev_ws = true;
            }
        } else {
            out.push(ch);
            prev_ws = false;
        }
    }
    out.trim().to_string()
}

fn shape_svg_run(
    fonts: &FontCatalog,
    font_id: crate::fonts::FontId,
    font_size: f32,
    text: &str,
) -> (Vec<ShapedGlyph>, f32) {
    let Some(face) = fonts.get(font_id) else {
        return (Vec::new(), 0.0);
    };
    let shaper = harfrust::ShaperFont::new(face.skrifa_font());
    let mut buffer = harfrust::Buffer::new();
    buffer.push_str(text);
    buffer.set_direction(harfrust::Direction::LeftToRight);
    buffer.guess_segment_properties();
    let Ok(()) = harfrust::shape(&shaper, &mut buffer, harfrust::ShapeOptions::default()) else {
        return (Vec::new(), 0.0);
    };
    let infos = buffer.glyph_infos();
    let positions = buffer.glyph_positions();
    let scale = font_size / f32::from(face.units_per_em);
    let mut glyphs = Vec::with_capacity(infos.len());
    let mut total_w = 0.0f32;
    let mut i = 0usize;
    while i < infos.len() {
        let cluster_start = infos[i].cluster as usize;
        let mut group_end = i + 1;
        while group_end < infos.len() && infos[group_end].cluster as usize == cluster_start {
            group_end += 1;
        }
        let cluster_end = if group_end < infos.len() {
            (infos[group_end].cluster as usize).min(text.len())
        } else {
            text.len()
        };
        let cluster_str = text.get(cluster_start..cluster_end).unwrap_or("");
        let glyph_count = group_end - i;
        let cluster_chars: Vec<char> = cluster_str.chars().collect();
        for offset in 0..glyph_count {
            let idx = i + offset;
            let x_adv = positions[idx].x_advance as f32 * scale;
            let y_adv = positions[idx].y_advance as f32 * scale;
            let x_off = positions[idx].x_offset as f32 * scale;
            let y_off = positions[idx].y_offset as f32 * scale;
            total_w += x_adv;
            let unicode = if glyph_count == cluster_chars.len() {
                cluster_chars[offset].to_string()
            } else if offset == 0 {
                cluster_str.to_string()
            } else {
                String::new()
            };
            glyphs.push(ShapedGlyph {
                glyph_id: infos[idx].glyph_id as u16,
                x_advance_pt: x_adv,
                y_advance_pt: y_adv,
                x_offset_pt: x_off,
                y_offset_pt: y_off,
                unicode,
            });
        }
        i = group_end;
    }
    (glyphs, total_w)
}

fn resolve_stroke_color(
    spec: &SvgPaintSpec,
    current_color: Color,
    defs: &HashMap<String, SvgElement>,
) -> Option<Color> {
    match spec {
        SvgPaintSpec::None => None,
        SvgPaintSpec::CurrentColor => Some(current_color),
        SvgPaintSpec::Solid(c) => Some(*c),
        SvgPaintSpec::Url(id) => {
            // Fallback for stroke referencing a gradient: use first stop color.
            defs.get(id)
                .and_then(|d| {
                    collect_gradient_stops(d, current_color, defs)
                        .into_iter()
                        .next()
                })
                .map(|s| s.color)
        }
    }
}

fn resolve_paint(
    spec: &SvgPaintSpec,
    current_color: Color,
    bbox: [f32; 4],
    defs: &HashMap<String, SvgElement>,
) -> Option<VectorPaint> {
    match spec {
        SvgPaintSpec::None => None,
        SvgPaintSpec::CurrentColor => Some(VectorPaint::Solid(current_color)),
        SvgPaintSpec::Solid(c) => Some(VectorPaint::Solid(*c)),
        SvgPaintSpec::Url(id) => resolve_gradient_paint(id, current_color, bbox, defs),
    }
}

fn resolve_gradient_paint(
    id: &str,
    current_color: Color,
    bbox: [f32; 4],
    defs: &HashMap<String, SvgElement>,
) -> Option<VectorPaint> {
    let elem = defs.get(id)?;
    let stops = collect_gradient_stops(elem, current_color, defs);
    if stops.is_empty() {
        return None;
    }
    if stops.len() == 1 {
        return Some(VectorPaint::Solid(stops[0].color));
    }
    let object_bbox = !elem
        .attrs
        .get("gradientunits")
        .is_some_and(|v| v.trim().eq_ignore_ascii_case("userSpaceOnUse"));
    let transform = elem
        .attrs
        .get("gradienttransform")
        .map(|t| parse_transform_list(t))
        .unwrap_or(Transform2D::IDENTITY);

    match elem.tag.as_str() {
        "lineargradient" => {
            let x1 = grad_coord(elem, "x1", 0.0, bbox[2], object_bbox);
            let y1 = grad_coord(elem, "y1", 0.0, bbox[3], object_bbox);
            let x2 = grad_coord(
                elem,
                "x2",
                if object_bbox { 1.0 } else { bbox[2] },
                bbox[2],
                object_bbox,
            );
            let y2 = grad_coord(elem, "y2", 0.0, bbox[3], object_bbox);
            Some(VectorPaint::LinearGradient {
                x1,
                y1,
                x2,
                y2,
                object_bbox,
                transform,
                bbox,
                stops,
            })
        }
        "radialgradient" => {
            let cx = grad_coord(
                elem,
                "cx",
                if object_bbox { 0.5 } else { 0.0 },
                bbox[2],
                object_bbox,
            );
            let cy = grad_coord(
                elem,
                "cy",
                if object_bbox { 0.5 } else { 0.0 },
                bbox[3],
                object_bbox,
            );
            let r = grad_coord(
                elem,
                "r",
                if object_bbox { 0.5 } else { 0.0 },
                bbox[2].hypot(bbox[3]) / 2.0f32.sqrt(),
                object_bbox,
            );
            let fx = grad_coord(elem, "fx", cx, bbox[2], object_bbox);
            let fy = grad_coord(elem, "fy", cy, bbox[3], object_bbox);
            Some(VectorPaint::RadialGradient {
                cx,
                cy,
                r: r.max(1e-4),
                fx,
                fy,
                object_bbox,
                transform,
                bbox,
                stops,
            })
        }
        _ => None,
    }
}

fn grad_coord(
    elem: &SvgElement,
    attr: &str,
    default: f32,
    bbox_extent: f32,
    object_bbox: bool,
) -> f32 {
    let Some(raw) = elem.attrs.get(attr) else {
        return default;
    };
    let trimmed = raw.trim();
    if let Some(pct) = trimmed
        .strip_suffix('%')
        .and_then(|s| s.trim().parse::<f32>().ok())
    {
        if object_bbox {
            return pct / 100.0;
        }
        return bbox_extent * pct / 100.0;
    }
    trimmed.parse::<f32>().unwrap_or(default)
}

fn collect_gradient_stops(
    elem: &SvgElement,
    current_color: Color,
    defs: &HashMap<String, SvgElement>,
) -> Vec<GradientStop> {
    let mut visited = HashSet::new();
    let mut cur = Some(elem);
    let mut stop_nodes = Vec::new();
    while let Some(node) = cur {
        if let Some(id) = node.attrs.get("id")
            && !visited.insert(id.clone())
        {
            break;
        }
        let own_stops: Vec<&SvgElement> =
            node.child_elements().filter(|c| c.tag == "stop").collect();
        if !own_stops.is_empty() {
            stop_nodes = own_stops;
            break;
        }
        cur = node
            .attrs
            .get("href")
            .or_else(|| node.attrs.get("xlink:href"))
            .and_then(|h| h.strip_prefix('#'))
            .and_then(|id| defs.get(id));
    }

    let mut stops = Vec::new();
    let mut prev_offset = 0.0f32;
    for stop in stop_nodes {
        let mut offset = stop
            .attrs
            .get("offset")
            .and_then(|v| {
                let t = v.trim();
                if let Some(p) = t.strip_suffix('%') {
                    p.trim().parse::<f32>().ok().map(|x| x / 100.0)
                } else {
                    t.parse::<f32>().ok()
                }
            })
            .unwrap_or(0.0)
            .clamp(0.0, 1.0);
        if offset < prev_offset {
            offset = prev_offset;
        }
        prev_offset = offset;

        let mut color = Color::BLACK;
        let mut opacity = 1.0f32;
        let mut props: Vec<(String, String)> = stop
            .attrs
            .iter()
            .filter(|(k, _)| k.as_str() != "style")
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        if let Some(style_str) = stop.attrs.get("style") {
            for decl in style_str.split(';') {
                if let Some((k, v)) = decl.split_once(':') {
                    props.push((k.trim().to_ascii_lowercase(), v.trim().to_string()));
                }
            }
        }
        for (k, v) in props {
            match k.as_str() {
                "stop-color" => {
                    if v.trim().eq_ignore_ascii_case("currentColor") {
                        color = current_color;
                    } else if let Some(c) = parse_svg_color(&v) {
                        color = c;
                    }
                }
                "stop-opacity" => {
                    if let Ok(a) = v.trim().parse::<f32>() {
                        opacity = a.clamp(0.0, 1.0);
                    }
                }
                _ => {}
            }
        }
        stops.push(GradientStop {
            offset,
            color,
            opacity,
        });
    }
    stops
}

fn build_shape_segments(
    elem: &SvgElement,
    vb: [f32; 4],
) -> Result<Option<Vec<PathSegment>>, RenderError> {
    let segs = match elem.tag.as_str() {
        "rect" => {
            let x = attr_len(elem, "x", vb[2]).unwrap_or(0.0);
            let y = attr_len(elem, "y", vb[3]).unwrap_or(0.0);
            let w = attr_len(elem, "width", vb[2]).unwrap_or(0.0);
            let h = attr_len(elem, "height", vb[3]).unwrap_or(0.0);
            if w <= 0.0 || h <= 0.0 {
                return Ok(None);
            }
            let rx_raw = attr_len(elem, "rx", vb[2]);
            let ry_raw = attr_len(elem, "ry", vb[3]);
            let rx = rx_raw.or(ry_raw).unwrap_or(0.0).min(w * 0.5).max(0.0);
            let ry = ry_raw.or(rx_raw).unwrap_or(0.0).min(h * 0.5).max(0.0);
            build_rounded_rect_segments(x, y, w, h, rx, ry)
        }
        "circle" => {
            let cx = attr_len(elem, "cx", vb[2]).unwrap_or(0.0);
            let cy = attr_len(elem, "cy", vb[3]).unwrap_or(0.0);
            let r = attr_len(elem, "r", vb[2].hypot(vb[3]) / 2.0f32.sqrt()).unwrap_or(0.0);
            if r <= 0.0 {
                return Ok(None);
            }
            build_ellipse_segments(cx, cy, r, r)
        }
        "ellipse" => {
            let cx = attr_len(elem, "cx", vb[2]).unwrap_or(0.0);
            let cy = attr_len(elem, "cy", vb[3]).unwrap_or(0.0);
            let rx = attr_len(elem, "rx", vb[2]).unwrap_or(0.0);
            let ry = attr_len(elem, "ry", vb[3]).unwrap_or(0.0);
            if rx <= 0.0 || ry <= 0.0 {
                return Ok(None);
            }
            build_ellipse_segments(cx, cy, rx, ry)
        }
        "line" => {
            let x1 = attr_len(elem, "x1", vb[2]).unwrap_or(0.0);
            let y1 = attr_len(elem, "y1", vb[3]).unwrap_or(0.0);
            let x2 = attr_len(elem, "x2", vb[2]).unwrap_or(0.0);
            let y2 = attr_len(elem, "y2", vb[3]).unwrap_or(0.0);
            vec![PathSegment::MoveTo(x1, y1), PathSegment::LineTo(x2, y2)]
        }
        "polyline" | "polygon" => {
            let nums = elem
                .attrs
                .get("points")
                .map(|p| parse_number_list(p))
                .unwrap_or_default();
            if nums.len() < 2 {
                return Ok(None);
            }
            let mut segs = Vec::with_capacity(nums.len() / 2 + 1);
            for (idx, pair) in nums.chunks_exact(2).enumerate() {
                if idx == 0 {
                    segs.push(PathSegment::MoveTo(pair[0], pair[1]));
                } else {
                    segs.push(PathSegment::LineTo(pair[0], pair[1]));
                }
            }
            if elem.tag == "polygon" {
                segs.push(PathSegment::Close);
            }
            segs
        }
        "path" => {
            let Some(d) = elem.attrs.get("d") else {
                return Ok(None);
            };
            parse_svg_path(d)?
        }
        _ => return Ok(None),
    };
    Ok(Some(segs))
}

fn build_rounded_rect_segments(
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    rx: f32,
    ry: f32,
) -> Vec<PathSegment> {
    if rx <= 1e-4 || ry <= 1e-4 {
        return vec![
            PathSegment::MoveTo(x, y),
            PathSegment::LineTo(x + w, y),
            PathSegment::LineTo(x + w, y + h),
            PathSegment::LineTo(x, y + h),
            PathSegment::Close,
        ];
    }
    const KAPPA: f32 = 0.5522848;
    let kx = rx * KAPPA;
    let ky = ry * KAPPA;
    vec![
        PathSegment::MoveTo(x + rx, y),
        PathSegment::LineTo(x + w - rx, y),
        PathSegment::CurveTo(x + w - rx + kx, y, x + w, y + ry - ky, x + w, y + ry),
        PathSegment::LineTo(x + w, y + h - ry),
        PathSegment::CurveTo(
            x + w,
            y + h - ry + ky,
            x + w - rx + kx,
            y + h,
            x + w - rx,
            y + h,
        ),
        PathSegment::LineTo(x + rx, y + h),
        PathSegment::CurveTo(x + rx - kx, y + h, x, y + h - ry + ky, x, y + h - ry),
        PathSegment::LineTo(x, y + ry),
        PathSegment::CurveTo(x, y + ry - ky, x + rx - kx, y, x + rx, y),
        PathSegment::Close,
    ]
}

fn build_ellipse_segments(cx: f32, cy: f32, rx: f32, ry: f32) -> Vec<PathSegment> {
    const KAPPA: f32 = 0.5522848;
    let kx = rx * KAPPA;
    let ky = ry * KAPPA;
    vec![
        PathSegment::MoveTo(cx + rx, cy),
        PathSegment::CurveTo(cx + rx, cy + ky, cx + kx, cy + ry, cx, cy + ry),
        PathSegment::CurveTo(cx - kx, cy + ry, cx - rx, cy + ky, cx - rx, cy),
        PathSegment::CurveTo(cx - rx, cy - ky, cx - kx, cy - ry, cx, cy - ry),
        PathSegment::CurveTo(cx + kx, cy - ry, cx + rx, cy - ky, cx + rx, cy),
        PathSegment::Close,
    ]
}

fn transform_segments(segments: &mut [PathSegment], m: Transform2D) {
    for seg in segments {
        match seg {
            PathSegment::MoveTo(x, y) | PathSegment::LineTo(x, y) => {
                let (nx, ny) = m.apply(*x, *y);
                *x = nx;
                *y = ny;
            }
            PathSegment::CurveTo(x1, y1, x2, y2, x, y) => {
                let (nx1, ny1) = m.apply(*x1, *y1);
                let (nx2, ny2) = m.apply(*x2, *y2);
                let (nx, ny) = m.apply(*x, *y);
                *x1 = nx1;
                *y1 = ny1;
                *x2 = nx2;
                *y2 = ny2;
                *x = nx;
                *y = ny;
            }
            PathSegment::Close => {}
        }
    }
}

fn path_bbox(segments: &[PathSegment]) -> Option<[f32; 4]> {
    let mut min_x = f32::INFINITY;
    let mut min_y = f32::INFINITY;
    let mut max_x = f32::NEG_INFINITY;
    let mut max_y = f32::NEG_INFINITY;
    let mut include = |x: f32, y: f32| {
        min_x = min_x.min(x);
        min_y = min_y.min(y);
        max_x = max_x.max(x);
        max_y = max_y.max(y);
    };
    for seg in segments {
        match *seg {
            PathSegment::MoveTo(x, y) | PathSegment::LineTo(x, y) => include(x, y),
            PathSegment::CurveTo(x1, y1, x2, y2, x, y) => {
                include(x1, y1);
                include(x2, y2);
                include(x, y);
            }
            PathSegment::Close => {}
        }
    }
    if min_x.is_finite() {
        Some([min_x, min_y, max_x - min_x, max_y - min_y])
    } else {
        None
    }
}

/// Parses an SVG path data string (`d="..."`) into cubic Bézier / line / close segments.
pub fn parse_svg_path(d: &str) -> Result<Vec<PathSegment>, RenderError> {
    let mut parser = PathParser::new(d);
    let mut out = Vec::new();
    let mut cx = 0.0f32;
    let mut cy = 0.0f32;
    let mut sx = 0.0f32;
    let mut sy = 0.0f32;
    let mut last_cubic_ctrl: Option<(f32, f32)> = None;
    let mut last_quad_ctrl: Option<(f32, f32)> = None;
    let mut cmd: Option<u8> = None;

    loop {
        parser.skip_ws_comma();
        if parser.eof() {
            break;
        }
        if let Some(ch) = parser.peek_cmd() {
            cmd = Some(ch);
            parser.pos += 1;
        } else if cmd.is_none() {
            return Err(svg_xml_err("SVG path must start with a command letter"));
        }
        let active = cmd.unwrap();
        match active {
            b'Z' | b'z' => {
                out.push(PathSegment::Close);
                cx = sx;
                cy = sy;
                last_cubic_ctrl = None;
                last_quad_ctrl = None;
                cmd = None;
            }
            b'M' | b'm' => {
                let x = parser.read_number()?;
                let y = parser.read_number()?;
                if active == b'm' && !out.is_empty() {
                    cx += x;
                    cy += y;
                } else {
                    cx = x;
                    cy = y;
                }
                sx = cx;
                sy = cy;
                out.push(PathSegment::MoveTo(cx, cy));
                last_cubic_ctrl = None;
                last_quad_ctrl = None;
                // Subsequent implicit coordinate pairs after M/m are L/l per SVG spec.
                cmd = Some(if active == b'm' { b'l' } else { b'L' });
            }
            b'L' | b'l' => {
                let x = parser.read_number()?;
                let y = parser.read_number()?;
                if active == b'l' {
                    cx += x;
                    cy += y;
                } else {
                    cx = x;
                    cy = y;
                }
                out.push(PathSegment::LineTo(cx, cy));
                last_cubic_ctrl = None;
                last_quad_ctrl = None;
            }
            b'H' | b'h' => {
                let x = parser.read_number()?;
                cx = if active == b'h' { cx + x } else { x };
                out.push(PathSegment::LineTo(cx, cy));
                last_cubic_ctrl = None;
                last_quad_ctrl = None;
            }
            b'V' | b'v' => {
                let y = parser.read_number()?;
                cy = if active == b'v' { cy + y } else { y };
                out.push(PathSegment::LineTo(cx, cy));
                last_cubic_ctrl = None;
                last_quad_ctrl = None;
            }
            b'C' | b'c' => {
                let mut x1 = parser.read_number()?;
                let mut y1 = parser.read_number()?;
                let mut x2 = parser.read_number()?;
                let mut y2 = parser.read_number()?;
                let mut x = parser.read_number()?;
                let mut y = parser.read_number()?;
                if active == b'c' {
                    x1 += cx;
                    y1 += cy;
                    x2 += cx;
                    y2 += cy;
                    x += cx;
                    y += cy;
                }
                out.push(PathSegment::CurveTo(x1, y1, x2, y2, x, y));
                last_cubic_ctrl = Some((x2, y2));
                last_quad_ctrl = None;
                cx = x;
                cy = y;
            }
            b'S' | b's' => {
                let (x1, y1) = match last_cubic_ctrl {
                    Some((px, py)) => (2.0 * cx - px, 2.0 * cy - py),
                    None => (cx, cy),
                };
                let mut x2 = parser.read_number()?;
                let mut y2 = parser.read_number()?;
                let mut x = parser.read_number()?;
                let mut y = parser.read_number()?;
                if active == b's' {
                    x2 += cx;
                    y2 += cy;
                    x += cx;
                    y += cy;
                }
                out.push(PathSegment::CurveTo(x1, y1, x2, y2, x, y));
                last_cubic_ctrl = Some((x2, y2));
                last_quad_ctrl = None;
                cx = x;
                cy = y;
            }
            b'Q' | b'q' => {
                let mut qx = parser.read_number()?;
                let mut qy = parser.read_number()?;
                let mut x = parser.read_number()?;
                let mut y = parser.read_number()?;
                if active == b'q' {
                    qx += cx;
                    qy += cy;
                    x += cx;
                    y += cy;
                }
                let c1x = cx + (2.0 / 3.0) * (qx - cx);
                let c1y = cy + (2.0 / 3.0) * (qy - cy);
                let c2x = x + (2.0 / 3.0) * (qx - x);
                let c2y = y + (2.0 / 3.0) * (qy - y);
                out.push(PathSegment::CurveTo(c1x, c1y, c2x, c2y, x, y));
                last_quad_ctrl = Some((qx, qy));
                last_cubic_ctrl = None;
                cx = x;
                cy = y;
            }
            b'T' | b't' => {
                let (qx, qy) = match last_quad_ctrl {
                    Some((px, py)) => (2.0 * cx - px, 2.0 * cy - py),
                    None => (cx, cy),
                };
                let mut x = parser.read_number()?;
                let mut y = parser.read_number()?;
                if active == b't' {
                    x += cx;
                    y += cy;
                }
                let c1x = cx + (2.0 / 3.0) * (qx - cx);
                let c1y = cy + (2.0 / 3.0) * (qy - cy);
                let c2x = x + (2.0 / 3.0) * (qx - x);
                let c2y = y + (2.0 / 3.0) * (qy - y);
                out.push(PathSegment::CurveTo(c1x, c1y, c2x, c2y, x, y));
                last_quad_ctrl = Some((qx, qy));
                last_cubic_ctrl = None;
                cx = x;
                cy = y;
            }
            b'A' | b'a' => {
                let rx = parser.read_number()?;
                let ry = parser.read_number()?;
                let rot = parser.read_number()?;
                let large_arc = parser.read_flag()?;
                let sweep = parser.read_flag()?;
                let mut x = parser.read_number()?;
                let mut y = parser.read_number()?;
                if active == b'a' {
                    x += cx;
                    y += cy;
                }
                arc_to_cubic_beziers(cx, cy, rx, ry, rot, large_arc, sweep, x, y, &mut out);
                last_cubic_ctrl = None;
                last_quad_ctrl = None;
                cx = x;
                cy = y;
            }
            other => {
                return Err(svg_xml_err(&format!(
                    "unsupported SVG path command '{}'",
                    other as char
                )));
            }
        }
    }
    Ok(out)
}

#[allow(clippy::too_many_arguments)]
fn arc_to_cubic_beziers(
    x1: f32,
    y1: f32,
    rx_in: f32,
    ry_in: f32,
    angle_deg: f32,
    large_arc: bool,
    sweep: bool,
    x2: f32,
    y2: f32,
    out: &mut Vec<PathSegment>,
) {
    if (x1 - x2).abs() < 1e-6 && (y1 - y2).abs() < 1e-6 {
        return;
    }
    let mut rx = rx_in.abs();
    let mut ry = ry_in.abs();
    if rx < 1e-6 || ry < 1e-6 {
        out.push(PathSegment::LineTo(x2, y2));
        return;
    }
    let phi = angle_deg * PI / 180.0;
    let (sin_phi, cos_phi) = phi.sin_cos();
    let dx2 = (x1 - x2) * 0.5;
    let dy2 = (y1 - y2) * 0.5;
    let x1p = cos_phi * dx2 + sin_phi * dy2;
    let y1p = -sin_phi * dx2 + cos_phi * dy2;

    let rx_sq = rx * rx;
    let ry_sq = ry * ry;
    let x1p_sq = x1p * x1p;
    let y1p_sq = y1p * y1p;
    let lambda = x1p_sq / rx_sq + y1p_sq / ry_sq;
    if lambda > 1.0 {
        let s = lambda.sqrt();
        rx *= s;
        ry *= s;
    }
    let rx_sq = rx * rx;
    let ry_sq = ry * ry;
    let num = (rx_sq * ry_sq - rx_sq * y1p_sq - ry_sq * x1p_sq).max(0.0);
    let den = (rx_sq * y1p_sq + ry_sq * x1p_sq).max(1e-9);
    let sign = if large_arc == sweep { -1.0 } else { 1.0 };
    let factor = sign * (num / den).sqrt();
    let cxp = factor * (rx * y1p / ry);
    let cyp = factor * (-ry * x1p / rx);

    let cx = cos_phi * cxp - sin_phi * cyp + (x1 + x2) * 0.5;
    let cy = sin_phi * cxp + cos_phi * cyp + (y1 + y2) * 0.5;

    let vec_angle = |ux: f32, uy: f32, vx: f32, vy: f32| -> f32 {
        let dot = ux * vx + uy * vy;
        let len = ((ux * ux + uy * uy) * (vx * vx + vy * vy)).sqrt().max(1e-9);
        let cos_a = (dot / len).clamp(-1.0, 1.0);
        let a = cos_a.acos();
        if ux * vy - uy * vx < 0.0 { -a } else { a }
    };

    let ux = (x1p - cxp) / rx;
    let uy = (y1p - cyp) / ry;
    let vx = (-x1p - cxp) / rx;
    let vy = (-y1p - cyp) / ry;

    let theta1 = vec_angle(1.0, 0.0, ux, uy);
    let mut dtheta = vec_angle(ux, uy, vx, vy);
    if !sweep && dtheta > 0.0 {
        dtheta -= 2.0 * PI;
    } else if sweep && dtheta < 0.0 {
        dtheta += 2.0 * PI;
    }

    let segments = ((dtheta.abs() / (PI * 0.5)).ceil() as usize).max(1);
    let delta = dtheta / segments as f32;
    let t = (4.0 / 3.0) * (delta * 0.25).tan();

    for i in 0..segments {
        let a1 = theta1 + delta * i as f32;
        let a2 = a1 + delta;
        let (s1, c1) = a1.sin_cos();
        let (s2, c2) = a2.sin_cos();

        let p1x = c1 - t * s1;
        let p1y = s1 + t * c1;
        let p2x = c2 + t * s2;
        let p2y = s2 - t * c2;

        let map_pt = |px: f32, py: f32| -> (f32, f32) {
            let ex = rx * px;
            let ey = ry * py;
            (
                cos_phi * ex - sin_phi * ey + cx,
                sin_phi * ex + cos_phi * ey + cy,
            )
        };
        let (q1x, q1y) = map_pt(p1x, p1y);
        let (q2x, q2y) = map_pt(p2x, p2y);
        let (ex, ey) = map_pt(c2, s2);
        out.push(PathSegment::CurveTo(q1x, q1y, q2x, q2y, ex, ey));
    }
}

struct PathParser<'a> {
    src: &'a str,
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> PathParser<'a> {
    fn new(src: &'a str) -> Self {
        Self {
            src,
            bytes: src.as_bytes(),
            pos: 0,
        }
    }

    fn eof(&self) -> bool {
        self.pos >= self.bytes.len()
    }

    fn skip_ws_comma(&mut self) {
        while self.pos < self.bytes.len()
            && (self.bytes[self.pos].is_ascii_whitespace() || self.bytes[self.pos] == b',')
        {
            self.pos += 1;
        }
    }

    fn peek_cmd(&self) -> Option<u8> {
        let b = *self.bytes.get(self.pos)?;
        if matches!(
            b,
            b'M' | b'm'
                | b'L'
                | b'l'
                | b'H'
                | b'h'
                | b'V'
                | b'v'
                | b'C'
                | b'c'
                | b'S'
                | b's'
                | b'Q'
                | b'q'
                | b'T'
                | b't'
                | b'A'
                | b'a'
                | b'Z'
                | b'z'
        ) {
            Some(b)
        } else {
            None
        }
    }

    fn read_flag(&mut self) -> Result<bool, RenderError> {
        self.skip_ws_comma();
        let b = *self
            .bytes
            .get(self.pos)
            .ok_or_else(|| svg_xml_err("unexpected end of SVG arc flag"))?;
        match b {
            b'0' => {
                self.pos += 1;
                Ok(false)
            }
            b'1' => {
                self.pos += 1;
                Ok(true)
            }
            _ => Err(svg_xml_err("invalid SVG arc flag")),
        }
    }

    fn read_number(&mut self) -> Result<f32, RenderError> {
        self.skip_ws_comma();
        let start = self.pos;
        if self.pos < self.bytes.len() && matches!(self.bytes[self.pos], b'+' | b'-') {
            self.pos += 1;
        }
        let mut seen_dot = false;
        let mut seen_digit = false;
        while self.pos < self.bytes.len() {
            let b = self.bytes[self.pos];
            if b.is_ascii_digit() {
                seen_digit = true;
                self.pos += 1;
            } else if b == b'.' && !seen_dot {
                seen_dot = true;
                self.pos += 1;
            } else {
                break;
            }
        }
        if seen_digit && self.pos < self.bytes.len() && matches!(self.bytes[self.pos], b'e' | b'E')
        {
            let exp_start = self.pos;
            self.pos += 1;
            if self.pos < self.bytes.len() && matches!(self.bytes[self.pos], b'+' | b'-') {
                self.pos += 1;
            }
            let mut exp_digits = false;
            while self.pos < self.bytes.len() && self.bytes[self.pos].is_ascii_digit() {
                exp_digits = true;
                self.pos += 1;
            }
            if !exp_digits {
                self.pos = exp_start;
            }
        }
        if !seen_digit {
            return Err(svg_xml_err("expected number in SVG path"));
        }
        self.src[start..self.pos]
            .parse::<f32>()
            .map_err(|_| svg_xml_err("invalid float in SVG path"))
    }
}

/// Parses an SVG `transform="..."` attribute list into a single composed [`Transform2D`].
pub fn parse_transform_list(input: &str) -> Transform2D {
    let mut acc = Transform2D::IDENTITY;
    let mut rest = input.trim();
    while !rest.is_empty() {
        let Some(open) = rest.find('(') else {
            break;
        };
        let Some(close) = rest[open + 1..].find(')') else {
            break;
        };
        let func = rest[..open].trim().to_ascii_lowercase();
        let args = parse_number_list(&rest[open + 1..open + 1 + close]);
        let next = match func.as_str() {
            "matrix" if args.len() == 6 => {
                Transform2D([args[0], args[1], args[2], args[3], args[4], args[5]])
            }
            "translate" if !args.is_empty() => {
                Transform2D::translate(args[0], args.get(1).copied().unwrap_or(0.0))
            }
            "scale" if !args.is_empty() => {
                Transform2D::scale(args[0], args.get(1).copied().unwrap_or(args[0]))
            }
            "rotate" if !args.is_empty() => {
                let r = Transform2D::rotate(args[0]);
                if args.len() >= 3 {
                    Transform2D::translate(args[1], args[2])
                        .concat(r)
                        .concat(Transform2D::translate(-args[1], -args[2]))
                } else {
                    r
                }
            }
            "skewx" if !args.is_empty() => {
                Transform2D([1.0, 0.0, (args[0] * PI / 180.0).tan(), 1.0, 0.0, 0.0])
            }
            "skewy" if !args.is_empty() => {
                Transform2D([1.0, (args[0] * PI / 180.0).tan(), 0.0, 1.0, 0.0, 0.0])
            }
            _ => Transform2D::IDENTITY,
        };
        acc = acc.concat(next);
        rest = rest[open + 1 + close + 1..]
            .trim_start_matches(|c: char| c.is_ascii_whitespace() || c == ',');
    }
    acc
}

fn parse_number_list(s: &str) -> Vec<f32> {
    s.split(|c: char| c.is_ascii_whitespace() || c == ',')
        .filter(|tok| !tok.is_empty())
        .filter_map(|tok| tok.parse::<f32>().ok())
        .filter(|v| v.is_finite())
        .collect()
}

fn attr_len(elem: &SvgElement, attr: &str, pct_base: f32) -> Option<f32> {
    elem.attrs
        .get(attr)
        .and_then(|v| parse_svg_length(v, pct_base))
}

fn parse_svg_viewport_length(val: &str) -> Option<f32> {
    let lower = val.trim().to_ascii_lowercase();
    if lower.is_empty() || lower.ends_with('%') {
        return None;
    }
    if lower.ends_with("pt")
        || lower.ends_with("px")
        || lower.ends_with("mm")
        || lower.ends_with("cm")
        || lower.ends_with("in")
    {
        parse_svg_length(&lower, 0.0)
    } else {
        lower
            .parse::<f32>()
            .ok()
            .filter(|v| v.is_finite())
            .map(|px| px * 0.75)
    }
}

fn parse_svg_length(val: &str, pct_base: f32) -> Option<f32> {
    let lower = val.trim().to_ascii_lowercase();
    if lower.is_empty() {
        return None;
    }
    let v = if let Some(n) = lower.strip_suffix("pt") {
        n.trim().parse::<f32>().ok()
    } else if let Some(n) = lower.strip_suffix("px") {
        n.trim().parse::<f32>().ok().map(|x| x * 0.75)
    } else if let Some(n) = lower.strip_suffix("mm") {
        n.trim().parse::<f32>().ok().map(|x| x * 72.0 / 25.4)
    } else if let Some(n) = lower.strip_suffix("cm") {
        n.trim().parse::<f32>().ok().map(|x| x * 72.0 / 2.54)
    } else if let Some(n) = lower.strip_suffix("in") {
        n.trim().parse::<f32>().ok().map(|x| x * 72.0)
    } else if let Some(n) = lower.strip_suffix('%') {
        n.trim().parse::<f32>().ok().map(|p| pct_base * p / 100.0)
    } else {
        lower.parse::<f32>().ok()
    };
    v.filter(|x| x.is_finite())
}

fn parse_svg_font_size(val: &str, parent_size: f32) -> Option<f32> {
    let lower = val.trim().to_ascii_lowercase();
    if let Some(em) = lower
        .strip_suffix("em")
        .and_then(|s| s.trim().parse::<f32>().ok())
    {
        return Some(parent_size * em);
    }
    parse_svg_length(&lower, parent_size)
}

fn extract_url_fragment(val: &str) -> Option<String> {
    let trimmed = val.trim();
    let lower = trimmed.to_ascii_lowercase();
    let pos = lower.find("url(")?;
    let rest = &trimmed[pos + 4..];
    let end = rest.find(')')?;
    let inner = rest[..end].trim().trim_matches(['\'', '"']);
    inner.strip_prefix('#').map(str::to_string)
}

fn parse_svg_paint(raw: &str) -> Option<SvgPaintSpec> {
    let trimmed = raw.trim();
    if trimmed.eq_ignore_ascii_case("none") || trimmed.eq_ignore_ascii_case("transparent") {
        return Some(SvgPaintSpec::None);
    }
    if trimmed.eq_ignore_ascii_case("currentColor") {
        return Some(SvgPaintSpec::CurrentColor);
    }
    if let Some(id) = extract_url_fragment(trimmed) {
        return Some(SvgPaintSpec::Url(id));
    }
    parse_svg_color(trimmed).map(SvgPaintSpec::Solid)
}

fn parse_svg_color(raw: &str) -> Option<Color> {
    let lower = raw.trim().to_ascii_lowercase();
    if let Some(hex) = lower.strip_prefix('#') {
        if hex.len() == 3 {
            let r = u8::from_str_radix(&hex[0..1], 16).ok()? * 17;
            let g = u8::from_str_radix(&hex[1..2], 16).ok()? * 17;
            let b = u8::from_str_radix(&hex[2..3], 16).ok()? * 17;
            return Some(Color {
                r: f32::from(r) / 255.0,
                g: f32::from(g) / 255.0,
                b: f32::from(b) / 255.0,
            });
        }
        if hex.len() == 6 {
            let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
            let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
            let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
            return Some(Color {
                r: f32::from(r) / 255.0,
                g: f32::from(g) / 255.0,
                b: f32::from(b) / 255.0,
            });
        }
        return None;
    }
    if let Some(inner) = lower.strip_prefix("rgb(").and_then(|s| s.strip_suffix(')')) {
        let parts: Vec<&str> = inner.split(',').collect();
        if parts.len() == 3 {
            let r = parts[0].trim().parse::<u8>().ok()?;
            let g = parts[1].trim().parse::<u8>().ok()?;
            let b = parts[2].trim().parse::<u8>().ok()?;
            return Some(Color {
                r: f32::from(r) / 255.0,
                g: f32::from(g) / 255.0,
                b: f32::from(b) / 255.0,
            });
        }
        return None;
    }
    match lower.as_str() {
        "black" => Some(Color::BLACK),
        "white" => Some(Color::WHITE),
        "red" => Some(Color {
            r: 1.0,
            g: 0.0,
            b: 0.0,
        }),
        "green" => Some(Color {
            r: 0.0,
            g: 128.0 / 255.0,
            b: 0.0,
        }),
        "blue" => Some(Color {
            r: 0.0,
            g: 0.0,
            b: 1.0,
        }),
        "gray" | "grey" => Some(Color {
            r: 128.0 / 255.0,
            g: 128.0 / 255.0,
            b: 128.0 / 255.0,
        }),
        "silver" => Some(Color {
            r: 192.0 / 255.0,
            g: 192.0 / 255.0,
            b: 192.0 / 255.0,
        }),
        "navy" => Some(Color {
            r: 0.0,
            g: 0.0,
            b: 128.0 / 255.0,
        }),
        "yellow" => Some(Color {
            r: 1.0,
            g: 1.0,
            b: 0.0,
        }),
        "orange" => Some(Color {
            r: 1.0,
            g: 165.0 / 255.0,
            b: 0.0,
        }),
        "purple" => Some(Color {
            r: 128.0 / 255.0,
            g: 0.0,
            b: 128.0 / 255.0,
        }),
        "teal" => Some(Color {
            r: 0.0,
            g: 128.0 / 255.0,
            b: 128.0 / 255.0,
        }),
        "cyan" | "aqua" => Some(Color {
            r: 0.0,
            g: 1.0,
            b: 1.0,
        }),
        "magenta" | "fuchsia" => Some(Color {
            r: 1.0,
            g: 0.0,
            b: 1.0,
        }),
        "lime" => Some(Color {
            r: 0.0,
            g: 1.0,
            b: 0.0,
        }),
        "maroon" => Some(Color {
            r: 128.0 / 255.0,
            g: 0.0,
            b: 0.0,
        }),
        "olive" => Some(Color {
            r: 128.0 / 255.0,
            g: 128.0 / 255.0,
            b: 0.0,
        }),
        _ => None,
    }
}
