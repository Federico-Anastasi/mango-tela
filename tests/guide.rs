//! Every example in `docs/TELA.md` compiles without an error, so the guide cannot fall behind the language. A fragment
//! is put inside a slide; the names the examples take for granted are given below.

use std::collections::HashMap;
use std::path::Path;

use mango_tela::fonts::FontSet;

const GIVEN: &str = r#"let models = table
  name bikes margin
  "City" 7300 44
let day = table
  hour sun
  6 1
  12 5
let start = 1
let end = 3
let lane = 1
def footer()
  text "footer"
def card(title)
  column
    text title
    content
"#;

#[test]
fn every_example_in_the_guide_compiles() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let guide = std::fs::read_to_string(root.join("docs/TELA.md")).expect("the guide").replace("\r\n", "\n");
    let photo = std::fs::read(root.join("examples/photos/city-ride.jpg")).expect("a photo");
    let files: HashMap<String, Vec<u8>> = HashMap::from([
        ("brand.tela".to_string(), b"deck page 1920 1080\n".to_vec()),
        ("sales.csv".to_string(), b"month,revenue\nJan,1\n".to_vec()),
        ("photos/street.jpg".to_string(), photo),
    ]);
    let blocks: Vec<&str> = guide.split("```").skip(1).step_by(2).filter_map(|b| b.strip_prefix('\n')).filter(|b| !b.starts_with("tela ")).collect();
    assert!(blocks.len() >= 10, "the guide's examples: {}", blocks.len());
    for block in blocks {
        let first = block.split_whitespace().next().unwrap_or("");
        let deck = if ["use", "deck", "def", "let", "slide"].contains(&first) {
            format!("{GIVEN}{block}")
        } else {
            format!("{GIVEN}slide\n{}", block.lines().map(|l| format!("  {l}\n")).collect::<String>())
        };
        let mut fonts = FontSet::new();
        let c = mango_tela::compile(&deck, &files, &mut fonts);
        let errors: Vec<_> = c.diagnostics.iter().filter(|d| !d.warning).collect();
        assert!(errors.is_empty(), "this example of the guide does not compile:\n{block}\n{errors:?}");
    }
}
