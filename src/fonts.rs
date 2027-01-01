//! The fonts the compiler knows: those built into it, and those a deck brings with `use "font.ttf"`. The same files
//! measure the text, draw the PDF and style the preview.

use std::collections::{HashMap, HashSet};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::Arc;

use cosmic_text::{fontdb, FontSystem};

pub struct FontFile {
    pub name: &'static str,
    pub data: &'static [u8],
}

macro_rules! font {
    ($name:literal) => {
        FontFile { name: $name, data: include_bytes!(concat!("../fonts/", $name)) }
    };
}

pub const FILES: &[FontFile] = &[
    font!("Inter-Regular.ttf"),
    font!("Inter-Italic.ttf"),
    font!("Inter-Medium.ttf"),
    font!("Inter-SemiBold.ttf"),
    font!("Inter-Bold.ttf"),
    font!("Inter-ExtraBold.ttf"),
    font!("Inter-Black.ttf"),
    font!("InstrumentSerif-Regular.ttf"),
    font!("InstrumentSerif-Italic.ttf"),
    font!("Archivo-Regular.ttf"),
    font!("Archivo-Italic.ttf"),
    font!("Archivo-Medium.ttf"),
    font!("Archivo-SemiBold.ttf"),
    font!("Archivo-Bold.ttf"),
    font!("Archivo-Black.ttf"),
    font!("SpaceGrotesk-Regular.ttf"),
    font!("SpaceGrotesk-Medium.ttf"),
    font!("SpaceGrotesk-Bold.ttf"),
    font!("Fraunces-Light.ttf"),
    font!("Fraunces-Regular.ttf"),
    font!("Fraunces-Italic.ttf"),
    font!("Fraunces-SemiBold.ttf"),
    font!("Fraunces-Black.ttf"),
    font!("JetBrainsMono-Regular.ttf"),
    font!("JetBrainsMono-Italic.ttf"),
    font!("JetBrainsMono-Bold.ttf"),
];

pub type FontData = Arc<dyn AsRef<[u8]> + Send + Sync>;

#[derive(Clone)]
pub struct Face {
    pub family: String,
    pub weight: u16,
    pub italic: bool,
    /// The name it is served by to the preview.
    pub file: String,
    pub data: FontData,
    pub index: u32,
    pub built_in: bool,
    /// The hash of a deck's font file; 0 for the built-in fonts.
    pub hash: u64,
    /// Where the underline goes below the baseline and how thick it is, in em.
    pub underline: (f32, f32),
    /// Where the top of a line through the words goes above the baseline and how thick it is, in em.
    pub strike: (f32, f32),
}

pub struct FontSet {
    pub system: FontSystem,
    pub faces: HashMap<fontdb::ID, Face>,
    /// The decks' font files loaded now, by the hash of their bytes.
    loaded: HashSet<u64>,
}

impl FontSet {
    pub fn new() -> Self {
        let mut set = Self { system: FontSystem::new_with_locale_and_db(String::from("en-US"), fontdb::Database::new()), faces: HashMap::new(), loaded: HashSet::new() };
        for f in FILES {
            set.add(Arc::new(f.data), f.name.to_string(), 0);
        }
        set
    }

    fn add(&mut self, data: FontData, file: String, hash: u64) {
        let db = self.system.db_mut();
        let ids = db.load_font_source(fontdb::Source::Binary(data.clone()));
        for id in ids {
            let info = db.face(id).expect("a face just loaded");
            let parsed = ttf_parser::Face::parse((*data).as_ref(), info.index).ok();
            let em = |f: &ttf_parser::Face, m: ttf_parser::LineMetrics, sign: f32| (sign * m.position as f32 / f.units_per_em() as f32, m.thickness as f32 / f.units_per_em() as f32);
            let underline = parsed.as_ref().and_then(|f| f.underline_metrics().map(|m| em(f, m, -1.0))).unwrap_or((0.1, 0.06));
            let strike = parsed.as_ref().and_then(|f| f.strikeout_metrics().map(|m| em(f, m, 1.0))).unwrap_or((0.3, 0.06));
            let face = Face {
                family: info.families.first().map(|(n, _)| n.clone()).unwrap_or_default(),
                weight: info.weight.0,
                italic: info.style != fontdb::Style::Normal,
                file: file.clone(),
                data: data.clone(),
                index: info.index,
                built_in: hash == 0,
                hash,
                underline,
                strike,
            };
            self.faces.insert(id, face);
        }
    }

