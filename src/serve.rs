//! The editor: a local page with the source on one side and the slides on the other.
//! The decks of a folder live in memory; a watcher keeps them current and tells the open pages.

use std::collections::BTreeMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use notify::{RecursiveMode, Watcher};
use serde_json::json;
use tiny_http::{Header, Method, Request, Response, Server};

use crate::api::{self, DeckFiles, Stored, stored};
use crate::fonts::FontSet;

// The interface, built from `ui/` by `build.rs`: `UI`, each file's path, type and bytes.
include!(concat!(env!("OUT_DIR"), "/ui_files.rs"));

/// The largest image the editor keeps when one is dropped on a slide.
const MOST_UPLOADED: usize = 40 * 1024 * 1024;

const TEXT: &[&str] = &["tela", "csv"];
const FONTS: &[&str] = &["ttf", "otf"];
const IMAGES: &[(&str, &str)] = &[("png", "image/png"), ("jpg", "image/jpeg"), ("jpeg", "image/jpeg"), ("webp", "image/webp")];

struct State {
    dir: PathBuf,
    port: u16,
    /// Decks, data and images, by path relative to the folder, with forward slashes.
    files: Mutex<BTreeMap<String, Stored>>,
    clients: Mutex<Vec<Sender<String>>>,
    fonts: Mutex<FontSet>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

impl State {
    /// The files as they are now, seen from the deck at `path`.
    fn deck_files(&self, path: &str) -> DeckFiles {
        DeckFiles::of(lock(&self.files).clone(), path)
    }
}

fn extension(path: &str) -> String {
    path.rsplit_once('.').map_or(String::new(), |(_, e)| e.to_ascii_lowercase())
}

fn watched(path: &Path) -> bool {
    let e = extension(&path.to_string_lossy());
    TEXT.contains(&e.as_str()) || FONTS.contains(&e.as_str()) || IMAGES.iter().any(|(i, _)| *i == e)
}

fn relative(dir: &Path, path: &Path) -> Option<String> {
    let rel = path.strip_prefix(dir).ok()?;
    if rel.components().any(|c| c.as_os_str().to_string_lossy().starts_with('.') || c.as_os_str() == "target") {
        return None;
    }
    Some(rel.to_string_lossy().replace('\\', "/"))
}

/// What a walk of the disk found: the watched files read, and the paths it could not read for a reason other than
/// being gone (a locked file, no permission), which it says nothing about.
#[derive(Default)]
struct Walk {
    found: BTreeMap<String, Vec<u8>>,
    unreadable: Vec<String>,
}

fn walk(dir: &Path, root: &Path, out: &mut Walk) {
    let rel = relative(root, dir).unwrap_or_default();
    let entries = match std::fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(e) => {
            if e.kind() != std::io::ErrorKind::NotFound {
                out.unreadable.push(rel);
            }
            return;
        }
    };
    for e in entries.flatten() {
        let p = e.path();
        let Some(rel) = relative(root, &p) else { continue };
        if p.is_dir() {
            walk(&p, root, out);
        } else if watched(&p) {
            match std::fs::read(&p) {
                Ok(data) => _ = out.found.insert(rel, data),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(_) => out.unreadable.push(rel),
            }
        }
    }
}

/// Whether the file `key` is `rel` or inside it (`rel` empty is the whole folder).
fn under(key: &str, rel: &str) -> bool {
    rel.is_empty() || key == rel || key.strip_prefix(rel).is_some_and(|rest| rest.starts_with('/'))
}

