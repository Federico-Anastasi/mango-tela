use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;

use mango_tela::fonts::FontSet;
#[cfg(feature = "look")]
use mango_tela::{png, serve};
#[cfg(feature = "look")]
use mango_tela::{pdf, pptx};
use mango_tela::{api, compile, import, props, Diagnostic, Files};

const USAGE: &str = "\
tela check DECK.tela [--json]     errors and warnings, one per line, or as JSON
tela score DECK.tela [--json] [--against FILE.json]
                                  how well the deck is made, slide by slide, graded 0 to 1 with what cost it: what
                                  must not happen (words over words, words that do not stand out, words off the slide)
                                  and what is almost but not quite in order (edges, gaps, sizes, colours, the same
                                  element from slide to slide), weighed against designers' decks
tela score --learn FOLDER -o FILE.json
                                  the designers' ranges, learned from the decks in FOLDER
tela fit DECK.tela --line N (--to X Y | --by DX DY) [--instance K] [--reach R] [--free] [--asymmetric] [-o OUT.tela]
                                  the changes of the source that put the element on line N with its top left
                                  corner at X Y (or moved by DX DY), best first; -o writes the deck with the best
tela import DECK.pptx [-o FOLDER] [--json] [--tidy]
                                  a PowerPoint deck as Tela: FOLDER/DECK.tela, DECK-brand.tela and media/, and on
                                  stderr what could not be carried over (default FOLDER: DECK, beside the .pptx);
                                  with --tidy the deck is written as a person would write it, not as an exact copy:
                                  whole numbers, drawings as pictures in media/, rows and columns where shapes land
                                  near enough, and no slide with more faults than the exact one
tela reference                    every element and property, in Markdown";

#[cfg(feature = "look")]
const LOOK: &str = "
tela build DECK.tela [-o OUT.pdf|OUT.pptx] [--notes] [--reflow] [--strict]
                                  the PDF of a deck, or with --notes each slide over its speaker notes; nothing is
                                  written while the deck has errors. A name ending in .pptx makes a PowerPoint file,
                                  with the lines broken where Tela broke them, or with --reflow where PowerPoint does;
                                  with --strict it is refused when a clip cuts what PowerPoint cannot cut
tela serve [FOLDER] [--port N]    the editor for the decks in FOLDER (default: here, port 7319); the address
                                  /?deck=PATH opens the deck at PATH in the folder
tela png DECK.tela [-o FOLDER] [--scale S] [--slide N]
                                  each slide as FOLDER/DECK-N.png, as the editor shows it (scale 1: 1920 pixels wide)
tela png DECK.tela --sheet [-o FOLDER] [--scale S]
                                  every slide on one picture, FOLDER/DECK-sheet.png, four to a row (each 384 pixels wide)";
#[cfg(not(feature = "look"))]
const LOOK: &str = "";

#[cfg(feature = "mcp")]
const MCP: &str = "
tela mcp [--http ADDR [--token SECRET]]
                                  the tools check, score, render, build, reference and edit for a model, over the
                                  Model Context Protocol: on stdin and stdout, or with --http as a streamable HTTP server
                                  at /mcp (at /mcp/SECRET with --token, at least 16 letters, digits, - . _ or ~)";
#[cfg(not(feature = "mcp"))]
const MCP: &str = "";

struct Disk(PathBuf);

impl Files for Disk {
    fn read(&self, path: &str) -> Option<Arc<[u8]>> {
        std::fs::read(self.0.join(path)).ok().map(Arc::from)
    }
}