    /// The fonts a deck brought, as (path, bytes). Another deck's files of the same families, or older versions of
    /// these, make way for them and come back when their deck is compiled again; the deck's own files of one family
    /// (its weights and styles) stay together.
    pub fn load_deck(&mut self, files: &[(String, FontData)]) {
        let hashed: Vec<(u64, &String, &FontData)> = files
            .iter()
            .map(|(path, data)| {
                let mut h = DefaultHasher::new();
                (**data).as_ref().hash(&mut h);
                (h.finish().max(1), path, data)
            })
            .collect();
        let families: HashSet<String> = hashed.iter().flat_map(|(_, _, data)| families_in((***data).as_ref())).collect();
        let own: HashSet<u64> = hashed.iter().map(|(hash, _, _)| *hash).collect();
        let stale: Vec<fontdb::ID> = self.faces.iter().filter(|(_, f)| !f.built_in && families.contains(&f.family) && !own.contains(&f.hash)).map(|(id, _)| *id).collect();
        for id in stale {
            if let Some(f) = self.faces.remove(&id) {
                self.loaded.remove(&f.hash);
            }
            self.system.db_mut().remove_face(id);
        }
        for (hash, path, data) in hashed {
            if self.loaded.insert(hash) {
                let ext = path.rsplit('.').next().unwrap_or("ttf").to_ascii_lowercase();
                self.add((*data).clone(), format!("{hash:016x}.{ext}"), hash);
            }
        }
    }

    /// The built-in families: a deck's own fonts are known only to the deck that uses them.
    pub fn families(&self) -> Vec<String> {
        let mut f: Vec<String> = self.faces.values().filter(|f| f.built_in).map(|f| f.family.clone()).collect();
        f.sort();
        f.dedup();
        f
    }
}

/// The families in a font file; none when it is not a font.
pub fn families_in(data: &[u8]) -> Vec<String> {
    let mut db = fontdb::Database::new();
    db.load_font_data(data.to_vec());
    let mut f: Vec<String> = db.faces().filter_map(|f| f.families.first().map(|(n, _)| n.clone())).collect();
    f.sort();
    f.dedup();
    f
}

impl Default for FontSet {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_built_in_families() {
        let set = FontSet::new();
        assert_eq!(set.families(), ["Archivo", "Fraunces", "Instrument Serif", "Inter", "JetBrains Mono", "Space Grotesk"]);
        let mut faces: Vec<(String, u16, bool)> = set.faces.values().map(|f| (f.family.clone(), f.weight, f.italic)).collect();
        faces.sort();
        let want = [
            ("Archivo", 400, false), ("Archivo", 400, true), ("Archivo", 500, false), ("Archivo", 600, false), ("Archivo", 700, false), ("Archivo", 900, false),
            ("Fraunces", 300, false), ("Fraunces", 400, false), ("Fraunces", 400, true), ("Fraunces", 600, false), ("Fraunces", 900, false),
            ("Instrument Serif", 400, false), ("Instrument Serif", 400, true),
            ("Inter", 400, false), ("Inter", 400, true), ("Inter", 500, false), ("Inter", 600, false), ("Inter", 700, false), ("Inter", 800, false), ("Inter", 900, false),
            ("JetBrains Mono", 400, false), ("JetBrains Mono", 400, true), ("JetBrains Mono", 700, false),
            ("Space Grotesk", 400, false), ("Space Grotesk", 500, false), ("Space Grotesk", 700, false),
        ];
        assert_eq!(faces, want.map(|(f, w, i)| (f.to_string(), w, i)), "each file is the family, weight and style it is named for");
    }

    #[test]
    fn a_deck_keeps_every_weight_it_brings_of_one_family() {
        let file = |name: &str| -> (String, FontData) { (name.to_string(), Arc::new(FILES.iter().find(|f| f.name == name).expect("a built-in file").data)) };
        let brought = |set: &FontSet| -> Vec<u16> {
            let mut w: Vec<u16> = set.faces.values().filter(|f| !f.built_in).map(|f| f.weight).collect();
            w.sort();
            w
        };
        let mut set = FontSet::new();
        set.load_deck(&[file("Inter-Regular.ttf"), file("Inter-Bold.ttf")]);
        assert_eq!(brought(&set), [400, 700]);
        set.load_deck(&[file("Inter-Bold.ttf")]);
        assert_eq!(brought(&set), [700], "another deck's file of the family makes way");
    }

    #[test]
    fn the_families_in_a_file() {
        assert_eq!(families_in(include_bytes!("testdata/tela-test.ttf")), ["Tela Test"]);
        assert!(families_in(b"not a font").is_empty());
    }
}
