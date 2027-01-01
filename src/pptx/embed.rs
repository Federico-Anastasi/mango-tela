//! The fonts of a deck inside the package, as PowerPoint embeds them: a list in the presentation, and for each face
//! a `.fntdata` part holding the font file in an Embedded OpenType wrapper.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use ttf_parser::{Face as Parsed, Permissions, Tag};

use super::text::Faces;
use super::{esc, rel, Part, Rel};
use crate::Diagnostic;

/// What the presentation says about its fonts: the attribute that turns embedding on, the list, the relationships to
/// the font parts and the parts.
#[derive(Default)]
pub(super) struct Embedded {
    pub(super) attributes: &'static str,
    pub(super) list: String,
    pub(super) rels: Vec<Rel>,
    pub(super) parts: Vec<Part>,
}

/// The four places a typeface has for its faces, in the order the schema lists them.
const SLOTS: [&str; 4] = ["regular", "bold", "italic", "boldItalic"];

/// Embeds the faces the deck uses, each once. Relationship ids start at `first_id`. A face PowerPoint cannot embed
/// (outlines it does not read, a licence that forbids it) is left out and said.
pub(super) fn fonts(faces: &Faces, first_id: usize, warnings: &mut Vec<Diagnostic>) -> Embedded {
    let mut typefaces: BTreeMap<String, BTreeMap<usize, Vec<u8>>> = BTreeMap::new();
    let mut panoses: BTreeMap<String, String> = BTreeMap::new();
    for used in faces.used() {
        let face = &faces.fonts().faces[&used.id];
        let slot = usize::from(used.bold) + 2 * usize::from(used.italic);
        let slots = typefaces.entry(used.name.clone()).or_default();
        if slots.contains_key(&slot) {
            continue;
        }
        match wrap((*face.data).as_ref(), face.index, face.weight, face.italic, &used.name) {
            Ok((eot, panose)) => {
                panoses.entry(used.name.clone()).or_insert(panose);
                slots.insert(slot, eot);
            }
            Err(why) => warnings.push(Diagnostic::warning(1, format!("the font \"{}\" is not embedded: {why}", used.name))),
        }
    }
    let mut out = Embedded::default();
    for (name, slots) in typefaces.into_iter().filter(|(_, s)| !s.is_empty()) {
        let panose = panoses.get(&name).filter(|p| p.as_str() != "00000000000000000000").map(|p| format!(r#" panose="{p}""#)).unwrap_or_default();
        let _ = write!(out.list, r#"<p:embeddedFont><p:font typeface="{}"{panose} charset="0"/>"#, esc(&name));
        for (slot, data) in slots {
            let n = out.parts.len() + 1;
            let id = format!("rId{}", first_id + n - 1);
            let _ = write!(out.list, r#"<p:{tag} r:id="{id}"/>"#, tag = SLOTS[slot]);
            out.rels.push(rel(id, "font", format!("fonts/font{n}.fntdata")));
            out.parts.push(Part { name: format!("ppt/fonts/font{n}.fntdata"), kind: "", data });
        }
        out.list.push_str("</p:embeddedFont>");
    }
    if !out.parts.is_empty() {
        out.attributes = r#" embedTrueTypeFonts="1""#;
        out.list = format!("<p:embeddedFontLst>{}</p:embeddedFontLst>", out.list);
    }
    out
}

/// The font file as an Embedded OpenType file, version 2.2, with the font data as it is: not compressed, not
/// encrypted, not cut down. With it, the PANOSE classification as hexadecimal.
fn wrap(font: &[u8], index: u32, weight: u16, italic: bool, name: &str) -> Result<(Vec<u8>, String), String> {
    if font.starts_with(b"ttcf") {
        return Err(String::from("it comes in a font collection"));
    }
    let face = Parsed::parse(font, index).map_err(|e| format!("it cannot be read: {e}"))?;
    let raw = face.raw_face();
    if raw.table(Tag::from_bytes(b"glyf")).is_none() {
        return Err(String::from("PowerPoint embeds TrueType outlines, and this font has PostScript ones"));
    }
    if matches!(face.permissions(), Some(Permissions::Restricted)) {
        return Err(String::from("its licence does not allow it"));
    }
    let os2 = raw.table(Tag::from_bytes(b"OS/2")).unwrap_or_default();
    let head = raw.table(Tag::from_bytes(b"head")).unwrap_or_default();
    let u16_at = |t: &[u8], at: usize| t.get(at..at + 2).map_or(0, |b| u16::from_be_bytes([b[0], b[1]]));
    let u32_at = |t: &[u8], at: usize| t.get(at..at + 4).map_or(0, |b| u32::from_be_bytes([b[0], b[1], b[2], b[3]]));
    let panose = os2.get(32..42).unwrap_or(&[0; 10]).to_vec();
    let text = |id: u16| face.names().into_iter().find(|n| n.name_id == id && n.is_unicode()).and_then(|n| n.to_string()).unwrap_or_default();
    let names: Vec<Vec<u8>> = [ttf_parser::name_id::FAMILY, ttf_parser::name_id::SUBFAMILY, ttf_parser::name_id::VERSION, ttf_parser::name_id::FULL_NAME]
        .into_iter()
        .map(|id| match text(id) {
            t if id == ttf_parser::name_id::FAMILY && t.is_empty() => name.to_string(),
            t => t,
        })
        .map(|t| t.encode_utf16().flat_map(u16::to_le_bytes).collect())
        .collect();

    let mut eot = Vec::with_capacity(font.len() + 512);
    eot.extend([0; 4]);
    eot.extend((font.len() as u32).to_le_bytes());
    eot.extend(0x0002_0002u32.to_le_bytes());
    eot.extend(0u32.to_le_bytes());
    eot.extend(&panose);
    eot.push(0);
    eot.push(if italic { 0xFF } else { 0 });
    eot.extend(u32::from(weight).to_le_bytes());
    eot.extend(u16_at(os2, 8).to_le_bytes());
    eot.extend(0x504Cu16.to_le_bytes());
    for at in [42, 46, 50, 54] {
        eot.extend(u32_at(os2, at).to_le_bytes());
    }
    let has_code_pages = u16_at(os2, 0) >= 1;
    for at in [78, 82] {
        eot.extend(if has_code_pages { u32_at(os2, at) } else { 0 }.to_le_bytes());
    }
    eot.extend(u32_at(head, 8).to_le_bytes());
    eot.extend([0; 16]);
    // Each name has its padding before it, the first one included: one field more and PowerPoint reads an empty family
    // name, says the font is embedded and draws another.
    for n in &names {
        eot.extend(0u16.to_le_bytes());
        eot.extend((n.len() as u16).to_le_bytes());
        eot.extend(n);
    }
    // The root string is empty: no page is named to show the font on. Then its checksum, the code page of the font
    // for private characters, its padding and size fields, and the private font, which there is none of.
    eot.extend(0u16.to_le_bytes());
    eot.extend(0u16.to_le_bytes());
    eot.extend(0x5047_5342u32.to_le_bytes());
    eot.extend(0u32.to_le_bytes());
    eot.extend(0u16.to_le_bytes());
    eot.extend(0u16.to_le_bytes());
    eot.extend(0u32.to_le_bytes());
    eot.extend(0u32.to_le_bytes());
    eot.extend(font);
    let size = eot.len() as u32;
    eot[..4].copy_from_slice(&size.to_le_bytes());
    Ok((eot, panose.iter().map(|b| format!("{b:02X}")).collect()))
}