/// The ways to put an element where it is asked, printed best first, with the time they took to find; with `by`, what
/// is asked is a move from where the element is.
fn fit(deck: &Path, mut want: mango_tela::fit::Want, by: bool, out: Option<&Path>) -> Result<(), String> {
    let (line, instance) = (want.line, want.instance);
    let (source, files) = read(deck)?;
    let mut fonts = FontSet::new();
    let c = compile(&source, &files, &mut fonts);
    let now = c.pages.iter().find_map(|p| p.outline().0.into_iter().filter(|b| b.line == line).nth(instance)).ok_or(format!("nothing is drawn from line {line}"))?;
    if by {
        want.to = (now.bounds.0 + want.to.0, now.bounds.1 + want.to.1);
    }
    let to = want.to;
    println!("line {line}: a {} at {:.0} {:.0}, {:.0} x {:.0}; asked at {:.0} {:.0}", now.kind, now.bounds.0, now.bounds.1, now.bounds.2, now.bounds.3, to.0, to.1);
    let started = std::time::Instant::now();
    let ways = mango_tela::fit::fit(&source, &files, &mut fonts, &want)?;
    println!("{} ms", started.elapsed().as_millis());
    for w in &ways {
        println!("{:>6.0} off {:>6.0} moved {:>4.1} cost  {}", w.off, w.moved, w.cost, w.says);
    }
    if let (Some(out), Some(best)) = (out, ways.first()) {
        std::fs::write(out, &best.source).map_err(|e| format!("{}: {e}", out.display()))?;
    }
    Ok(())
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = match args.first().map(String::as_str) {
        #[cfg(feature = "look")]
        Some("serve") => {
            let mut dir = PathBuf::from(".");
            let mut port = 7319;
            let mut it = args[1..].iter();
            while let Some(a) = it.next() {
                if a == "--port" {
                    match it.next().and_then(|p| p.parse().ok()) {
                        Some(p) => port = p,
                        None => return fail("--port takes a number"),
                    }
                } else {
                    dir = PathBuf::from(a);
                }
            }
            serve::run(dir, port)
        }
        #[cfg(feature = "look")]
        Some("build") => {
            let Some(deck) = args.get(1) else { return fail(&format!("{USAGE}{LOOK}{MCP}")) };
            let out = match args.iter().position(|a| a == "-o") {
                Some(i) => match args.get(i + 1) {
                    Some(o) => PathBuf::from(o),
                    None => return fail("-o takes a file name"),
                },
                None => Path::new(deck).with_extension("pdf"),
            };
            let flag = |f: &str| args.iter().any(|a| a == f);
            if (flag("--reflow") || flag("--strict")) && !out.extension().is_some_and(|e| e.eq_ignore_ascii_case("pptx")) {
                return fail("--reflow and --strict are for a PowerPoint file: name it with -o OUT.pptx");
            }
            build(Path::new(deck), &out, flag("--notes"), &pptx::Options { reflow: flag("--reflow"), strict: flag("--strict") })
        }
        #[cfg(feature = "mcp")]
        Some("mcp") => {
            let value = |flag: &str| args.iter().position(|a| a == flag).map(|i| args.get(i + 1).ok_or(format!("{flag} takes a value")));
            let parsed = (|| -> Result<(Option<std::net::SocketAddr>, Option<String>), String> {
                let addr = value("--http").transpose()?.map(|a| a.parse().map_err(|_| format!("--http takes an address such as 127.0.0.1:8080, not {a}"))).transpose()?;
                let token = value("--token").transpose()?.cloned();
                if token.is_some() && addr.is_none() {
                    return Err(String::from("--token goes with --http"));
                }
                Ok((addr, token))
            })();
            match parsed {
                Ok((Some(addr), token)) => mango_tela::mcp::run_http(addr, token.as_deref()),
                Ok((None, _)) => mango_tela::mcp::run_stdio(),
                Err(e) => Err(e),
            }
        }
        Some("reference") => {
            print!("{}", props::reference());
            return ExitCode::SUCCESS;
        }
        Some("check") => {
            let Some(deck) = args.get(1) else { return fail(&format!("{USAGE}{LOOK}{MCP}")) };
            return check(Path::new(deck), args.iter().any(|a| a == "--json"));
        }
        Some("score") => {
            let value = |flag: &str| args.iter().position(|a| a == flag).and_then(|i| args.get(i + 1)).map(PathBuf::from);
            if let Some(folder) = value("--learn") {
                let Some(out) = value("-o") else { return fail("--learn writes what it learns: -o FILE.json") };
                learn(&folder, &out)
            } else {
                let Some(deck) = args.get(1) else { return fail(&format!("{USAGE}{LOOK}{MCP}")) };
                score(Path::new(deck), args.iter().any(|a| a == "--json"), value("--against").as_deref())
            }
        }
        #[cfg(feature = "look")]
        Some("png") => {
            let Some(deck) = args.get(1) else { return fail(&format!("{USAGE}{LOOK}{MCP}")) };
            let value = |flag: &str| args.iter().position(|a| a == flag).map(|i| args.get(i + 1).ok_or(format!("{flag} takes a value")));
            let sheet = args.iter().any(|a| a == "--sheet");
            let parsed = (|| -> Result<(PathBuf, Option<f32>, Option<usize>), String> {
                let out = value("-o").transpose()?.map(PathBuf::from).unwrap_or_else(|| Path::new(deck).parent().map(Path::to_path_buf).unwrap_or_default());
                let scale = value("--scale").transpose()?.map(|s| s.parse::<f32>().ok().filter(|s| *s > 0.0 && *s <= 4.0).ok_or("--scale takes a number above 0, up to 4")).transpose()?;
                let slide = value("--slide").transpose()?.map(|s| s.parse::<usize>().ok().filter(|n| *n >= 1).ok_or("--slide takes a slide number, from 1")).transpose()?;
                if sheet && slide.is_some() {
                    return Err(String::from("--sheet draws every slide: leave out --slide"));
                }
                Ok((out, scale, slide))
            })();
            match parsed {
                Ok((out, scale, slide)) => pictures(Path::new(deck), &out, scale, slide, sheet),
                Err(e) => Err(e),
            }
        }
        Some("import") => {
            let Some(deck) = args.get(1) else { return fail(&format!("{USAGE}{LOOK}{MCP}")) };
            let out = match args.iter().position(|a| a == "-o") {
                Some(i) => match args.get(i + 1) {
                    Some(o) => PathBuf::from(o),
                    None => return fail("-o takes a folder"),
                },
                None => Path::new(deck).with_extension(""),
            };
            return import_deck(Path::new(deck), &out, args.iter().any(|a| a == "--json"), args.iter().any(|a| a == "--tidy"));
        }
        Some("fit") => {
            let Some(deck) = args.get(1) else { return fail(&format!("{USAGE}{LOOK}{MCP}")) };
            let num = |flag: &str, k: usize| args.iter().position(|a| a == flag).and_then(|i| args.get(i + k)).and_then(|v| v.parse::<f32>().ok());
            let Some(line) = num("--line", 1) else { return fail("--line takes the line of the element") };
            let (to, by) = match (num("--to", 1), num("--to", 2), num("--by", 1), num("--by", 2)) {
                (Some(x), Some(y), _, _) => ((x, y), false),
                (_, _, Some(dx), Some(dy)) => ((dx, dy), true),
                _ => return fail("--to X Y or --by DX DY says where it goes"),
            };
            let flag = |f: &str| args.iter().any(|a| a == f);
            let want = mango_tela::fit::Want { line: line as usize, instance: num("--instance", 1).unwrap_or(0.0) as usize, to, reach: num("--reach", 1).unwrap_or(6.0), free: flag("--free"), symmetric: !flag("--asymmetric") };
            let out = args.iter().position(|a| a == "-o").and_then(|i| args.get(i + 1)).map(PathBuf::from);
            fit(Path::new(deck), want, by, out.as_deref())
        }
        _ => return fail(&format!("{USAGE}{LOOK}{MCP}")),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => fail(&e),
    }
}

