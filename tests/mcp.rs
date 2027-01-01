//! `tela mcp` as a client uses it: a child process speaking the Model Context Protocol on stdio, and over HTTP.
#![cfg(feature = "mcp")]

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Cursor, Read, Write};
use std::net::TcpStream;
use std::path::Path;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{Receiver, channel};
use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64;
use serde_json::{Value, json};

fn spawn(args: &[&str]) -> Child {
    let mut command = Command::new(env!("CARGO_BIN_EXE_tela"));
    command.arg("mcp").args(args).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut command, 0x0800_0000);
    command.spawn().expect("tela mcp starts")
}

/// A child that is stopped, by its own handle, when the test ends.
struct Server(Child);

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

struct StdioClient {
    _server: Server,
    stdin: ChildStdin,
    lines: Receiver<String>,
    next: u64,
}

impl StdioClient {
    fn start() -> Self {
        let mut child = spawn(&[]);
        let (stdin, stdout) = (child.stdin.take().unwrap(), child.stdout.take().unwrap());
        let (send, lines) = channel();
        std::thread::spawn(move || BufReader::new(stdout).lines().map_while(Result::ok).for_each(|l| drop(send.send(l))));
        Self { _server: Server(child), stdin, lines, next: 1 }
    }

    fn send(&mut self, message: &Value) {
        writeln!(self.stdin, "{message}").unwrap();
        self.stdin.flush().unwrap();
    }

    fn request(&mut self, method: &str, params: Value) -> Value {
        let id = self.next;
        self.next += 1;
        self.send(&json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }));
        loop {
            let line = self.lines.recv_timeout(Duration::from_secs(120)).expect("an answer within two minutes");
            let message: Value = serde_json::from_str(&line).expect("a JSON line");
            if message["id"] == id {
                return message;
            }
        }
    }

    fn initialize(&mut self) -> Value {
        self.initialize_with(json!({}))
    }

    fn initialize_with(&mut self, capabilities: Value) -> Value {
        let answer = self.request("initialize", json!({ "protocolVersion": "2025-06-18", "capabilities": capabilities, "clientInfo": { "name": "test", "version": "1" } }));
        self.send(&json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }));
        answer
    }

    fn call(&mut self, tool: &str, arguments: Value) -> Value {
        self.request("tools/call", json!({ "name": tool, "arguments": arguments }))["result"].clone()
    }
}

/// The deck `ruta-seed.tela` with what it reads, as the arguments a model would send.
fn ruta() -> Value {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples");
    let mut files = HashMap::new();
    let mut binary = HashMap::new();
    let mut folders = vec![root.clone()];
    while let Some(dir) = folders.pop() {
        for entry in std::fs::read_dir(&dir).unwrap().flatten() {
            let path = entry.path();
            let name = path.strip_prefix(&root).unwrap().to_string_lossy().replace('\\', "/");
            if path.is_dir() {
                folders.push(path);
            } else if name.ends_with(".jpg") {
                binary.insert(name, BASE64.encode(std::fs::read(&path).unwrap()));
            } else if name.starts_with("ruta") && name.ends_with(".tela") || name.ends_with(".csv") {
                files.insert(name, std::fs::read_to_string(&path).unwrap());
            }
        }
    }
    json!({ "deck": files["ruta-seed.tela"], "files": files, "files_base64": binary })
}

fn text(result: &Value) -> &str {
    result["content"][0]["text"].as_str().unwrap_or_else(|| panic!("a text block first: {result}"))
}

#[test]
fn the_handshake_lists_the_five_tools() {
    let mut client = StdioClient::start();
    let hello = client.initialize();
    assert_eq!(hello["result"]["serverInfo"]["name"], "tela");
    assert!(hello["result"]["instructions"].as_str().unwrap().contains("tela_reference"));
    let tools = client.request("tools/list", json!({}))["result"]["tools"].clone();
    let mut names: Vec<&str> = tools.as_array().unwrap().iter().map(|t| t["name"].as_str().unwrap()).collect();
    names.sort();
    // A client that has not said it shows apps does not get `tela_edit`.
    assert_eq!(names, ["tela_build", "tela_check", "tela_reference", "tela_render", "tela_score"]);
    assert!(tools.as_array().unwrap().iter().all(|t| t["inputSchema"]["properties"]["deck"].is_object() || t["name"] == "tela_reference"), "every deck tool takes the deck");
}

