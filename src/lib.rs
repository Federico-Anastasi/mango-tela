//! Tela: a language for slides, compiled to SVG pages, PDF, PowerPoint and PNG.

pub mod api;
pub mod edit;
pub mod eval;
pub mod fit;
pub mod fonts;
pub mod import;
pub mod layout;
pub mod pdf;
pub mod png;
pub mod pptx;
#[cfg(feature = "mcp")]
pub mod mcp;
pub mod props;
pub mod score;
#[cfg(feature = "serve")]
pub mod serve;
pub mod svg;
pub mod syntax;

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

#[derive(Debug, Clone, PartialEq)]
pub struct Diagnostic {
    pub line: usize,
    pub message: String,
    pub warning: bool,
}

impl Diagnostic {
    pub fn new(line: usize, message: impl Into<String>) -> Self {
        Self { line, message: message.into(), warning: false }
    }

    pub fn warning(line: usize, message: impl Into<String>) -> Self {
        Self { line, message: message.into(), warning: true }
    }
}

/// The files a deck may read (libraries, data, images), by path relative to the deck.
pub trait Files {
    fn read(&self, path: &str) -> Option<Arc<[u8]>>;
}

impl<T: AsRef<[u8]>> Files for HashMap<String, T> {
    fn read(&self, path: &str) -> Option<Arc<[u8]>> {
        self.get(path).map(|v| Arc::from(v.as_ref()))
    }
}

/// What the deck line sets for every slide: the base of a theme.
#[derive(Debug, Clone, PartialEq)]
pub struct DeckInfo {
    pub font: String,
    pub color: eval::Rgba,
    pub fill: eval::Paint,
    pub accent: eval::Rgba,
}

pub struct Compiled {
    pub pages: Vec<layout::Page>,
    pub deck: DeckInfo,
    pub diagnostics: Vec<Diagnostic>,
    /// The definitions the deck can call.
    pub defs: Vec<eval::DefInfo>,
    /// The colours the deck names, in order.
    pub palette: Vec<(String, eval::Rgba)>,
    /// The slides not drawn because of an error: the page each would be, and its line.
    pub missing: Vec<(usize, usize)>,
}

/// Source to laid-out pages. Errors in one slide do not stop the others.
pub fn compile(source: &str, files: &dyn Files, fonts: &mut fonts::FontSet) -> Compiled {
    let (stmts, mut diagnostics) = syntax::parse(source);
    let (deck, errors) = eval::evaluate(&stmts, files, &fonts.families());
    diagnostics.extend(errors);
    fonts.load_deck(&deck.fonts.iter().map(|(path, data)| (path.clone(), Arc::new(data.clone()) as fonts::FontData)).collect::<Vec<_>>());
    let info = DeckInfo { font: deck.font.clone(), color: deck.color, fill: deck.fill.clone(), accent: deck.accent };
    let (pages, warnings, missing) = layout::layout(&deck, fonts);
    diagnostics.extend(warnings);
    diagnostics.sort_by_key(|d| (d.line, d.warning));
    // A loop or a definition used many times repeats the same message on the same line: it is said once. A message
    // about a line of a library names that line, so it is said once whichever deck line led to it.
    let mut seen = HashSet::new();
    diagnostics.retain(|d| seen.insert((if d.message.starts_with("in \"") { 0 } else { d.line }, d.warning, d.message.clone())));
    Compiled { pages, deck: info, diagnostics, defs: deck.defs, palette: deck.palette, missing }
}