fn fail(msg: &str) -> ExitCode {
    eprintln!("{msg}");
    ExitCode::FAILURE
}

fn read(deck: &Path) -> Result<(String, Disk), String> {
    let source = std::fs::read_to_string(deck).map_err(|e| format!("{}: {e}", deck.display()))?;
    let dir = deck.parent().map(Path::to_path_buf).unwrap_or_default();
    Ok((source, Disk(dir)))
}

fn line(deck: &Path, d: &Diagnostic) -> String {
    format!("{}:{}: {}{}", deck.display(), d.line, if d.warning { "warning: " } else { "" }, d.message)
}

/// A slide in error is left out of the pages: what would be written is not the deck, so nothing is.
#[cfg(feature = "look")]
fn refuse_errors(deck: &Path, diagnostics: &[Diagnostic]) -> Result<(), String> {
    diagnostics.iter().for_each(|d| eprintln!("{}", line(deck, d)));
    match diagnostics.iter().filter(|d| !d.warning).count() {
        0 => Ok(()),
        1 => Err(String::from("1 error: nothing written")),
        n => Err(format!("{n} errors: nothing written")),
    }
}

#[cfg(feature = "look")]
fn build(deck: &Path, out: &Path, notes: bool, opts: &pptx::Options) -> Result<(), String> {
    let (source, files) = read(deck)?;
    let mut fonts = FontSet::new();
    let c = compile(&source, &files, &mut fonts);
    refuse_errors(deck, &c.diagnostics)?;
    if c.pages.is_empty() {
        return Err(String::from("no slides to write"));
    }
    let bytes = if out.extension().is_some_and(|e| e.eq_ignore_ascii_case("pptx")) {
        let exported = pptx::document(&c, &fonts, opts).map_err(|e| format!("{}:{e}", deck.display()))?;
        exported.warnings.iter().for_each(|d| eprintln!("{}", line(deck, d)));
        exported.bytes
    } else if notes {
        pdf::notes_document(&c.pages, &mut fonts)?
    } else {
        pdf::document(&c.pages, &fonts)?
    };
    std::fs::write(out, bytes).map_err(|e| format!("{}: {e}", out.display()))?;
    println!("{} ({} slides)", out.display(), c.pages.len());
    Ok(())
}

