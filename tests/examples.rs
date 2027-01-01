//! The decks in `examples/` compile without a problem, but for the wrong uses a brand guide shows on purpose, and
//! their pages are drawn as expected: each deck's pages as SVG
//! are compared with `tests/expected/<deck>.svg`. After a change that is meant to alter the drawing, look at the
//! slides, then write the new pages with `TELA_WRITE_EXPECTED=1 cargo test --test examples`.

use std::collections::HashMap;
use std::path::Path;

use mango_tela::fonts::FontSet;

/// Warnings an example asks for: a brand guide shows what not to do. The deck, and words of the message.
const ON_PURPOSE: &[(&str, &str)] = &[("ortica-guide.tela", "this text has too little contrast")];

fn files(dir: &Path, base: &Path, out: &mut HashMap<String, Vec<u8>>) {
    for entry in std::fs::read_dir(dir).expect("the examples folder").flatten() {
        let path = entry.path();
        if path.is_dir() {
            files(&path, base, out);
            continue;
        }
        let rel = path.strip_prefix(base).expect("inside the folder").to_string_lossy().replace('\\', "/");
        out.insert(rel, std::fs::read(&path).expect("a readable file"));
    }
}

#[test]
fn every_example_compiles_cleanly_and_draws_as_expected() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut all = HashMap::new();
    files(&root.join("examples"), &root.join("examples"), &mut all);
    let write = std::env::var_os("TELA_WRITE_EXPECTED").is_some();
    let mut decks: Vec<&String> = all.keys().filter(|k| k.ends_with(".tela")).collect();
    decks.sort();
    let mut checked = 0;
    for deck in decks {
        let source = String::from_utf8(all[deck].clone()).expect("a deck is UTF-8");
        let mut fonts = FontSet::new();
        let c = mango_tela::compile(&source, &all, &mut fonts);
        let unasked: Vec<_> = c.diagnostics.iter().filter(|d| !(d.warning && ON_PURPOSE.iter().any(|(f, m)| f == deck && d.message.contains(m)))).collect();
        assert!(unasked.is_empty(), "{deck}: {unasked:?}");
        if c.pages.is_empty() {
            continue;
        }
        mango_tela::pdf::document(&c.pages, &fonts).unwrap_or_else(|e| panic!("{deck}: {e}"));
        let svg: String = c.pages.iter().enumerate().map(|(i, p)| mango_tela::svg::page(p, &fonts, &format!("s{i}-"), &|img| img.to_string()) + "\n").collect();
        let expected = root.join("tests/expected").join(deck.replace(".tela", ".svg"));
        if write {
            std::fs::create_dir_all(expected.parent().expect("a folder")).expect("the expected folder");
            std::fs::write(&expected, &svg).expect("the expected pages written");
        }
        let want = std::fs::read_to_string(&expected).unwrap_or_else(|_| panic!("{deck}: no {}; write it with TELA_WRITE_EXPECTED=1", expected.display())).replace("\r\n", "\n");
        if let Some((n, (got, wanted))) = svg.lines().zip(want.lines()).enumerate().find(|(_, (a, b))| a != b) {
            let at = got.bytes().zip(wanted.bytes()).position(|(a, b)| a != b).unwrap_or(got.len().min(wanted.len()));
            let near = |s: &str| s.get(at.saturating_sub(80)..(at + 80).min(s.len())).unwrap_or(s).to_string();
            panic!("{deck}, slide {}: drawn differently\n  now:      …{}…\n  expected: …{}…", n + 1, near(got), near(wanted));
        }
        assert_eq!(svg.lines().count(), want.lines().count(), "{deck}: a different number of slides");
        checked += 1;
    }
    assert!(checked >= 2, "the examples hold at least two decks");
}