/// Brings what is kept for `path` and everything inside it in line with the disk: a folder is walked and compared with
/// the files kept under it; a file is read again. Only a path that is gone takes files away; one that cannot be read
/// stays as it was.
fn sync(state: &State, path: &Path) {
    let Some(rel) = relative(&state.dir, path) else { return };
    let gone = |state: &State| {
        let held: Vec<String> = lock(&state.files).keys().filter(|k| under(k, &rel)).cloned().collect();
        held.iter().for_each(|k| keep(state, k, None));
    };
    match std::fs::metadata(path) {
        Ok(m) if m.is_dir() => {
            let mut now = Walk::default();
            walk(path, &state.dir, &mut now);
            let held: Vec<String> = lock(&state.files).keys().filter(|k| under(k, &rel) && !now.found.contains_key(*k) && !now.unreadable.iter().any(|u| under(k, u))).cloned().collect();
            held.iter().for_each(|k| keep(state, k, None));
            now.found.into_iter().for_each(|(k, data)| keep(state, &k, Some(data)));
        }
        Ok(_) if watched(path) => match std::fs::read(path) {
            Ok(data) => keep(state, &rel, Some(data)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => gone(state),
            Err(_) => {}
        },
        Ok(_) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => gone(state),
        Err(_) => {}
    }
}

/// What the watcher says. A path is looked at as it is on disk, whatever the event says of it, so a file, a folder
/// renamed, moved in, moved out or deleted all end in the same place. An error or an overflow means events were lost:
/// the whole folder is compared again.
fn on_event(state: &State, res: notify::Result<notify::Event>) {
    match res {
        Ok(event) if event.kind.is_access() => {}
        Ok(event) if !event.need_rescan() => event.paths.iter().for_each(|p| sync(state, p)),
        _ => sync(state, &state.dir),
    }
}

pub fn run(dir: PathBuf, port: u16) -> Result<(), String> {
    let editor = open(dir, port)?;
    println!("Mango Tela: http://127.0.0.1:{}  ({})", editor.state.port, editor.state.dir.display());
    editor.serve();
    Ok(())
}

/// The editor of a folder, listening on 127.0.0.1 and watching the folder, not yet answering.
pub struct Editor {
    server: Server,
    state: Arc<State>,
    _watcher: notify::RecommendedWatcher,
}

impl Editor {
    /// The port it listens on: the one asked for, or the one the system chose for port 0.
    pub fn port(&self) -> u16 {
        self.state.port
    }

    pub fn serve(self) {
        for request in self.server.incoming_requests() {
            let state = self.state.clone();
            std::thread::spawn(move || handle(&state, request));
        }
    }
}

pub fn open(dir: PathBuf, port: u16) -> Result<Editor, String> {
    let dir = dir.canonicalize().map_err(|e| format!("{}: {e}", dir.display()))?;
    let server = Server::http(("127.0.0.1", port)).map_err(|e| format!("cannot listen on port {port}: {e}"))?;
    let port = server.server_addr().to_ip().map_or(port, |a| a.port());
    let mut scan = Walk::default();
    walk(&dir, &dir, &mut scan);
    let files = scan.found.into_iter().map(|(k, data)| (k, stored(data))).collect();
    let state = Arc::new(State { dir: dir.clone(), port, files: Mutex::new(files), clients: Mutex::new(Vec::new()), fonts: Mutex::new(FontSet::new()) });

    let watch_state = state.clone();
    let mut watcher = notify::recommended_watcher(move |res: notify::Result<notify::Event>| on_event(&watch_state, res)).map_err(|e| e.to_string())?;
    watcher.watch(&dir, RecursiveMode::Recursive).map_err(|e| e.to_string())?;
    Ok(Editor { server, state, _watcher: watcher })
}

/// A file of the folder as it now is (`None`: gone): kept in memory, and told to the open pages when it changed. A deck
/// travels with its text, so a page shows it; for other files the path is enough.
fn keep(state: &State, rel: &str, data: Option<Vec<u8>>) {
    let changed = {
        let mut files = lock(&state.files);
        let changed = files.get(rel).map(|f| &*f.data) != data.as_deref();
        match &data {
            Some(d) if changed => _ = files.insert(rel.to_string(), stored(d.clone())),
            Some(_) => {}
            None => _ = files.remove(rel),
        }
        changed
    };
    if changed {
        let source = data.filter(|_| rel.ends_with(".tela")).map(|d| String::from_utf8_lossy(&d).into_owned());
        let msg = json!({ "path": rel, "source": source }).to_string();
        lock(&state.clients).retain(|c| c.send(msg.clone()).is_ok());
    }
}

fn header(k: &str, v: &str) -> Header {
    Header::from_bytes(k.as_bytes(), v.as_bytes()).expect("a valid header")
}

fn query(url: &str, key: &str) -> Option<String> {
    let q = url.split_once('?')?.1;
    q.split('&').find_map(|kv| {
        let (k, v) = kv.split_once('=')?;
        (k == key).then(|| percent_decode(v))
    })
}

fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let hex = |c: u8| (c as char).to_digit(16).map(|d| d as u8);
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%'
            && i + 2 < b.len()
            && let (Some(h), Some(l)) = (hex(b[i + 1]), hex(b[i + 2]))
        {
            out.push(h * 16 + l);
            i += 3;
            continue;
        }
        out.push(if b[i] == b'+' { b' ' } else { b[i] });
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// A path the page may name: relative, inside the folder, with one of `extensions`, and a plain file name on every
/// system (no drive, no stream after a colon, no device name such as `con`).
fn safe_path(p: &str, extensions: &[&str]) -> bool {
    let plain = |c: &str| {
        let stem = c.split('.').next().unwrap_or("").to_ascii_lowercase();
        let device = matches!(stem.as_str(), "con" | "prn" | "aux" | "nul") || (stem.len() == 4 && (stem.starts_with("com") || stem.starts_with("lpt")) && stem.as_bytes()[3].is_ascii_digit());
        !c.is_empty() && !c.starts_with(['.', ' ']) && !c.ends_with(['.', ' ']) && !device && !c.chars().any(|ch| ch.is_control() || "<>:\"\\|?*".contains(ch))
    };
    extensions.contains(&extension(p).as_str()) && p.split('/').all(plain)
}

/// Requests from the editor page only: the address it was opened at (a site whose name points to this machine sends
/// its own name) and, when a browser says where a request comes from, this page.
fn from_this_page(host: Option<&str>, origin: Option<&str>, port: u16) -> bool {
    let ours = |h: &str| h == format!("127.0.0.1:{port}") || h == format!("localhost:{port}");
    host.is_some_and(ours) && origin.is_none_or(|o| o.strip_prefix("http://").is_some_and(ours))
}

/// Where an image dropped in the editor is kept: its own name in the folder asked for, or the name with a number when
/// another image already has it.
fn upload_path(files: &BTreeMap<String, Stored>, wanted: &str, data: &[u8]) -> String {
    let (stem, ext) = wanted.rsplit_once('.').unwrap_or((wanted, ""));
    (1..)
        .map(|n| if n == 1 { wanted.to_string() } else { format!("{stem}-{n}.{ext}") })
        .find(|p| files.get(p).is_none_or(|f| &*f.data == data))
        .expect("a free name")
}

fn ui_file(route: &str) -> Option<&'static (&'static str, &'static str, &'static [u8])> {
    let route = if route == "/" { "/index.html" } else { route };
    UI.iter().find(|(p, _, _)| *p == route)
}

