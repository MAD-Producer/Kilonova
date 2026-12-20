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

pub fn token_ranges(line:&str,unit:&str)->Vec<std::ops::Range<usize>>{
    let mut tokens=Vec::new();
    let mut start=None;
    let mut len=0;
    for (i,c) in line.chars().enumerate(){
        len=i+1;
        if c.is_whitespace(){
            if let Some(first)=start.take(){tokens.push(first..i);}
        }else if unit=="character" {tokens.push(i..i+1);}
        else {start.get_or_insert(i);}
    }
    if let Some(first)=start {tokens.push(first..len);}
    if unit=="line" && !tokens.is_empty(){return vec![0..len];}
    tokens
}

pub fn instance_count(text:&str,unit:&str,alphabet:&str)->Option<usize>{
    let limit=if unit=="line" {4096} else {MAX_CHARS};
    if !matches!(unit,"character"|"word"|"line") || text.chars().count()>limit ||
        text.chars().any(|c|c!='\n'&&c.is_control()) || alphabet.chars().any(char::is_control) ||
        !(1..=128).contains(&alphabet.chars().count()) {return None;}
    let mut count=0;
    for line in text.split('\n'){
        if line.chars().count()>MAX_CHARS {return None;}
        count+=token_ranges(line,unit).len();
        if count>MAX_CHARS {return None;}
    }
    Some(count)
}

pub(crate) fn validate(node: &Node, atlas: &GraphImage) -> Result<()> {
    let (text, font, indexed) = match &node.operation {
        NodeOp::Text { text, font, .. } => (text, font, false),
        NodeOp::InstanceText {text,font,unit,alphabet,..} => {
            let count=instance_count(text,unit,alphabet);
            if count.is_none() || font.trim().is_empty() || font.len()>256 || font.chars().any(char::is_control) ||
                atlas.width()< (count.unwrap()+alphabet.chars().count()) as u32 || atlas.height()<CELL+4 {
                return Err(Error::invalid(ErrorCode::InvalidValue,Some(&node.id),Some("text"),"invalid text instance layout"));
            }
            return Ok(());
        }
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
