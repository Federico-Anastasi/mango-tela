//! What the editor and the agents' commands ask of the compiler, answered as JSON: the same words whether they come
//! over the editor's server, from the command line or from the WebAssembly module.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use serde_json::{Value, json};

use crate::fonts::FontSet;
use crate::{Diagnostic, Files, edit, props, score};

/// A file of a folder; `version` is new each time the file is stored, so a page reloads a changed image.
#[derive(Clone, PartialEq)]
pub struct Stored {
    pub data: Arc<[u8]>,
    pub version: u64,
}

static VERSIONS: AtomicU64 = AtomicU64::new(1);

pub fn stored(data: Vec<u8>) -> Stored {
    Stored { data: Arc::from(data), version: VERSIONS.fetch_add(1, Ordering::Relaxed) }
}

/// The files seen from a deck: paths are relative to the deck's own folder.
pub struct DeckFiles {
    pub files: BTreeMap<String, Stored>,
    pub base: String,
}

impl DeckFiles {
    /// The files of a folder, seen from the deck at `path` (its path from the folder).
    pub fn of(files: BTreeMap<String, Stored>, path: &str) -> Self {
        Self { files, base: path.rsplit_once('/').map_or(String::new(), |(d, _)| d.to_string()) }
    }

    fn full(&self, path: &str) -> String {
        if self.base.is_empty() { path.to_string() } else { format!("{}/{path}", self.base) }
    }

    /// Where the page finds an image the deck names.
    pub fn href(&self, path: &str) -> String {
        let full = self.full(path);
        let version = self.files.get(&full).map_or(0, |f| f.version);
        format!("/file?path={}&v={version}", percent_encode(&full))
    }
}

impl Files for DeckFiles {
    fn read(&self, path: &str) -> Option<Arc<[u8]>> {
        self.files.get(&self.full(path)).map(|f| f.data.clone())
    }
}