fn import_deck(deck: &Path, out: &Path, json: bool, tidy: bool) -> ExitCode {
    let stem = deck.file_stem().map_or(String::from("deck"), |s| s.to_string_lossy().into_owned());
    let result = std::fs::read(deck).map_err(|e| format!("{}: {e}", deck.display())).and_then(|bytes| import::import_with(&bytes, &stem, import::Options { tidy })).and_then(|imported| import::write(&imported, out, &stem).map(|written| (imported, written)));
    let (imported, written) = match result {
        Ok(r) => r,
        Err(e) => return fail(&e),
    };
    written.iter().for_each(|f| println!("{}", out.join(f).display()));
    if json {
        eprintln!("{}", import::report_json(&imported));
    } else {
        eprint!("{}", import::report_text(&imported, &format!("{stem}.tela")));
    }
    if imported.diagnostics.iter().any(|d| !d.warning) { ExitCode::FAILURE } else { ExitCode::SUCCESS }
}

#[cfg(feature = "look")]
fn pictures(deck: &Path, out: &Path, scale: Option<f32>, only: Option<usize>, sheet: bool) -> Result<(), String> {
    let (source, files) = read(deck)?;
    let mut fonts = FontSet::new();
    let c = compile(&source, &files, &mut fonts);
    refuse_errors(deck, &c.diagnostics)?;
    if only.is_some_and(|n| n > c.pages.len()) {
        return Err(format!("the deck has {} slides", c.pages.len()));
    }
    std::fs::create_dir_all(out).map_err(|e| format!("{}: {e}", out.display()))?;
    let stem = deck.file_stem().map_or(String::from("slide"), |s| s.to_string_lossy().into_owned());
    if sheet {
        let Some(first) = c.pages.first() else { return Err(String::from("no slides to draw")) };
        // Four slides of 384 pixels make a sheet about as wide as a model sees a picture without shrinking it.
        let file = out.join(format!("{stem}-sheet.png"));
        std::fs::write(&file, png::sheet(&c.pages, &fonts, scale.unwrap_or(384.0 / first.width))?).map_err(|e| format!("{}: {e}", file.display()))?;
        println!("{}", file.display());
        return Ok(());
    }
    let scale = scale.unwrap_or(1.0);
    for (i, page) in c.pages.iter().enumerate().map(|(i, p)| (i + 1, p)).filter(|(i, _)| only.is_none_or(|n| n == *i)) {
        let file = out.join(format!("{stem}-{i}.png"));
        std::fs::write(&file, png::page(page, &fonts, scale)?).map_err(|e| format!("{}: {e}", file.display()))?;
        println!("{}", file.display());
    }
    Ok(())
}

