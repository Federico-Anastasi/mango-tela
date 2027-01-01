//! The command line as an agent uses it: exit codes, `check --json`, and slides as PNG.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn folder(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("tela-cli-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("a temporary folder");
    dir
}

fn tela(args: &[&str], dir: &Path) -> Output {
    Command::new(env!("CARGO_BIN_EXE_tela")).args(args).current_dir(dir).output().expect("tela runs")
}

#[cfg(feature = "look")]
#[test]
fn build_refuses_a_deck_with_errors_and_writes_nothing() {
    let dir = folder("build");
    std::fs::write(dir.join("bad.tela"), "slide\n  text \"fine\"\nslide\n  text missing\n").unwrap();
    let out = tela(&["build", "bad.tela", "-o", "bad.pdf"], &dir);
    assert!(!out.status.success(), "{}", String::from_utf8_lossy(&out.stdout));
    assert!(String::from_utf8_lossy(&out.stderr).contains("bad.tela:4"), "{}", String::from_utf8_lossy(&out.stderr));
    assert!(!dir.join("bad.pdf").exists(), "half a deck is not written");
    std::fs::write(dir.join("good.tela"), "slide\n  text \"fine\"\n").unwrap();
    assert!(tela(&["build", "good.tela", "-o", "good.pdf"], &dir).status.success());
    assert!(std::fs::read(dir.join("good.pdf")).unwrap().starts_with(b"%PDF"));
    std::fs::write(dir.join("talk.tela"), "slide
  notes \"Open with the number.\"
  text \"40\"
").unwrap();
    assert!(tela(&["build", "talk.tela", "-o", "talk.pdf", "--notes"], &dir).status.success());
    let (slides, notes) = (std::fs::read(dir.join("good.pdf")).unwrap(), std::fs::read(dir.join("talk.pdf")).unwrap());
    let media = |pdf: &[u8]| String::from_utf8_lossy(pdf).split("/MediaBox").nth(1).map(|s| s.chars().take(30).collect::<String>()).expect("a page size");
    assert!(media(&slides).contains("960 540") && media(&notes).contains("960 1357"), "slides wide, notes pages tall: {} / {}", media(&slides), media(&notes));
    let _ = std::fs::remove_dir_all(&dir);
}

#[cfg(feature = "look")]
#[test]
fn build_writes_a_powerpoint_file_when_the_name_ends_in_pptx() {
    let dir = folder("pptx");
    std::fs::write(dir.join("a.tela"), "slide
  rect w 100 h 100 fill #FF0000
").unwrap();
    let out = tela(&["build", "a.tela", "-o", "a.pptx"], &dir);
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    assert!(std::fs::read(dir.join("a.pptx")).unwrap().starts_with(b"PK"), "a zip package");
    std::fs::write(dir.join("bad.tela"), "slide
  text missing
").unwrap();
    assert!(!tela(&["build", "bad.tela", "-o", "bad.pptx"], &dir).status.success());
    assert!(!dir.join("bad.pptx").exists(), "half a deck is not written");
    let _ = std::fs::remove_dir_all(&dir);
}

#[cfg(feature = "look")]
#[test]
fn a_powerpoint_file_says_what_it_cannot_cut_and_strict_refuses_it() {
    let dir = folder("pptx-strict");
    std::fs::write(dir.join("a.tela"), "slide\n  stack at 100 100 w 100 h 100 clip radius 20\n    ellipse at 60 0 w 100 h 100 fill #FF0000\n").unwrap();
    let out = tela(&["build", "a.tela", "-o", "a.pptx"], &dir);
    assert!(out.status.success() && String::from_utf8_lossy(&out.stderr).contains("a.tela:2: warning: this clip holds shapes"), "{}", String::from_utf8_lossy(&out.stderr));
    let out = tela(&["build", "a.tela", "-o", "strict.pptx", "--strict"], &dir);
    assert!(!out.status.success() && String::from_utf8_lossy(&out.stderr).contains("a.tela:2: this clip holds shapes"), "{}", String::from_utf8_lossy(&out.stderr));
    assert!(!dir.join("strict.pptx").exists());
    let out = tela(&["build", "a.tela", "-o", "a.pdf", "--reflow"], &dir);
    assert!(!out.status.success() && String::from_utf8_lossy(&out.stderr).contains("-o OUT.pptx"), "{}", String::from_utf8_lossy(&out.stderr));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn check_speaks_json_when_asked() {
    let dir = folder("check");
    std::fs::write(dir.join("d.tela"), "deck page 400 300\nslide\n  rect w 10 h 10\nslide\n  text missing\n").unwrap();
    let out = tela(&["check", "d.tela", "--json"], &dir);
    assert!(!out.status.success(), "an error still fails");
    let json: serde_json::Value = serde_json::from_slice(&out.stdout).expect("JSON on stdout");
    assert_eq!(json["slides"], 1);
    let d = json["diagnostics"].as_array().expect("a list");
    assert_eq!((d[0]["line"].as_u64(), d[0]["warning"].as_bool()), (Some(3), Some(true)), "{json}");
    assert_eq!((d[1]["line"].as_u64(), d[1]["warning"].as_bool()), (Some(5), Some(false)), "{json}");
    assert!(d[1]["message"].as_str().is_some_and(|m| m.contains("missing")));
    let _ = std::fs::remove_dir_all(&dir);
}

fn diagnostics(dir: &Path) -> Vec<serde_json::Value> {
    let out = tela(&["check", "d.tela", "--json"], dir);
    let json: serde_json::Value = serde_json::from_slice(&out.stdout).expect("JSON on stdout");
    json["diagnostics"].as_array().expect("a list").clone()
}

fn message(d: &serde_json::Value) -> &str {
    d["message"].as_str().unwrap_or_default()
}

#[test]
fn a_broken_definition_is_one_error_not_one_for_each_use() {
    let dir = folder("broken-def");
    let deck = "def footer(color)\n  text \"p\" color color\nslide\n  footer\nslide\n  footer\nslide\n  text \"ok\"\n  footer\n";
    std::fs::write(dir.join("d.tela"), deck).unwrap();
    let d = diagnostics(&dir);
    assert_eq!(d.len(), 1, "{d:?}");
    assert_eq!(d[0]["line"], 1, "{d:?}");
    std::fs::write(dir.join("brand.tela"), "def footer(color)\n  text \"p\" color color\n").unwrap();
    std::fs::write(dir.join("d.tela"), "use \"brand.tela\"\nslide\n  footer\nslide\n  footer\n").unwrap();
    let d = diagnostics(&dir);
    assert_eq!(d.len(), 1, "{d:?}");
    std::fs::write(dir.join("d.tela"), "def card(t)\n  rect w 10 h 10 fill white\nslide\n  card \"a\"\n  card \"b\"\nslide\n  card \"c\"\n").unwrap();
    let d = diagnostics(&dir);
    assert_eq!(d.len(), 1, "an error in the body of a definition is reported once, not for every call: {d:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

fn lines_of(deck: &str) -> Vec<u64> {
    static COUNT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let dir = folder(&format!("all-errors-{}", COUNT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
    std::fs::write(dir.join("d.tela"), deck).unwrap();
    let lines = diagnostics(&dir).iter().map(|d| d["line"].as_u64().expect("a line")).collect();
    let _ = std::fs::remove_dir_all(&dir);
    lines
}

#[test]
fn a_slide_with_several_mistakes_shows_every_one_in_one_run() {
    let deck = "deck page 1920 1080
slide padding 80
  text \"A\" size 60 colour red
  text \"B\" sizee 60
  rect w 100 h 100 fil #fff
  text \"C\" color nope
";
    assert_eq!(lines_of(deck), [3, 4, 5, 6]);
    let nested = "slide
  row
    text \"a\" sizee 1
    text \"b\" color nope
  column gap nope
    rect w nope
  text \"c\" color nope2
slide
  text \"d\" color nope3
";
    assert_eq!(lines_of(nested), [3, 4, 5, 6, 7, 9], "errors inside rows and columns, on a container's own line and under it, and in the next slide");
    assert_eq!(lines_of("slide
  text \"A\" size 60 colour red color blue
"), [2], "one error for a line");
}

#[test]
fn an_error_does_not_echo_into_what_depends_on_it() {
    let cases = [
        ("a variable whose value fails", "let brand = nope
slide
  text \"a\" color brand
  text \"{brand}\"
  text \"b\" color nope2
", vec![1, 5]),
        ("a variable that does not parse", "let brand = (1 +
slide
  text \"a\" color brand
  text \"b\" color nope2
", vec![1, 4]),
        ("a variable inside a slide", "slide
  let n = nope
  text \"{n}\" size n
  text \"b\" color nope2
", vec![2, 4]),
        ("a value computed from a failed one", "let a = nope
let b = a + 1
slide
  text \"{b}\"
", vec![1]),
        ("a table with a bad row", "let t = table
  a b
  1 2
  1 2 3
  1
  2 (
slide
  for r in t
    text \"{r.a}\"
  text \"b\" color nope2
", vec![4, 6, 10]),
        ("a loop over a list that fails", "slide
  for r in nope
    text \"{r.name}\" size r.size
    rect fill nope2
", vec![2, 4]),
        ("lines under a broken line", "slide
  row gapp 5
    text \"a\"
      text \"deeper\"
  text \"b\" color nope2
", vec![2, 5]),
        ("a list written over several lines", "slide\n  for i, item in [\n    [\"a\", \"1\"]\n    [\"b\", \"2\"]\n  ]\n  text \"c\" color nope2\n", vec![2, 6]),
        ("an else after a broken if", "slide
  if (1 +
    text \"a\"
  else
    text \"b\"
  text \"c\" color nope2
", vec![2, 6]),
        ("a definition that cannot be defined", "def card(w)
  rect
slide
  card 10
  text \"b\" color nope2
", vec![1, 5]),
        ("a broken definition", "def card(t)
  text t sizee 5
  rect fil 1
slide
  card \"a\"
  text \"b\" color nope2
", vec![2, 3, 6]),
    ];
    for (what, deck, expected) in cases {
        assert_eq!(lines_of(deck), expected, "{what}");
    }
}

#[test]
fn a_definition_body_shows_all_its_errors_on_one_use() {
    assert_eq!(lines_of("def card(t)
  text t color nope
  rect fill nope2
slide
  card \"a\"
  card \"b\"
"), [2, 3]);
}

#[test]
fn an_error_carries_its_line_of_code_and_a_correction() {
    let dir = folder("code");
    std::fs::write(dir.join("brand.tela"), "let ink = #222222\ndef badge(label, w)\n  text label\n").unwrap();
    std::fs::write(dir.join("d.tela"), "use \"brand.tela\"\nslide\n  text \"Hi\" colour ink\nslide\n  rect w 10 h 10 fill white\nslide\n  arrow\nlet gap_x = 20 30\n").unwrap();
    let d = diagnostics(&dir);
    let find = |part: &str| d.iter().find(|x| message(x).contains(part)).unwrap_or_else(|| panic!("no message with {part}: {d:?}"));
    let library = find("`w` is a property");
    assert_eq!(library["code"], "def badge(label, w)", "the line where the error is, in the library: {d:?}");
    assert!(message(library).contains("`width`"), "a free name to use instead: {library}");
    assert_eq!(find("`colour`")["code"], "  text \"Hi\" colour ink", "{d:?}");
    assert!(message(find("`white`")).contains("#FFFFFF"), "{d:?}");
    let arrow = message(find("`arrow`"));
    assert!(!arrow.contains("did you mean") && arrow.contains("column, row, stack"), "no far guess, the list of elements instead: {arrow}");
    assert!(message(find("end of the line")).contains("`30`"), "says what is left over: {d:?}");
    let text = String::from_utf8_lossy(&tela(&["check", "d.tela"], &dir).stdout).into_owned();
    assert!(text.contains("\n    3 |   text \"Hi\" colour ink\n"), "the text output shows the line under its message: {text}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn score_measures_each_slide_and_the_deck_as_json() {
    let dir = folder("score");
    std::fs::write(dir.join("d.tela"), "slide\n  text \"Title\" at 200 200 size 80\n  text \"Body\" at 206 400 size 40\nslide\n  text \"Pale\" at 200 200 size 60 color #EEE\n").unwrap();
    let out = tela(&["score", "d.tela", "--json"], &dir);
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).expect("JSON");
    assert_eq!(v["slides"].as_array().map(Vec::len), Some(2), "{v}");
    assert_eq!(v["slides"][0]["near_lines"], 1, "{v}");
    assert_eq!(v["slides"][1]["low_contrast"], 1, "{v}");
    assert_eq!(v["errors"], 0, "{v}");
    let grade = |g: &serde_json::Value| g.as_f64().filter(|g| (0.0..=1.0).contains(g));
    assert!(grade(&v["grade"]).is_some() && grade(&v["slides"][1]["grade"]) < Some(1.0), "{v}");
    assert!(v["slides"][1]["faults"]["low_contrast"].is_number(), "{v}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn score_says_when_warnings_remain_though_the_design_has_nothing_to_fix() {
    let dir = folder("score-warnings");
    std::fs::write(dir.join("d.tela"), "slide\n  rect w 10 h 10\n").unwrap();
    let text = String::from_utf8_lossy(&tela(&["score", "d.tela"], &dir).stdout).into_owned();
    let deck = text.lines().last().unwrap_or_default();
    assert!(deck.starts_with("deck: ") && !deck.contains("(nothing to fix)") && deck.contains("(no design fault, but `tela check` still lists 1 problem)"), "{text}");
    std::fs::write(dir.join("d.tela"), "slide\n  text \"a\" size 60\n").unwrap();
    let text = String::from_utf8_lossy(&tela(&["score", "d.tela"], &dir).stdout).into_owned();
    assert!(text.lines().last().unwrap_or_default().contains("(nothing to fix)"), "{text}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[cfg(feature = "look")]
#[test]
fn png_draws_each_slide_as_the_editor_shows_it() {
    let dir = folder("png");
    std::fs::write(dir.join("d.tela"), "deck page 400 200\nslide fill #FF0000\n  text \"A\"\nslide fill #0000FF\n  rect at 0 0 w 100 h 100 fill #00FF00\n").unwrap();
    let out = tela(&["png", "d.tela", "-o", "shots", "--scale", "0.5"], &dir);
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let listed = String::from_utf8_lossy(&out.stdout);
    assert!(listed.contains("d-1.png") && listed.contains("d-2.png"), "the files it wrote: {listed}");
    let png = |n: u32| {
        let bytes = std::fs::read(dir.join(format!("shots/d-{n}.png"))).expect("a PNG");
        let decoder = png::Decoder::new(std::io::Cursor::new(bytes));
        let mut reader = decoder.read_info().expect("a PNG header");
        let mut buf = vec![0; reader.output_buffer_size().expect("a size")];
        let info = reader.next_frame(&mut buf).expect("a frame");
        let px = |x: usize, y: usize| buf[(y * info.width as usize + x) * 4..][..3].to_vec();
        (info.width, info.height, px(190, 90), px(10, 10))
    };
    let (w, h, far, _) = png(1);
    assert_eq!((w, h, far), (200, 100, vec![255, 0, 0]), "half the page, red");
    let (_, _, far, corner) = png(2);
    assert_eq!((far, corner), (vec![0, 0, 255], vec![0, 255, 0]));
    let one = tela(&["png", "d.tela", "-o", "one", "--slide", "2"], &dir);
    assert!(one.status.success() && dir.join("one/d-2.png").exists() && !dir.join("one/d-1.png").exists());
    let _ = std::fs::remove_dir_all(&dir);
}

#[cfg(feature = "look")]
#[test]
fn png_sheet_puts_every_slide_on_one_picture_in_order() {
    let dir = folder("png-sheet");
    std::fs::write(dir.join("d.tela"), "deck page 400 200\nslide fill #FF0000\nslide fill #0000FF\nslide fill #00FF00\nslide fill #000000\nslide fill #FFFFFF\n").unwrap();
    let out = tela(&["png", "d.tela", "-o", "shots", "--sheet", "--scale", "0.5"], &dir);
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let listed = String::from_utf8_lossy(&out.stdout);
    assert!(listed.contains("d-sheet.png") && !dir.join("shots/d-1.png").exists(), "the files it wrote: {listed}");
    let bytes = std::fs::read(dir.join("shots/d-sheet.png")).expect("a PNG");
    let mut reader = png::Decoder::new(std::io::Cursor::new(bytes)).read_info().expect("a PNG header");
    let mut buf = vec![0; reader.output_buffer_size().expect("a size")];
    let info = reader.next_frame(&mut buf).expect("a frame");
    let px = |x: u32, y: u32| buf[((y * info.width + x) * 4) as usize..][..3].to_vec();
    assert_eq!((info.width, info.height), (4 * 200 + 5 * 8, 2 * 100 + 3 * 8), "four to a row, 8 pixels apart");
    let middle = |n: u32| px(8 + (n % 4) * 208 + 100, 8 + (n / 4) * 108 + 50);
    assert_eq!([middle(0), middle(1), middle(2), middle(3), middle(4)], [vec![255, 0, 0], vec![0, 0, 255], vec![0, 255, 0], vec![0, 0, 0], vec![255, 255, 255]]);
    let gap = px(2, 2);
    assert!(gap != vec![255, 255, 255] && gap != vec![0, 0, 0], "the gaps tell a white or a black slide from the next: {gap:?}");
    let both = tela(&["png", "d.tela", "--sheet", "--slide", "2"], &dir);
    assert!(!both.status.success(), "a sheet of one slide is a slide");
    let _ = std::fs::remove_dir_all(&dir);
}

#[cfg(not(feature = "look"))]
#[test]
fn without_look_there_are_no_pictures_no_files_to_open_and_no_editor() {
    let dir = folder("blind");
    std::fs::write(dir.join("d.tela"), "slide
  text \"one\"
").unwrap();
    for args in [&["png", "d.tela", "-o", "shots"][..], &["serve", ".", "--port", "1"][..], &["build", "d.tela"][..], &["build", "d.tela", "-o", "d.pptx"][..]] {
        let out = tela(args, &dir);
        assert!(!out.status.success(), "{args:?} is not a command");
        assert!(!dir.join("shots").exists() && !dir.join("d.pdf").exists() && !dir.join("d.pptx").exists());
    }
    let usage = String::from_utf8_lossy(&tela(&[], &dir).stderr).into_owned();
    assert!(usage.contains("tela check") && !usage.contains("tela png") && !usage.contains("tela serve") && !usage.contains("tela build"), "{usage}");
}