pub fn percent_encode(s: &str) -> String {
    s.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_./".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

fn hex(c: crate::eval::Rgba) -> String {
    if c[3] == 255 { format!("#{:02X}{:02X}{:02X}", c[0], c[1], c[2]) } else { format!("#{:02X}{:02X}{:02X}{:02X}", c[0], c[1], c[2], c[3]) }
}

/// The deck compiled for the editor: each page as SVG with the boxes and texts a gesture can pick, the diagnostics,
/// the definitions and the colours the deck names.
pub fn compile_json(files: &DeckFiles, fonts: &mut FontSet, source: &str) -> String {
    let c = crate::compile(source, files, fonts);
    let broken = |line: usize| json!({ "svg": "", "line": line, "notes": [], "boxes": [], "texts": [], "broken": true });
    let mut missing = c.missing.iter().peekable();
    let mut pages = Vec::new();
    for (i, p) in c.pages.iter().enumerate() {
        while let Some(&(_, line)) = missing.next_if(|(at, _)| *at == i) {
            pages.push(broken(line));
        }
        let (picks, words) = p.outline();
        let boxes: Vec<_> = picks.iter().map(|b| json!({ "line": b.line, "kind": b.kind, "box": [b.bounds.0, b.bounds.1, b.bounds.2, b.bounds.3], "parent": b.parent })).collect();
        let texts: Vec<_> = words.iter().map(|t| json!({ "line": t.line, "box": [t.bounds.0, t.bounds.1, t.bounds.2, t.bounds.3], "text": t.text })).collect();
        let svg = crate::svg::page(p, fonts, &format!("s{i}-"), &|img| files.href(img));
        pages.push(json!({ "svg": svg, "line": picks.first().map(|b| b.line), "notes": p.notes, "boxes": boxes, "texts": texts, "broken": false }));
    }
    pages.extend(missing.map(|&(_, line)| broken(line)));
    let diags: Vec<_> = c.diagnostics.iter().map(|d| json!({ "line": d.line, "message": d.message, "warning": d.warning })).collect();
    let defs: Vec<_> = c
        .defs
        .iter()
        .map(|d| json!({ "name": d.name, "params": d.params.iter().map(|(n, default)| json!({ "name": n, "default": default })).collect::<Vec<_>>(), "file": d.file, "line": d.line, "content": d.takes_content, "slide": d.makes_slide }))
        .collect();
    let palette: Vec<_> = c.palette.iter().map(|(n, col)| json!({ "name": n, "color": hex(*col) })).collect();
    json!({ "width": c.pages.first().map(|p| p.width), "height": c.pages.first().map(|p| p.height), "pages": pages, "diagnostics": diags, "defs": defs, "palette": palette }).to_string()
}

/// The number and text of the line a message is about: in the deck, or in the library the message names.
pub fn code(source: &str, files: &dyn Files, d: &Diagnostic) -> Option<(usize, String)> {
    let (mut text, mut no, mut rest) = (source.to_string(), d.line, d.message.as_str());
    while let Some(after) = rest.strip_prefix("in \"") {
        let (path, tail) = after.split_once("\", line ")?;
        let (n, tail) = tail.split_once(": ")?;
        text = String::from_utf8(files.read(path)?.to_vec()).ok()?;
        no = n.parse().ok()?;
        rest = tail;
    }
    let line = text.lines().nth(no.checked_sub(1)?)?;
    Some((no, line.strip_prefix('\u{feff}').unwrap_or(line).to_string()))
}

/// `tela check --json`: the number of slides and each message with the line of code it is about.
pub fn check_json(source: &str, files: &dyn Files, c: &crate::Compiled) -> Value {
    let diagnostics: Vec<_> = c
        .diagnostics
        .iter()
        .map(|d| {
            let mut one = json!({ "line": d.line, "message": d.message, "warning": d.warning });
            if let Some((_, text)) = code(source, files, d) {
                one["code"] = text.into();
            }
            one
        })
        .collect();
    json!({ "slides": c.pages.len(), "diagnostics": diagnostics })
}

fn faults(f: &[(&str, f32)]) -> serde_json::Map<String, Value> {
    f.iter().map(|(k, c)| (k.to_string(), json!(c))).collect()
}

/// `tela score --json`.
pub fn score_json(r: &score::Report, g: &score::Grade) -> Value {
    let slides: Vec<_> = r
        .slides
        .iter()
        .zip(&g.slides)
        .map(|(s, (grade, f))| {
            json!({
                "grade": grade, "faults": faults(f),
                "elements": s.elements, "texts": s.texts, "overlaps": s.overlaps, "low_contrast": s.low_contrast, "off_page": s.off_page,
                "near_lines": s.near_lines, "near_edge": s.near_edge, "near_gaps": s.near_gaps,
                "ink": s.ink, "words": s.words, "balance": s.balance, "hierarchy": s.hierarchy, "smallest": s.smallest,
            })
        })
        .collect();
    json!({
        "grade": g.deck, "faults": faults(&g.faults),
        "errors": r.errors, "warnings": r.warnings, "sizes": r.sizes, "near_sizes": r.near_sizes,
        "colors": r.colors, "near_colors": r.near_colors, "drift": r.drift, "slides": slides,
    })
}

/// The rules of the layout that put an element where a drag lets it go, best first: what each writes, the element's
/// line in it, the change in words, and whether it lands the element there.
pub fn fit_json(files: &dyn Files, fonts: &mut FontSet, body: &str) -> Result<Value, String> {
    let v: Value = serde_json::from_str(body).map_err(|e| format!("not a request: {e}"))?;
    let source = v["source"].as_str().ok_or("a fit comes with its source")?;
    let num = |k: &str| v[k].as_f64().ok_or_else(|| format!("a fit names its {k}"));
    let to = (v["to"][0].as_f64().ok_or("a fit names where it goes")? as f32, v["to"][1].as_f64().ok_or("a fit names where it goes")? as f32);
    let want = crate::fit::Want { line: num("line")? as usize, instance: v["instance"].as_u64().unwrap_or(0) as usize, to, reach: num("reach")? as f32, free: v["free"].as_bool().ok_or("a fit says whether a free position is one of the ways")?, symmetric: v["symmetric"].as_bool().ok_or("a fit says whether paddings stay symmetric")? };
    let ways = crate::fit::fit(source, files, fonts, &want)?;
    Ok(json!({ "ways": ways.iter().map(|w| json!({ "source": w.source, "line": w.line, "says": w.says, "landed": w.landed() })).collect::<Vec<_>>() }))
}

/// A gesture of the editor applied to the source it sends: the new source and the line to select, or what the editor
/// asked to read.
pub fn edit_json(body: &str) -> Result<Value, String> {
    let v: Value = serde_json::from_str(body).map_err(|e| format!("not a change: {e}"))?;
    let source = v["source"].as_str().ok_or("a change comes with its source")?;
    let line = v["line"].as_u64().map(|l| l as usize);
    let at = || line.ok_or_else(|| String::from("a change names its line"));
    let text = |k: &str| v[k].as_str().ok_or_else(|| format!("a change of this kind names its {k}"));
    let params: Vec<String> = v["params"].as_array().map_or(Vec::new(), |a| a.iter().filter_map(|p| p.as_str().map(String::from)).collect());
    let edited = match v["op"].as_str().unwrap_or_default() {
        "inspect" => {
            let i = edit::inspect(source, at()?, &params);
            return Ok(i.map_or(Value::Null, |i| {
                json!({ "head": i.head, "args": i.args.iter().map(|a| json!({ "name": a.name, "text": a.text })).collect::<Vec<_>>(), "props": i.props.iter().map(|(n, t)| json!([n, t])).collect::<Vec<_>>() })
            }));
        }
        "text_of" => return Ok(json!({ "text": edit::text_of(source, at()?, text("shown")?) })),
        "notes_of" => {
            let n = edit::notes_of(source, at()?)?;
            return Ok(json!({ "text": n.text, "fixed": n.fixed }));
        }
        "set_prop" => edit::set_prop(source, at()?, text("name")?, v["value"].as_str())?,
        "set_arg" => edit::set_arg(source, at()?, v["index"].as_u64().unwrap_or(0) as usize, v["name"].as_str(), text("value")?, &params)?,
        "set_text" => edit::set_text(source, at()?, text("shown")?, text("text")?)?,
        "set_notes" => edit::set_notes(source, at()?, text("text")?)?,
        "delete" => edit::delete(source, at()?)?,
        "duplicate" => edit::duplicate(source, at()?)?,
        "move" => edit::move_by(source, at()?, v["steps"].as_i64().unwrap_or(0) as isize)?,
        "insert" => edit::insert(source, line, v["inside"].as_bool().unwrap_or(false), text("snippet")?)?,
        "relocate" => {
            let target = v["target"].as_u64().ok_or("a move names where it goes")? as usize;
            let spot = match text("spot")? {
                "before" => edit::Spot::Before,
                "after" => edit::Spot::After,
                "inside" => edit::Spot::Inside,
                other => return Err(format!("`{other}` is not a place: before, after or inside")),
            };
            edit::relocate(source, at()?, target, spot)?
        }
        other => return Err(format!("no change is called `{other}`")),
    };
    Ok(json!({ "source": edited.source, "line": edited.line }))
}

/// The language as the editor needs it: the elements and properties from the one table, and the built-in fonts.
pub fn language_json(fonts: &FontSet) -> String {
    let elements: Vec<_> = props::ELEMENTS.iter().map(|e| json!({ "name": e.name, "args": e.args, "holds": e.holds, "doc": e.doc })).collect();
    let props: Vec<_> = props::PROPS
        .iter()
        .map(|p| json!({ "name": p.name, "min": p.min, "max": p.max, "group": format!("{:?}", p.group).to_lowercase(), "on": p.on, "values": p.values, "doc": p.doc }))
        .collect();
    json!({ "elements": elements, "props": props, "fonts": fonts.families(), "version": env!("CARGO_PKG_VERSION") }).to_string()
}

/// The deck as a PDF (with `notes`, each slide over its speaker notes) or as a PowerPoint package.
pub fn export(files: &DeckFiles, fonts: &mut FontSet, source: &str, powerpoint: bool, notes: bool) -> Result<Vec<u8>, String> {
    let c = crate::compile(source, files, fonts);
    if powerpoint {
        crate::pptx::document(&c, fonts, &crate::pptx::Options::default()).map(|e| e.bytes)
    } else if notes {
        crate::pdf::notes_document(&c.pages, fonts)
    } else {
        crate::pdf::document(&c.pages, fonts)
    }
}

/// The faces built into the compiler, which a page loads by the family, weight and style the SVG names.
pub fn font_faces_json(fonts: &FontSet) -> Value {
    let mut faces: Vec<_> = fonts.faces.values().filter(|f| f.built_in).collect();
    faces.sort_by_key(|f| (f.family.clone(), f.weight, f.italic));
    Value::Array(faces.into_iter().map(|f| json!({ "family": f.family, "weight": f.weight, "italic": f.italic, "file": f.file })).collect())
}