fn read_body(req: &mut Request) -> Option<String> {
    let mut body = String::new();
    req.as_reader().read_to_string(&mut body).ok().map(|_| body)
}

fn handle(state: &State, mut req: Request) {
    let url = req.url().to_string();
    let route = url.split('?').next().unwrap_or("").to_string();
    let method = req.method().clone();
    let field = |name: &'static str| req.headers().iter().find(|h| h.field.equiv(name)).map(|h| h.value.as_str().to_string());
    if !from_this_page(field("Host").as_deref(), field("Origin").as_deref(), state.port) {
        let _ = req.respond(Response::from_string("only the editor page may ask").with_status_code(403));
        return;
    }
    let json_header = header("Content-Type", "application/json; charset=utf-8");
    let result = match (method, route.as_str()) {
        (Method::Get, r) if ui_file(r).is_some() => {
            let (_, kind, data) = ui_file(r).expect("found above");
            req.respond(Response::from_data(data.to_vec()).with_header(header("Content-Type", kind)))
        }
        (Method::Get, "/language") => {
            let fonts = lock(&state.fonts);
            req.respond(Response::from_string(api::language_json(&fonts)).with_header(json_header))
        }
        (Method::Post, "/edit" | "/fit") => {
            let Some(body) = read_body(&mut req) else { return };
            let done = if route == "/edit" {
                api::edit_json(&body)
            } else {
                let deck_files = state.deck_files(&query(&url, "path").unwrap_or_default());
                api::fit_json(&deck_files, &mut lock(&state.fonts), &body)
            };
            match done {
                Ok(v) => req.respond(Response::from_string(v.to_string()).with_header(json_header)),
                Err(e) => req.respond(Response::from_string(json!({ "error": e }).to_string()).with_status_code(422).with_header(json_header)),
            }
        }
        (Method::Post, "/upload") => {
            let kinds: Vec<&str> = IMAGES.iter().map(|(e, _)| *e).collect();
            let Some(wanted) = query(&url, "path").filter(|p| safe_path(p, &kinds)) else {
                let _ = req.respond(Response::from_string(json!({ "error": "an image path inside the folder, ending in .png, .jpg or .webp" }).to_string()).with_status_code(400));
                return;
            };
            let mut data = Vec::new();
            if req.as_reader().take(MOST_UPLOADED as u64 + 1).read_to_end(&mut data).is_err() {
                return;
            }
            if data.len() > MOST_UPLOADED || imagesize::blob_size(&data).is_err() {
                let _ = req.respond(Response::from_string(json!({ "error": "not a PNG, JPEG or WebP image of 40 MB at most" }).to_string()).with_status_code(400));
                return;
            }
            let kept = upload_path(&lock(&state.files), &wanted, &data);
            let target = state.dir.join(&kept);
            let written = target.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|()| std::fs::write(&target, &data));
            match written {
                Ok(()) => {
                    // In memory at once, so the deck that names it compiles before the watcher sees the file.
                    keep(state, &kept, Some(data));
                    req.respond(Response::from_string(json!({ "path": kept }).to_string()).with_header(json_header))
                }
                Err(e) => req.respond(Response::from_string(json!({ "error": e.to_string() }).to_string()).with_status_code(500)),
            }
        }
        (Method::Get, "/fonts.css") => {
            let fonts = lock(&state.fonts);
            let mut faces: Vec<_> = fonts.faces.values().filter(|f| f.built_in).collect();
            faces.sort_by_key(|f| (f.family.clone(), f.weight, f.italic));
            let css: String = faces.into_iter().map(|f| crate::svg::font_face(f) + "\n").collect();
            req.respond(Response::from_string(css).with_header(header("Content-Type", "text/css; charset=utf-8")))
        }
        (Method::Get, r) if r.starts_with("/fonts/") => {
            let name = &r["/fonts/".len()..];
            let data = lock(&state.fonts).faces.values().find(|f| f.file == name).map(|f| (*f.data).as_ref().to_vec());
            let kind = if name.ends_with(".otf") { "font/otf" } else { "font/ttf" };
            match data {
                Some(d) => req.respond(Response::from_data(d).with_header(header("Content-Type", kind)).with_header(header("Cache-Control", "max-age=86400"))),
                None => req.respond(Response::from_string("no such font").with_status_code(404)),
            }
        }
        (Method::Get, "/files") => {
            let files = lock(&state.files);
            let decks: BTreeMap<&String, String> = files.iter().filter(|(k, _)| k.ends_with(".tela")).map(|(k, f)| (k, String::from_utf8_lossy(&f.data).into_owned())).collect();
            req.respond(Response::from_string(json!({ "folder": state.dir.file_name().map(|n| n.to_string_lossy().into_owned()), "files": decks }).to_string()).with_header(json_header))
        }
        (Method::Get, "/events") => {
            // Written on the connection itself and sent at once: a response body would sit in a buffer until it fills.
            let (tx, rx) = mpsc::channel();
            lock(&state.clients).push(tx);
            let mut w = req.into_writer();
            let mut send = |text: &str| w.write_all(text.as_bytes()).and_then(|()| w.flush());
            let mut sent = send("HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nCache-Control: no-cache\r\n\r\n: connected\n\n");
            while sent.is_ok() {
                let Ok(msg) = rx.recv() else { break };
                sent = send(&format!("data: {msg}\n\n"));
            }
            sent
        }
        (Method::Get, "/file") => {
            let path = query(&url, "path").unwrap_or_default();
            let kinds: Vec<&str> = IMAGES.iter().map(|(e, _)| *e).collect();
            let found = safe_path(&path, &kinds).then(|| lock(&state.files).get(&path).map(|f| f.data.clone())).flatten();
            match (found, IMAGES.iter().find(|(e, _)| *e == extension(&path))) {
                (Some(data), Some((_, kind))) => req.respond(Response::from_data(data.to_vec()).with_header(header("Content-Type", kind)).with_header(header("Cache-Control", "max-age=31536000, immutable"))),
                _ => req.respond(Response::from_string("no such image").with_status_code(404)),
            }
        }
        (Method::Post, "/compile") => {
            let Some(source) = read_body(&mut req) else { return };
            let path = query(&url, "path").unwrap_or_default();
            let json = api::compile_json(&state.deck_files(&path), &mut lock(&state.fonts), &source);
            req.respond(Response::from_string(json).with_header(json_header))
        }
        (Method::Post, "/save") => {
            let Some(path) = query(&url, "path").filter(|p| safe_path(p, &["tela"])) else {
                let _ = req.respond(Response::from_string("a deck path inside the folder, ending in .tela").with_status_code(400));
                return;
            };
            let Some(body) = read_body(&mut req) else { return };
            let v: serde_json::Value = serde_json::from_str(&body).unwrap_or_default();
            let Some(source) = v["source"].as_str().map(String::from) else {
                let _ = req.respond(Response::from_string("a save sends the deck as `source`, and as `base` the version it was made from").with_status_code(400));
                return;
            };
            // A page saves over the version it was made from: if the file has changed since, by an agent or another
            // program, the save is refused with what is there, so nothing written elsewhere is lost.
            let now = lock(&state.files).get(&path).map(|f| String::from_utf8_lossy(&f.data).into_owned());
            if let Some(now) = now.filter(|now| v["base"].as_str() != Some(now.as_str())) {
                let _ = req.respond(Response::from_string(json!({ "error": "the deck changed outside the editor", "source": now }).to_string()).with_status_code(409).with_header(json_header));
                return;
            }
            // A version to save over that is no longer in the folder: the deck was removed, and saving would bring it back.
            if !v["base"].is_null() && !state.dir.join(&path).is_file() {
                let _ = req.respond(Response::from_string(json!({ "error": "the deck was removed from the folder outside the editor" }).to_string()).with_status_code(410).with_header(json_header));
                return;
            }
            match std::fs::write(state.dir.join(&path), &source) {
                Ok(()) => {
                    // What is saved is what the next PDF reads and what other open pages show, without waiting for the
                    // watcher, which then finds nothing new.
                    keep(state, &path, Some(source.into_bytes()));
                    req.respond(Response::from_string("{}").with_header(json_header))
                }
                Err(e) => req.respond(Response::from_string(e.to_string()).with_status_code(500)),
            }
        }
        (Method::Get, "/pdf" | "/pptx") => {
            let path = query(&url, "path").unwrap_or_default();
            let deck_files = state.deck_files(&path);
            let Some(source) = deck_files.files.get(&path).filter(|_| path.ends_with(".tela")).map(|f| String::from_utf8_lossy(&f.data).into_owned()) else {
                let _ = req.respond(Response::from_string("no such deck").with_status_code(404));
                return;
            };
            let powerpoint = route == "/pptx";
            let file = api::export(&deck_files, &mut lock(&state.fonts), &source, powerpoint, query(&url, "notes").is_some());
            match file {
                Ok(bytes) => {
                    let (extension, kind) = if powerpoint { (".pptx", "application/vnd.openxmlformats-officedocument.presentationml.presentation") } else { (".pdf", "application/pdf") };
                    let name = path.rsplit('/').next().unwrap_or("deck.tela").replace(".tela", extension);
                    req.respond(
                        Response::from_data(bytes)
                            .with_header(header("Content-Type", kind))
                            .with_header(header("Content-Disposition", &format!("attachment; filename=\"{name}\""))),
                    )
                }
                Err(e) => req.respond(Response::from_string(e).with_status_code(500)),
            }
        }
        _ => req.respond(Response::from_string("not found").with_status_code(404)),
    };
    if let Err(e) = result {
        eprintln!("{route}: {e}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Files;

    fn deck_path(p: &str) -> bool {
        safe_path(p, &["tela"])
    }

    /// One request over a fresh connection: the status code and the body.
    fn ask(port: u16, method: &str, path: &str, host: &str, body: &str) -> (u16, Vec<u8>) {
        use std::io::Write;
        let mut s = std::net::TcpStream::connect(("127.0.0.1", port)).expect("the editor listens");
        write!(s, "{method} {path} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{body}", body.len()).expect("a request");
        let mut out = Vec::new();
        s.read_to_end(&mut out).expect("an answer");
        let split = out.windows(4).position(|w| w == b"\r\n\r\n").expect("headers end");
        let status = String::from_utf8_lossy(&out[..split]).split(' ').nth(1).and_then(|c| c.parse().ok()).expect("a status");
        (status, out[split + 4..].to_vec())
    }

    #[test]
    fn the_editor_answers_its_page_over_http() {
        let dir = std::env::temp_dir().join(format!("tela-serve-test-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("brand")).unwrap();
        std::fs::write(dir.join("a.tela"), "use \"brand/Test.ttf\"\nslide\n  text \"Hi\" font \"Tela Test\"\n").unwrap();
        std::fs::write(dir.join("brand/Test.ttf"), include_bytes!("testdata/tela-test.ttf")).unwrap();
        let editor = open(dir.clone(), 0).expect("the editor opens");
        let port = editor.port();
        std::thread::spawn(move || editor.serve());
        let host = format!("127.0.0.1:{port}");
        let text = |(code, body): (u16, Vec<u8>)| (code, String::from_utf8_lossy(&body).into_owned());

        let (code, page) = text(ask(port, "GET", "/", &host, ""));
        assert!(code == 200 && page.contains("<title>Mango Tela</title>"), "{code}");
        assert_eq!(ask(port, "GET", "/", "attacker.example", "").0, 403, "another site's name is refused");
        let (code, css) = text(ask(port, "GET", "/fonts.css", &host, ""));
        assert!(code == 200 && css.contains("url(/fonts/Inter-Regular.ttf)") && !css.contains("Tela Test"), "{css}");
        assert_eq!(ask(port, "GET", "/fonts/Inter-Regular.ttf", &host, "").0, 200);
        let (_, files) = text(ask(port, "GET", "/files", &host, ""));
        assert!(files.contains("a.tela"), "{files}");

        let (code, compiled) = text(ask(port, "POST", "/compile?path=a.tela", &host, &std::fs::read_to_string(dir.join("a.tela")).unwrap()));
        let json: serde_json::Value = serde_json::from_str(&compiled).expect("json");
        assert!(code == 200 && json["diagnostics"].as_array().is_some_and(|d| d.is_empty()), "{compiled}");
        let svg = json["pages"][0]["svg"].as_str().expect("a page");
        let file = svg.split("url(/fonts/").nth(1).and_then(|r| r.split(')').next()).expect("the deck's font is declared");
        assert_eq!(ask(port, "GET", &format!("/fonts/{file}"), &host, "").0, 200, "and served");
        let deck = "let navy = #12263A\ndef tag(words, tint = navy)\n  text words color tint\nslide\n  notes \"Say it.\"\n  row gap 10\n    tag \"x\"\n    rect w 10 h 10 fill navy\n";
        let (_, mapped) = text(ask(port, "POST", "/compile?path=a.tela", &host, deck));
        let m: serde_json::Value = serde_json::from_str(&mapped).expect("json");
        let p = &m["pages"][0];
        let lines: Vec<u64> = p["boxes"].as_array().expect("boxes").iter().map(|b| b["line"].as_u64().expect("a line")).collect();
        assert_eq!(lines, [4, 6, 7, 8], "the slide, the row, the call (not the line in the definition), the rect: {mapped}");
        assert_eq!(p["boxes"][2]["parent"], 1, "the call sits in the row");
        assert_eq!((p["line"].as_u64(), &p["notes"][0]), (Some(4), &json!("Say it.")));
        assert_eq!((p["texts"][0]["line"].as_u64(), &p["texts"][0]["text"]), (Some(7), &json!("x")), "a text drawn by a definition is found on its call");
        assert_eq!(m["defs"][0]["name"], "tag");
        assert_eq!(m["defs"][0]["params"][1], json!({ "name": "tint", "default": true }));
        assert_eq!(m["palette"], json!([{ "name": "navy", "color": "#12263A" }]));
        let deck = "slide\n  text \"One\"\nslide\n  text \"Two\" sizze 4\nslide\n  text \"Three\"\nslide\n  rect w nowhere\ndef card(t)\n  slide\n    text t\ncard \"Four\" sizze 2\ncard \"Five\"\n";
        let (_, broken) = text(ask(port, "POST", "/compile?path=a.tela", &host, deck));
        let b: serde_json::Value = serde_json::from_str(&broken).expect("json");
        let shape: Vec<(u64, bool)> = b["pages"].as_array().expect("pages").iter().map(|p| (p["line"].as_u64().expect("a line"), p["broken"].as_bool().expect("broken or not"))).collect();
        assert_eq!(shape, [(1, false), (3, true), (5, false), (7, true), (12, true), (13, false)], "a slide with an error keeps its place and its line: {broken}");
        assert_eq!((&b["pages"][1]["svg"], b["pages"][1]["boxes"].as_array().map(Vec::len)), (&json!(""), Some(0)), "and draws nothing");
        let (code, script) = text(ask(port, "GET", "/app.js", &host, ""));
        assert!(code == 200 && script.len() > 1000, "the interface is served from inside the program");

        let (code, pdf) = ask(port, "GET", "/pdf?path=a.tela", &host, "");
        assert!(code == 200 && pdf.starts_with(b"%PDF"), "{code}");
        let (code, pptx) = ask(port, "GET", "/pptx?path=a.tela", &host, "");
        assert!(code == 200 && pptx.starts_with(b"PK"), "a PowerPoint file: {code}");
        assert_eq!(ask(port, "GET", "/pptx?path=missing.tela", &host, "").0, 404);
        let saved = "slide\n  notes \"Say hi.\"\n  text \"Hi\"\n";
        let on_disk = std::fs::read_to_string(dir.join("a.tela")).unwrap();
        assert_eq!(ask(port, "POST", "/save?path=a.tela", &host, &json!({ "source": saved, "base": on_disk }).to_string()).0, 200);
        let (code, refused) = text(ask(port, "POST", "/save?path=a.tela", &host, &json!({ "source": "slide\n", "base": on_disk }).to_string()));
        assert!(code == 409 && refused.contains("Say hi."), "a save over a version that is no longer on disk is refused, with the one there: {code} {refused}");
        assert_eq!(std::fs::read_to_string(dir.join("a.tela")).unwrap(), saved, "and the file stays");
        let (code, notes) = ask(port, "GET", "/pdf?path=a.tela&notes=1", &host, "");
        let media = String::from_utf8_lossy(&notes).split("/MediaBox").nth(1).map(|s| s.chars().take(24).collect::<String>()).unwrap_or_default();
        assert!(code == 200 && media.contains("960 1357"), "the saved deck at once, with its notes: {media}");

        let (code, edited) = text(ask(port, "POST", "/edit", &host, &json!({ "op": "set_prop", "source": "slide\n  text \"Hi\"\n", "line": 2, "name": "size", "value": "40" }).to_string()));
        let edited: serde_json::Value = serde_json::from_str(&edited).expect("json");
        assert!(code == 200 && edited["source"] == "slide\n  text \"Hi\" size 40\n" && edited["line"] == 2, "{edited}");
        let (code, refused) = text(ask(port, "POST", "/edit", &host, &json!({ "op": "set_prop", "source": "slide\n", "line": 1, "name": "colour", "value": "red" }).to_string()));
        assert!(code == 422 && refused.contains("not a property"), "{code} {refused}");
        let deck = "deck page 1000 600
slide padding 50
  column gap 20
    text \"A\" size 40
    text \"B\" size 40
";
        let (code, fitted) = text(ask(port, "POST", "/fit?path=a.tela", &host, &json!({ "source": deck, "line": 5, "instance": 0, "to": [50, 210], "reach": 6, "free": true, "symmetric": false }).to_string()));
        let f: serde_json::Value = serde_json::from_str(&fitted).expect("json");
        let best = &f["ways"][0];
        assert!(code == 200 && best["landed"] == true && best["says"].as_str().is_some_and(|s| s.starts_with("its own padding 90 ")), "a rule that lands it, said in words: {fitted}");
        assert!(best["source"].as_str().is_some_and(|s| s.contains("text \"B\" size 40 padding 90 0 0")) && best["line"] == 5, "{fitted}");
        let (_, lang) = text(ask(port, "GET", "/language", &host, ""));
        assert!(lang.contains("\"notes\"") && lang.contains("\"Inter\""), "the language as the table says it");

        let png = include_bytes!("testdata/wide.png");
        let upload = |path: &str, body: &[u8]| {
            use std::io::Write;
            let mut s = std::net::TcpStream::connect(("127.0.0.1", port)).expect("the editor listens");
            write!(s, "POST /upload?path={path} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\nContent-Length: {}\r\n\r\n", body.len()).expect("a request");
            s.write_all(body).expect("the image");
            let mut out = String::new();
            s.read_to_string(&mut out).expect("an answer");
            out
        };
        assert!(upload("photos/w.png", png).contains("\"path\":\"photos/w.png\""));
        assert!(upload("photos/w.png", png).contains("\"path\":\"photos/w.png\""), "the same image keeps its name");
        assert!(upload("photos/w.png", &[png.as_slice(), &[0]].concat()).contains("\"path\":\"photos/w-2.png\""), "another one gets a number");
        assert!(upload("photos/x.png", b"not an image").contains(" 400 "));
        assert!(upload("../x.png", png).contains(" 400 "));
        assert!(dir.join("photos/w.png").exists() && dir.join("photos/w-2.png").exists());
        assert_eq!(ask(port, "POST", "/save?path=../outside.tela", &host, "slide\n").0, 400);
        assert!(!dir.parent().unwrap().join("outside.tela").exists());
        assert_eq!(ask(port, "GET", "/file?path=../a.png", &host, "").0, 404);
        assert_eq!(ask(port, "GET", "/fonts/../a.tela", &host, "").0, 404);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_files_a_deck_can_use_are_kept_in_memory() {
        for f in ["a.tela", "data/sales.csv", "photos/x.JPG", "fonts/Brand-Bold.ttf", "fonts/Brand.otf"] {
            assert!(watched(Path::new(f)), "{f}");
        }
        assert!(!watched(Path::new("notes.txt")));
    }

    #[test]
    fn query_values_are_decoded() {
        assert_eq!(query("/pdf?path=decks%2Fa%20b.tela", "path").as_deref(), Some("decks/a b.tela"));
        assert_eq!(query("/pdf?x=1", "path"), None);
    }

    #[test]
    fn only_decks_inside_the_folder_can_be_saved() {
        assert!(deck_path("examples/a.tela"));
        assert!(!deck_path("../a.tela"));
        assert!(!deck_path("/etc/a.tela"));
        assert!(!deck_path("a.txt"));
        assert!(!deck_path(".hidden/a.tela"));
        for bad in ["D:evil.tela", "a.txt:x.tela", "con.tela", "decks/NUL.tela", "com1.tela", "a /b.tela", "a\u{1}.tela", "a?.tela"] {
            assert!(!deck_path(bad), "{bad}");
        }
        assert!(deck_path("decks/Q3 review.tela"));
        assert!(deck_path("console.tela"));
    }

    #[test]
    fn a_change_reaches_the_open_pages_at_once() {
        use std::io::Write;
        let dir = std::env::temp_dir().join(format!("tela-events-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("a.tela"), "slide\n").unwrap();
        let editor = open(dir.clone(), 0).expect("the editor opens");
        let port = editor.port();
        std::thread::spawn(move || editor.serve());
        let host = format!("127.0.0.1:{port}");
        let mut events = std::net::TcpStream::connect(("127.0.0.1", port)).expect("the editor listens");
        write!(events, "GET /events HTTP/1.1\r\nHost: {host}\r\n\r\n").expect("a request");
        events.set_read_timeout(Some(std::time::Duration::from_secs(3))).unwrap();
        let mut seen = String::new();
        let mut buf = [0u8; 4096];
        let mut read_until = |want: &str, seen: &mut String| {
            while !seen.contains(want) {
                let n = events.read(&mut buf).unwrap_or(0);
                if n == 0 {
                    break;
                }
                seen.push_str(&String::from_utf8_lossy(&buf[..n]));
            }
        };
        read_until("connected", &mut seen);
        assert!(seen.contains("text/event-stream"), "{seen}");
        assert_eq!(ask(port, "POST", "/save?path=a.tela", &host, &json!({ "source": "slide\n  text \"Hi\"\n", "base": "slide\n" }).to_string()).0, 200);
        read_until("Hi", &mut seen);
        assert!(seen.contains("data: {") && seen.contains("a.tela") && seen.contains("Hi"), "a small change is told at once, not kept in a buffer: {seen:?}");
    }

    /// The decks the editor lists, once they are exactly `want` (the watcher is asynchronous: a bounded wait).
    fn decks_become(port: u16, want: &[&str]) -> Vec<String> {
        let host = format!("127.0.0.1:{port}");
        let mut now = Vec::new();
        for _ in 0..100 {
            let (_, body) = ask(port, "GET", "/files", &host, "");
            let v: serde_json::Value = serde_json::from_slice(&body).expect("json");
            now = v["files"].as_object().expect("files").keys().cloned().collect();
            if now == want {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        now
    }

    #[test]
    fn moving_a_folder_updates_the_deck_list() {
        let base = std::env::temp_dir().join(format!("tela-folders-test-{}", std::process::id()));
        let dir = base.join("served");
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        std::fs::create_dir_all(base.join("elsewhere")).unwrap();
        std::fs::write(dir.join("a.tela"), "slide
").unwrap();
        std::fs::write(dir.join("sub/b.tela"), "slide
").unwrap();
        std::fs::write(base.join("elsewhere/c.tela"), "slide
").unwrap();
        let editor = open(dir.clone(), 0).expect("the editor opens");
        let port = editor.port();
        std::thread::spawn(move || editor.serve());
        assert_eq!(decks_become(port, &["a.tela", "sub/b.tela"]), ["a.tela", "sub/b.tela"]);

        std::fs::rename(dir.join("sub"), dir.join("moved")).unwrap();
        assert_eq!(decks_become(port, &["a.tela", "moved/b.tela"]), ["a.tela", "moved/b.tela"], "a renamed folder");
        std::fs::rename(base.join("elsewhere"), dir.join("in")).unwrap();
        assert_eq!(decks_become(port, &["a.tela", "in/c.tela", "moved/b.tela"]), ["a.tela", "in/c.tela", "moved/b.tela"], "a folder moved in");
        std::fs::rename(dir.join("moved"), base.join("out")).unwrap();
        assert_eq!(decks_become(port, &["a.tela", "in/c.tela"]), ["a.tela", "in/c.tela"], "a folder moved out");
        std::fs::remove_dir_all(dir.join("in")).unwrap();
        assert_eq!(decks_become(port, &["a.tela"]), ["a.tela"], "a folder deleted");
        let _ = std::fs::remove_dir_all(&base);
    }

    fn quiet_state(dir: &Path) -> State {
        let mut scan = Walk::default();
        walk(dir, dir, &mut scan);
        let files = scan.found.into_iter().map(|(k, d)| (k, stored(d))).collect();
        State { dir: dir.to_path_buf(), port: 0, files: Mutex::new(files), clients: Mutex::new(Vec::new()), fonts: Mutex::new(FontSet::new()) }
    }

    fn kept(state: &State) -> Vec<String> {
        lock(&state.files).keys().cloned().collect()
    }

    #[test]
    fn an_error_or_an_overflow_compares_the_whole_folder_again() {
        let dir = std::env::temp_dir().join(format!("tela-rescan-test-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        std::fs::write(dir.join("a.tela"), "slide
").unwrap();
        std::fs::write(dir.join("sub/b.tela"), "slide
").unwrap();
        let state = quiet_state(&dir);
        std::fs::rename(dir.join("sub"), dir.join("moved")).unwrap();
        std::fs::write(dir.join("c.tela"), "slide
").unwrap();
        on_event(&state, Err(notify::Error::generic("the watcher lost its place")));
        assert_eq!(kept(&state), ["a.tela", "c.tela", "moved/b.tela"], "after an error");
        std::fs::remove_dir_all(dir.join("moved")).unwrap();
        on_event(&state, Ok(notify::Event::new(notify::EventKind::Other).set_flag(notify::event::Flag::Rescan)));
        assert_eq!(kept(&state), ["a.tela", "c.tela"], "after an overflow");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_folder_event_walks_the_folder_and_a_gone_path_takes_what_was_inside() {
        let dir = std::env::temp_dir().join(format!("tela-subtree-test-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("x/y")).unwrap();
        std::fs::write(dir.join("x/y/a.tela"), "slide
").unwrap();
        std::fs::write(dir.join("x.tela"), "slide
").unwrap();
        let state = quiet_state(&dir);
        std::fs::write(dir.join("x/b.tela"), "slide
").unwrap();
        on_event(&state, Ok(notify::Event::new(notify::EventKind::Create(notify::event::CreateKind::Folder)).add_path(dir.join("x"))));
        assert_eq!(kept(&state), ["x.tela", "x/b.tela", "x/y/a.tela"]);
        std::fs::remove_dir_all(dir.join("x")).unwrap();
        on_event(&state, Ok(notify::Event::new(notify::EventKind::Remove(notify::event::RemoveKind::Folder)).add_path(dir.join("x"))));
        assert_eq!(kept(&state), ["x.tela"], "the folder `x` is gone with what it held, and `x.tela` is not inside it");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(windows)]
    #[test]
    fn a_file_that_cannot_be_read_is_not_a_file_that_is_gone() {
        use std::os::windows::fs::OpenOptionsExt;
        let dir = std::env::temp_dir().join(format!("tela-locked-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("a.tela"), "slide
").unwrap();
        let state = quiet_state(&dir);
        let _held = std::fs::OpenOptions::new().read(true).share_mode(0).open(dir.join("a.tela")).unwrap();
        assert!(std::fs::read(dir.join("a.tela")).is_err(), "the file exists and cannot be read");
        on_event(&state, Ok(notify::Event::new(notify::EventKind::Modify(notify::event::ModifyKind::Any)).add_path(dir.join("a.tela"))));
        on_event(&state, Err(notify::Error::generic("lost")));
        assert_eq!(kept(&state), ["a.tela"]);
        drop(_held);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn saving_a_deck_removed_from_outside_does_not_bring_it_back() {
        let dir = std::env::temp_dir().join(format!("tela-removed-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("a.tela"), "slide
").unwrap();
        let editor = open(dir.clone(), 0).expect("the editor opens");
        let port = editor.port();
        std::thread::spawn(move || editor.serve());
        let host = format!("127.0.0.1:{port}");
        let save = |base: serde_json::Value| ask(port, "POST", "/save?path=a.tela", &host, &json!({ "source": "slide
  text \"Hi\"
", "base": base }).to_string());
        std::fs::remove_file(dir.join("a.tela")).unwrap();
        assert_eq!(save(json!("slide
")).0, 410, "before the watcher has told it");
        decks_become(port, &[]);
        let (code, body) = save(json!("slide
"));
        assert!(code == 410 && String::from_utf8_lossy(&body).contains("removed"), "after: {code}");
        assert!(!dir.join("a.tela").exists(), "and the file is not written");
        assert_eq!(save(serde_json::Value::Null).0, 200, "a new deck has no version to save over");
        assert!(dir.join("a.tela").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn only_the_editor_page_itself_may_ask() {
        assert!(from_this_page(Some("127.0.0.1:7319"), None, 7319));
        assert!(from_this_page(Some("localhost:7319"), Some("http://localhost:7319"), 7319));
        assert!(!from_this_page(Some("127.0.0.1:7319"), Some("https://example.com"), 7319), "another site posting to the editor");
        assert!(!from_this_page(Some("evil.example:7319"), None, 7319), "a name rebound to this machine");
        assert!(!from_this_page(None, None, 7319));
        assert!(!from_this_page(Some("127.0.0.1:7320"), None, 7319));
    }

    #[test]
    fn data_files_resolve_next_to_the_deck() {
        let files = BTreeMap::from([("decks/sales.csv".to_string(), stored(b"q,v\n".to_vec())), ("decks/a b.png".to_string(), stored(vec![1]))]);
        let df = DeckFiles { files, base: "decks".to_string() };
        assert!(df.read("sales.csv").is_some());
        assert!(df.read("other.csv").is_none());
        assert!(df.href("a b.png").starts_with("/file?path=decks/a%20b.png&v="), "{}", df.href("a b.png"));
    }
}