fn score(deck: &Path, json: bool, against: Option<&Path>) -> Result<(), String> {
    let cal = match against {
        Some(p) => mango_tela::score::Calibration::from_json(&std::fs::read_to_string(p).map_err(|e| format!("{}: {e}", p.display()))?).map_err(|e| format!("{}: {e}", p.display()))?,
        None => mango_tela::score::Calibration::built_in(),
    };
    let (source, files) = read(deck)?;
    let mut fonts = FontSet::new();
    let c = compile(&source, &files, &mut fonts);
    let r = mango_tela::score::score(&c, &fonts);
    let g = mango_tela::score::grade(&r, &cal);
    if json {
        println!("{}", api::score_json(&r, &g));
        return Ok(());
    }
    let said = |f: &[(&str, f32)]| if f.is_empty() { String::from("nothing to fix") } else { f.iter().map(|(k, c)| format!("{k} {c:.2}")).collect::<Vec<_>>().join(", ") };
    for (i, (s, (grade, f))) in r.slides.iter().zip(&g.slides).enumerate() {
        println!(
            "slide {}: {grade:.2} ({}); {} overlaps, {} low contrast, {} off the page; almost lined up {}, almost on the edge {}, gaps almost equal {}; {} words, {:.0}% ink, smallest text {:.0} px",
            i + 1,
            said(f),
            s.overlaps,
            s.low_contrast,
            s.off_page,
            s.near_lines,
            s.near_edge,
            s.near_gaps,
            s.words,
            s.ink * 100.0,
            s.smallest
        );
    }
    let left = r.errors + r.warnings;
    let faults = if g.faults.is_empty() && left > 0 { format!("no design fault, but `tela check` still lists {left} {}", if left == 1 { "problem" } else { "problems" }) } else { said(&g.faults) };
    println!(
        "deck: {:.2} ({}); {} errors, {} warnings; {} sizes ({} almost the same), {} colours ({} almost the same); the same element a few pixels off from slide to slide {}",
        g.deck,
        faults,
        r.errors,
        r.warnings,
        r.sizes,
        r.near_sizes,
        r.colors,
        r.near_colors,
        r.drift
    );
    Ok(())
}

/// Every deck under `folder` that compiles without errors, measured, and the designers' ranges written to `out`.
fn learn(folder: &Path, out: &Path) -> Result<(), String> {
    fn decks(dir: &Path, found: &mut Vec<PathBuf>) {
        for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let p = e.path();
            if p.is_dir() {
                decks(&p, found);
            } else if p.extension().is_some_and(|x| x == "tela") {
                found.push(p);
            }
        }
    }
    let mut found = Vec::new();
    decks(folder, &mut found);
    found.sort();
    let mut fonts = FontSet::new();
    let reports: Vec<_> = found
        .iter()
        .filter_map(|deck| {
            let (source, files) = read(deck).ok()?;
            let c = compile(&source, &files, &mut fonts);
            (c.diagnostics.iter().all(|d| d.warning) && !c.pages.is_empty()).then(|| mango_tela::score::score(&c, &fonts))
        })
        .collect();
    if reports.is_empty() {
        return Err(format!("no deck under {} compiles to slides", folder.display()));
    }
    let cal = mango_tela::score::Calibration::learn(&reports);
    std::fs::write(out, cal.to_json() + "\n").map_err(|e| format!("{}: {e}", out.display()))?;
    println!("{}: learned from {} slides of {} decks", out.display(), cal.from.0, cal.from.1);
    Ok(())
}
fn check(deck: &Path, json: bool) -> ExitCode {
    let (source, files) = match read(deck) {
        Ok(r) => r,
        Err(e) => return fail(&e),
    };
    let mut fonts = FontSet::new();
    let c = compile(&source, &files, &mut fonts);
    if json {
        println!("{}", api::check_json(&source, &files, &c));
    } else {
        for d in &c.diagnostics {
            println!("{}", line(deck, d));
            if let Some((no, text)) = api::code(&source, &files, d) {
                println!("{no:>5} | {text}");
            }
        }
        println!("{} slides", c.pages.len());
    }
    if c.diagnostics.iter().any(|d| !d.warning) {
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}