#[test]
fn a_client_that_shows_apps_gets_the_editor() {
    let mut client = StdioClient::start();
    client.initialize_with(json!({ "extensions": { "io.modelcontextprotocol/ui": { "mimeTypes": ["text/html;profile=mcp-app"] } } }));
    let tools = client.request("tools/list", json!({}))["result"]["tools"].clone();
    let edit = tools.as_array().unwrap().iter().find(|t| t["name"] == "tela_edit").expect("tela_edit is listed");
    assert_eq!(edit["_meta"]["ui"]["resourceUri"], "ui://tela/editor");

    let listed = client.request("resources/list", json!({}))["result"]["resources"].clone();
    assert_eq!(listed[0]["uri"], "ui://tela/editor");
    assert_eq!(listed[0]["mimeType"], "text/html;profile=mcp-app");
    let page = client.request("resources/read", json!({ "uri": "ui://tela/editor" }))["result"]["contents"][0].clone();
    assert_eq!(page["mimeType"], "text/html;profile=mcp-app");
    let html = page["text"].as_str().unwrap();
    assert!(html.starts_with("<!doctype html>"), "{}", &html[..80]);
    let module = html.split(r#"<script id="tela-wasm" type="application/octet-stream">"#).nth(1).and_then(|s| s.split("</script>").next()).expect("the compiler is in the page");
    assert!(BASE64.decode(module).unwrap().starts_with(b"\0asm"), "a WebAssembly module");
    assert!(client.request("resources/read", json!({ "uri": "ui://tela/other" }))["error"].is_object());

    let mut args = ruta();
    args["name"] = json!("ruta-seed");
    let result = client.call("tela_edit", args);
    assert_eq!(result["isError"], false, "{result}");
    assert_eq!(text(&result), "`ruta-seed.tela` is open in the editor: 11 slides, no errors, no warnings. The person sees it and can change it; their changes reach you in your next turn.");
}

#[test]
fn check_returns_the_json_of_the_command_line() {
    let mut client = StdioClient::start();
    client.initialize();
    let clean: Value = serde_json::from_str(text(&client.call("tela_check", ruta()))).expect("JSON in the text");
    assert_eq!(clean["diagnostics"], json!([]));
    assert!(clean["slides"].as_u64().unwrap() > 3);

    let broken = client.call("tela_check", json!({ "deck": "slide\n  text \"fine\"\nslide\n  text missing\n" }));
    let broken: Value = serde_json::from_str(text(&broken)).unwrap();
    let first = &broken["diagnostics"][0];
    assert_eq!((first["line"].as_u64(), first["warning"].as_bool(), first["code"].as_str()), (Some(4), Some(false), Some("  text missing")), "{broken}");
}

#[test]
fn score_grades_the_deck() {
    let mut client = StdioClient::start();
    client.initialize();
    let scored: Value = serde_json::from_str(text(&client.call("tela_score", ruta()))).unwrap();
    assert!(scored["grade"].as_f64().is_some_and(|g| (0.0..=1.0).contains(&g)), "{scored}");
    assert!(scored["slides"].as_array().is_some_and(|s| !s.is_empty()));
}

#[test]
fn render_returns_png_images_of_the_chosen_slides() {
    let mut client = StdioClient::start();
    client.initialize();
    let mut arguments = ruta();
    arguments["slides"] = json!([2, 1]);
    let result = client.call("tela_render", arguments);
    let images: Vec<&Value> = result["content"].as_array().unwrap().iter().filter(|c| c["type"] == "image").collect();
    assert_eq!(images.len(), 2, "{result}");
    for image in images {
        assert_eq!(image["mimeType"], "image/png");
        let bytes = BASE64.decode(image["data"].as_str().unwrap()).unwrap();
        let info = png::Decoder::new(Cursor::new(bytes)).read_info().expect("a PNG that decodes").info().clone();
        assert_eq!((info.width, info.height), (960, 540), "scale 0.5 of 1920 x 1080");
    }

    let mut too_many = ruta();
    too_many["slides"] = json!([1, 2, 3, 4, 5, 6, 7, 8, 9]);
    let refused = client.call("tela_render", too_many);
    assert_eq!(refused["isError"], true);
    assert!(text(&refused).contains("at most 8"), "{refused}");

    let errors = client.call("tela_render", json!({ "deck": "slide\n  text missing\n" }));
    assert_eq!(errors["isError"], true);
    assert!(text(&errors).contains("\"line\":2"), "the errors come back: {errors}");
}

fn embedded(result: &Value) -> (String, Vec<u8>) {
    let resource = result["content"].as_array().unwrap().iter().find(|c| c["type"] == "resource").unwrap_or_else(|| panic!("an embedded resource: {result}"));
    let (mime, blob) = (resource["resource"]["mimeType"].as_str().unwrap(), resource["resource"]["blob"].as_str().unwrap());
    (mime.to_string(), BASE64.decode(blob).unwrap())
}

#[test]
fn build_returns_a_pdf_and_a_powerpoint_file() {
    let mut client = StdioClient::start();
    client.initialize();
    let (mime, pdf) = embedded(&client.call("tela_build", ruta()));
    assert_eq!(mime, "application/pdf");
    assert!(pdf.starts_with(b"%PDF"));

    let mut with_notes = ruta();
    with_notes["notes"] = json!(true);
    let (_, notes) = embedded(&client.call("tela_build", with_notes));
    assert!(notes.starts_with(b"%PDF") && notes != pdf, "the notes pages are another document");

    let mut as_pptx = ruta();
    as_pptx["format"] = json!("pptx");
    let (mime, pptx) = embedded(&client.call("tela_build", as_pptx));
    assert!(mime.ends_with("presentationml.presentation"));
    assert!(pptx.starts_with(b"PK"));
    zip::ZipArchive::new(Cursor::new(pptx)).expect("a zip package").by_name("ppt/presentation.xml").expect("a presentation inside");

    let refused = client.call("tela_build", json!({ "deck": "slide\n  text missing\n" }));
    assert_eq!(refused["isError"], true);
    assert!(refused["content"].as_array().unwrap().iter().all(|c| c["type"] != "resource"), "half a deck is not written");
}

#[test]
fn reference_gives_the_language() {
    let mut client = StdioClient::start();
    client.initialize();
    let tables = client.call("tela_reference", json!({}));
    assert!(text(&tables).contains("fill"), "the properties are in the tables");
    let guide = client.call("tela_reference", json!({ "part": "guide" }));
    assert!(text(&guide).starts_with("# Tela") && text(&guide).len() > text(&tables).len());
}

#[test]
fn a_file_that_is_not_base64_is_said_so() {
    let mut client = StdioClient::start();
    client.initialize();
    let result = client.call("tela_check", json!({ "deck": "slide\n", "files_base64": { "a.png": "!!" } }));
    assert_eq!(result["isError"], true);
    assert!(text(&result).contains("a.png"), "{result}");
}

/// One HTTP exchange: the status and the body.
fn http(addr: &str, method: &str, path: &str, body: &str) -> (u16, String) {
    let mut stream = TcpStream::connect(addr).unwrap();
    stream.set_read_timeout(Some(Duration::from_secs(120))).unwrap();
    write!(stream, "{method} {path} HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\nContent-Type: application/json\r\nAccept: application/json, text/event-stream\r\nContent-Length: {}\r\n\r\n{body}", body.len()).unwrap();
    let mut raw = Vec::new();
    stream.read_to_end(&mut raw).unwrap();
    let raw = String::from_utf8_lossy(&raw).into_owned();
    let (head, payload) = raw.split_once("\r\n\r\n").expect("a response");
    let status = head.split_whitespace().nth(1).unwrap().parse().unwrap();
    let payload = if head.to_ascii_lowercase().contains("transfer-encoding: chunked") {
        let mut out = String::new();
        let mut rest = payload;
        while let Some((size, tail)) = rest.split_once("\r\n") {
            let n = usize::from_str_radix(size.trim(), 16).unwrap_or(0);
            if n == 0 {
                break;
            }
            out.push_str(&tail[..n]);
            rest = &tail[n + 2..];
        }
        out
    } else {
        payload.to_string()
    };
    (status, payload)
}

#[test]
fn http_answers_only_on_the_path_with_the_token() {
    let token = "k3y-for-the-test-0123456789";
    let mut child = spawn(&["--http", "127.0.0.1:0", "--token", token]);
    let stderr = child.stderr.take().unwrap();
    let server = Server(child);
    let (send, heard) = channel();
    std::thread::spawn(move || BufReader::new(stderr).lines().map_while(Result::ok).for_each(|l| drop(send.send(l))));
    let line = heard.recv_timeout(Duration::from_secs(60)).expect("it says where it listens");
    let addr = line.split("http://").nth(1).and_then(|s| s.split('/').next()).expect("an address").to_string();

    let initialize = json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": { "protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": { "name": "test", "version": "1" } } }).to_string();
    let (status, body) = http(&addr, "POST", &format!("/mcp/{token}"), &initialize);
    assert_eq!(status, 200, "{body}");
    assert!(body.contains("\"tela\""), "{body}");

    let call = json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": { "name": "tela_check", "arguments": { "deck": "slide\n  text \"hi\"\n" } } }).to_string();
    let (status, body) = http(&addr, "POST", &format!("/mcp/{token}"), &call);
    assert_eq!(status, 200, "{body}");
    assert!(body.contains("diagnostics"), "{body}");

    for wrong in ["/mcp", "/mcp/", "/mcp/wrong-token-0123456789", &format!("/mcp/{token}/x"), "/"] {
        assert_eq!(http(&addr, "POST", wrong, &initialize).0, 404, "{wrong}");
    }
    drop(server);
}

#[test]
fn http_refuses_a_weak_token_and_a_token_without_http() {
    for args in [vec!["--http", "127.0.0.1:0", "--token", "short"], vec!["--token", "a-token-long-enough-1234"]] {
        let out = spawn(&args).wait_with_output().unwrap();
        assert!(!out.status.success(), "{args:?}");
        assert!(!out.stderr.is_empty());
    }
}
