use crate::{Error, ErrorCode, GraphImage, Node, NodeOp, Result, TextAlign};

pub const EM: u32 = 96;
pub const PAD: u32 = 40;
pub const CELL: u32 = EM + PAD * 2;
pub const MAX_CHARS: usize = 256;
pub const MAX_WIDTH: u32 = 8192;

pub fn grid(count: usize) -> (u32, u32) {
    let n = count.clamp(1, MAX_CHARS) as u32;
    let columns = (n as f32).sqrt().ceil() as u32;
    (columns, n.div_ceil(columns))
}

pub(crate) fn validate(node: &Node, atlas: &GraphImage) -> Result<()> {
    let (text, font, indexed) = match &node.operation {
        NodeOp::Text { text, font, .. } => (text, font, false),
        NodeOp::GlyphAt { text, font, .. } => (text, font, true),
        _ => return Ok(()),
    };
    let count = text.chars().count();
    let invalid = |field, cause| {
        Error::invalid(ErrorCode::InvalidValue, Some(&node.id), Some(field), cause)
    };
    if count > MAX_CHARS || text.chars().any(char::is_control) {
        return Err(invalid("text", "expected up to 256 single-line Unicode scalars"));
    }
    if font.trim().is_empty() || font.len() > 256 || font.chars().any(char::is_control) {
        return Err(invalid("font", "invalid font family"));
    }
    let valid = if indexed {
        let (columns, rows) = grid(count);
        atlas.width() == columns * CELL && atlas.height() == rows * CELL
    } else {
        atlas.height() == CELL && (PAD * 2..=MAX_WIDTH).contains(&atlas.width())
    };
    if !valid {
        return Err(invalid("image", "incorrect text atlas dimensions"));
    }
    Ok(())
}

pub(crate) fn distance_expression(
    node: &Node,
    atlas: &GraphImage,
    position: &str,
    center: &str,
    size: &str,
    index: Option<&str>,
) -> String {
    let w = atlas.width();
    let h = atlas.height();
    let (count, shift) = match &node.operation {
        NodeOp::GlyphAt { text, .. } => (text.chars().count().max(1), 0.),
        NodeOp::Text { align, .. } => {
            let extent = (w as f32) * 0.5 - PAD as f32;
            (1, match align {
                TextAlign::Left => -extent,
                TextAlign::Center => 0.,
                TextAlign::Right => extent,
            })
        }
        _ => unreachable!(),
    };
    let columns = if index.is_some() { w / CELL } else { 1 };
    let index = index.unwrap_or("0.0");
    let id = atlas.id();
    let uv = format!(
        "ng_glyph_uv({position}-{center},{size},{index},{count}.0,{columns}.0,vec2<f32>({w}.0,{h}.0),{shift:?})"
    );
    format!("ng_glyph_distance(ng_image_{id}({uv}).a,{size})")
}
