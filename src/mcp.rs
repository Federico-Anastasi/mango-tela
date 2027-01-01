//! `tela mcp`: the compiler as tools for a model, over the Model Context Protocol on stdio or streamable HTTP.
//!
//! The server keeps nothing: a deck lives in the conversation, and every call carries the deck and the files it reads.
//! Everything is compiled in memory; nothing is written to disk.

use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64;
use rmcp::handler::server::router::tool::ToolRouter;
use rmcp::handler::server::wrapper::Parameters;
use rmcp::model::{
    CallToolResult, ContentBlock, Implementation, ListResourcesResult, ListToolsResult, MetaObject, PaginatedRequestParams, ReadResourceRequestParams, ReadResourceResponse, ReadResourceResult, Resource,
    ResourceContents, ServerCapabilities, ServerConfig,
};
use rmcp::service::RequestContext;
use rmcp::transport::streamable_http_server::session::never::NeverSessionManager;
use rmcp::transport::streamable_http_server::{StreamableHttpServerConfig, StreamableHttpService};
use rmcp::{ErrorData, RoleServer, ServerHandler, ServiceExt, tool, tool_handler, tool_router};
use schemars::JsonSchema;
use serde::Deserialize;
use tokio::sync::Semaphore;

use crate::fonts::FontSet;
use crate::{Compiled, api, compile, pdf, pptx, props, score};

/// A request body above this is refused.
const MAX_REQUEST_BYTES: usize = 25 * 1024 * 1024;
/// A call that runs longer than this is answered with an error.
const CALL_LIMIT: Duration = Duration::from_secs(60);
/// Slides drawn by one `tela_render` call.
const MAX_SLIDES: usize = 8;
const DEFAULT_SCALE: f32 = 0.5;
const MAX_SCALE: f32 = 2.0;
const GUIDE: &str = include_str!("../docs/TELA.md");

// The editor for a chat, built by `build.rs`: `EDITOR_PAGE`, the page in one file, and `EDITOR_WASM`, the compiler it
// runs.
include!(concat!(env!("OUT_DIR"), "/editor.rs"));
/// The page a host shows when `tela_edit` is called (an MCP App, extension `io.modelcontextprotocol/ui`).
const EDITOR_URI: &str = "ui://tela/editor";
const APP_MIME: &str = "text/html;profile=mcp-app";
const APPS: &str = "io.modelcontextprotocol/ui";

/// The page with the compiler written into it, made once: the page reads it from the element `tela-wasm`.
fn editor_page() -> &'static str {
    static PAGE: OnceLock<String> = OnceLock::new();
    PAGE.get_or_init(|| {
        let module = format!(r#"<script id="tela-wasm" type="application/octet-stream">{}</script>"#, BASE64.encode(EDITOR_WASM));
        let end = EDITOR_PAGE.rfind("</body>").expect("the editor's page has a body");
        format!("{}{module}{}", &EDITOR_PAGE[..end], &EDITOR_PAGE[end..])
    })
}

fn opens_editor() -> MetaObject {
    MetaObject(serde_json::json!({ "ui": { "resourceUri": EDITOR_URI } }).as_object().cloned().expect("an object"))
}

const INSTRUCTIONS: &str = "\
Tela is a language for slides: a deck is a text file, one element per line, children indented under their parent. \
This server holds no state: every call carries the whole deck and the files it reads. \
First read the language with tela_reference (part \"guide\"): anything not in it does not exist. \
Then write the deck, run tela_check until it has no error and no warning, run tela_render and look at the slides, \
fix what you see, and finish with tela_build for the PDF or the PowerPoint file. When the person wants to see the slides or change them by hand, open the deck with tela_edit. tela_score says what is almost but \
not quite in order (edges, gaps, sizes, colours) and where words sit over words.";

/// The deck and everything it reads.
#[derive(Deserialize, JsonSchema)]
struct DeckArgs {
    /// The deck: the whole text of a `.tela` file.
    deck: String,
    /// Text files the deck reads, by the path the deck writes: libraries (`use "brand.tela"`), data (`csv("sales.csv")`).
    #[serde(default)]
    files: HashMap<String, String>,
    /// Binary files the deck reads (pictures, font files), as base64, by the path the deck writes.
    #[serde(default)]
    files_base64: HashMap<String, String>,
}

#[derive(Deserialize, JsonSchema)]
struct EditArgs {
    #[serde(flatten)]
    deck: DeckArgs,
    /// The deck's file name, as the person will see it and get it back when they export: `pitch` or `pitch.tela`.
    /// Default `deck`.
    name: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
struct RenderArgs {
    #[serde(flatten)]
    deck: DeckArgs,
    /// The slides to draw, counted from 1. Default: the first eight. At most eight per call.
    slides: Option<Vec<usize>>,
    /// Pixels per pixel of the slide: 1 draws a 1920 pixel wide slide. Default 0.5, at most 2.
    scale: Option<f32>,
}

#[derive(Deserialize, JsonSchema, Clone, Copy)]
#[serde(rename_all = "lowercase")]
enum Format {
    Pdf,
    Pptx,
}

#[derive(Deserialize, JsonSchema)]
struct BuildArgs {
    #[serde(flatten)]
    deck: DeckArgs,
    /// `pdf` (default) or `pptx` (a PowerPoint file with editable shapes, text, lists, tables and notes).
    format: Option<Format>,
    /// For a PDF: each slide above its speaker notes, as pages to print. A PowerPoint file always carries the notes.
    notes: Option<bool>,
}

#[derive(Deserialize, JsonSchema, Clone, Copy)]
#[serde(rename_all = "lowercase")]
enum Part {
    Reference,
    Guide,
}

#[derive(Deserialize, JsonSchema)]
struct ReferenceArgs {
    /// `reference` (default): every element and property in two tables. `guide`: the whole language guide, with
    /// examples, followed by those tables.
    part: Option<Part>,
}

impl DeckArgs {
    /// The source and the files the deck reads.
    fn open(self) -> Result<(String, HashMap<String, Vec<u8>>), String> {
        let key = |path: &str| path.strip_prefix("./").unwrap_or(path).to_string();
        let mut files: HashMap<String, Vec<u8>> = self.files.into_iter().map(|(p, t)| (key(&p), t.into_bytes())).collect();
        for (path, data) in self.files_base64 {
            let bytes = BASE64.decode(data.trim()).map_err(|e| format!("files_base64 \"{path}\" is not base64: {e}"))?;
            files.insert(key(&path), bytes);
        }
        Ok((self.deck, files))
    }
}

/// A deck compiled; the slide pictures and files are made from it.
fn compiled(source: &str, files: &HashMap<String, Vec<u8>>) -> (Compiled, FontSet) {
    let mut fonts = FontSet::new();
    let c = compile(source, files, &mut fonts);
    (c, fonts)
}

/// Nothing is drawn or written while the deck has errors; the model is told what they are.
fn refuse_errors(source: &str, files: &HashMap<String, Vec<u8>>, c: &Compiled) -> Result<(), String> {
    let errors = c.diagnostics.iter().filter(|d| !d.warning).count();
    if errors == 0 {
        return Ok(());
    }
    Err(format!("{errors} error(s) in the deck, so nothing was made. Fix them first:\n{}", api::check_json(source, files, c)))
}

fn warnings(c: &Compiled) -> Option<ContentBlock> {
    let lines: Vec<String> = c.diagnostics.iter().filter(|d| d.warning).map(|d| format!("line {}: {}", d.line, d.message)).collect();
    (!lines.is_empty()).then(|| ContentBlock::text(format!("{} warning(s), each a defect someone will see (tela_check has the lines of code):\n{}", lines.len(), lines.join("\n"))))
}

#[derive(Clone)]
pub struct Tela {
    tool_router: ToolRouter<Self>,
    /// Calls running at once: the compiler is CPU work.
    slots: Arc<Semaphore>,
}

impl Tela {
    pub fn new() -> Self {
        let slots = std::thread::available_parallelism().map_or(2, usize::from);
        Self { tool_router: Self::tool_router(), slots: Arc::new(Semaphore::new(slots)) }
    }

    /// Runs `job` off the async threads, within the time limit. A slot stays taken until the job itself ends, so calls
    /// that timed out cannot pile up.
    async fn run(&self, job: impl FnOnce() -> Result<Vec<ContentBlock>, String> + Send + 'static) -> Result<CallToolResult, ErrorData> {
        let permit = self.slots.clone().acquire_owned().await.map_err(|e| ErrorData::internal_error(e.to_string(), None))?;
        let task = tokio::task::spawn_blocking(move || {
            let _permit = permit;
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(job)).unwrap_or_else(|_| Err(String::from("the compiler failed on this deck; this is a bug in Tela")))
        });
        let outcome = match tokio::time::timeout(CALL_LIMIT, task).await {
            Ok(Ok(outcome)) => outcome,
            Ok(Err(e)) => Err(e.to_string()),
            Err(_) => Err(format!("the call took longer than {} seconds and was given up; use a smaller deck or fewer slides", CALL_LIMIT.as_secs())),
        };
        Ok(match outcome {
            Ok(content) => CallToolResult::success(content),
            Err(message) => CallToolResult::error(vec![ContentBlock::text(message)]),
        })
    }
}

impl Default for Tela {
    fn default() -> Self {
        Self::new()
    }
}

#[tool_router]
impl Tela {
    #[tool(
        name = "tela_check",
        description = "Compile a Tela deck and list every error and warning, each with its line number and the line of code it is about. Returns JSON: {\"slides\": n, \"diagnostics\": [{\"line\", \"message\", \"warning\", \"code\"}]}. An error stops a slide from being drawn; a warning is a defect someone will see (text spilling out of its box, too little contrast, a title ending on one word). A finished deck has neither. Run it after every change.",
        annotations(title = "Check a Tela deck", read_only_hint = true, destructive_hint = false, idempotent_hint = true, open_world_hint = false)
    )]
    async fn tela_check(&self, Parameters(args): Parameters<DeckArgs>) -> Result<CallToolResult, ErrorData> {
        self.run(move || {
            let (source, files) = args.open()?;
            let (c, _) = compiled(&source, &files);
            Ok(vec![ContentBlock::text(api::check_json(&source, &files, &c).to_string())])
        })
        .await
    }

    #[tool(
        name = "tela_score",
        description = "Measure how well a Tela deck is made, on the laid-out slides: what must not happen (words over words, words that do not stand out from what is behind them, words off the slide) and what is almost but not quite in order (edges, gaps, sizes and colours that nearly match, the same element a few pixels off from slide to slide). Returns JSON with a grade from 0 to 1 for the deck and for each slide, the faults that cost it, and the raw measures. Use it after tela_check is clean, to find what to tidy.",
        annotations(title = "Score a Tela deck", read_only_hint = true, destructive_hint = false, idempotent_hint = true, open_world_hint = false)
    )]
    async fn tela_score(&self, Parameters(args): Parameters<DeckArgs>) -> Result<CallToolResult, ErrorData> {
        self.run(move || {
            let (source, files) = args.open()?;
            let (c, fonts) = compiled(&source, &files);
            let measured = score::score(&c, &fonts);
            let graded = score::grade(&measured, &score::Calibration::built_in());
            Ok(vec![ContentBlock::text(api::score_json(&measured, &graded).to_string())])
        })
        .await
    }

    #[tool(
        name = "tela_render",
        description = "Draw slides of a Tela deck as PNG images, as the editor shows them, so that you can look at them. Looking is part of the work: the checks do not see everything. Nothing is drawn while the deck has errors (they are returned instead). Draws the first eight slides by default; pass `slides` to choose, at most eight per call. The default scale 0.5 gives images 960 pixels wide.",
        annotations(title = "Draw slides as images", read_only_hint = true, destructive_hint = false, idempotent_hint = true, open_world_hint = false)
    )]
    async fn tela_render(&self, Parameters(args): Parameters<RenderArgs>) -> Result<CallToolResult, ErrorData> {
        self.run(move || {
            let (slides, scale) = (args.slides, args.scale.unwrap_or(DEFAULT_SCALE));
            if !(scale > 0.0 && scale <= MAX_SCALE) {
                return Err(format!("scale takes a number above 0, up to {MAX_SCALE}"));
            }
            let (source, files) = args.deck.open()?;
            let (c, fonts) = compiled(&source, &files);
            refuse_errors(&source, &files, &c)?;
            let total = c.pages.len();
            if total == 0 {
                return Err(String::from("the deck has no slides"));
            }
            let chosen: Vec<usize> = match slides {
                Some(mut list) => {
                    let mut seen = std::collections::HashSet::new();
                    list.retain(|n| seen.insert(*n));
                    if let Some(bad) = list.iter().find(|n| **n < 1 || **n > total) {
                        return Err(format!("slide {bad} does not exist: the deck has {total} slides, counted from 1"));
                    }
                    if list.len() > MAX_SLIDES {
                        return Err(format!("at most {MAX_SLIDES} slides per call: ask for the others in another call"));
                    }
                    list
                }
                None => (1..=total.min(MAX_SLIDES)).collect(),
            };
            let mut content = Vec::new();
            for n in &chosen {
                content.push(ContentBlock::text(format!("Slide {n} of {total}")));
                let bytes = crate::png::page(&c.pages[n - 1], &fonts, scale)?;
                content.push(ContentBlock::image(BASE64.encode(bytes), "image/png"));
            }
            if total > chosen.len() && chosen.len() == MAX_SLIDES {
                content.push(ContentBlock::text(format!("The deck has {total} slides; pass `slides` to see the others.")));
            }
            content.extend(warnings(&c));
            Ok(content)
        })
        .await
    }

    #[tool(
        name = "tela_build",
        description = "Write the finished deck as a file: a PDF (optionally with each slide over its speaker notes) or a PowerPoint .pptx with editable shapes, text, lists, tables and notes. Returned as an embedded resource with its MIME type. Nothing is written while the deck has errors (they are returned instead). Run tela_check and tela_render first.",
        annotations(title = "Build a PDF or PowerPoint file", read_only_hint = true, destructive_hint = false, idempotent_hint = true, open_world_hint = false)
    )]
    async fn tela_build(&self, Parameters(args): Parameters<BuildArgs>) -> Result<CallToolResult, ErrorData> {
        self.run(move || {
            let (format, notes) = (args.format.unwrap_or(Format::Pdf), args.notes.unwrap_or(false));
            let (source, files) = args.deck.open()?;
            let (c, mut fonts) = compiled(&source, &files);
            refuse_errors(&source, &files, &c)?;
            if c.pages.is_empty() {
                return Err(String::from("the deck has no slides"));
            }
            let (bytes, uri, mime, extra) = match format {
                Format::Pdf => {
                    let bytes = if notes { pdf::notes_document(&c.pages, &mut fonts)? } else { pdf::document(&c.pages, &fonts)? };
                    (bytes, "tela://deck.pdf", "application/pdf", Vec::new())
                }
                Format::Pptx => {
                    let exported = pptx::document(&c, &fonts, &pptx::Options { reflow: false, strict: false })?;
                    let lines: Vec<String> = exported.warnings.iter().map(|d| format!("line {}: {}", d.line, d.message)).collect();
                    (exported.bytes, "tela://deck.pptx", "application/vnd.openxmlformats-officedocument.presentationml.presentation", lines)
                }
            };
            let mut content = vec![ContentBlock::text(format!("{} slides, {} KB", c.pages.len(), bytes.len().div_ceil(1024)))];
            content.push(ContentBlock::resource(ResourceContents::blob(BASE64.encode(bytes), uri).with_mime_type(mime)));
            content.extend(warnings(&c));
            if !extra.is_empty() {
                content.push(ContentBlock::text(format!("PowerPoint cannot draw this exactly:\n{}", extra.join("\n"))));
            }
            Ok(content)
        })
        .await
    }

    #[tool(
        name = "tela_edit",
        description = "Open a Tela deck in the editor, inside the conversation, for the person to see it and change it themselves: drag elements, write in the texts, add pictures, present, and export it as PDF or PowerPoint. Pass the whole deck and the files it reads, as for tela_check. What the person changes comes back to you as context in your next turn, as the files they now are: from then on, work from that version. Use it when the person wants to see the slides or adjust them by hand; it does not replace tela_check.",
        annotations(title = "Open the deck in the editor", read_only_hint = true, destructive_hint = false, idempotent_hint = true, open_world_hint = false),
        meta = opens_editor()
    )]
    async fn tela_edit(&self, Parameters(args): Parameters<EditArgs>) -> Result<CallToolResult, ErrorData> {
        self.run(move || {
            let name = args.name.unwrap_or_else(|| String::from("deck"));
            let file = if name.ends_with(".tela") { name } else { format!("{name}.tela") };
            let (source, files) = args.deck.open()?;
            let (c, _) = compiled(&source, &files);
            let errors = c.diagnostics.iter().filter(|d| !d.warning).count();
            let count = |n: usize, one: &str| match n {
                0 => format!("no {one}s"),
                1 => format!("1 {one}"),
                n => format!("{n} {one}s"),
            };
            Ok(vec![ContentBlock::text(format!(
                "`{file}` is open in the editor: {}, {}, {}. The person sees it and can change it; their changes reach you in your next turn.",
                count(c.pages.len(), "slide"),
                count(errors, "error"),
                count(c.diagnostics.len() - errors, "warning")
            ))])
        })
        .await
    }

    #[tool(
        name = "tela_reference",
        description = "The Tela language, for a model that has not seen it. part `guide` is the whole guide (syntax, layout, text, variables and loops, definitions and libraries, images, lists, tables, plots, notes, errors) followed by the reference; part `reference` (default) is only the two tables listing every element and every property with its values. Read the guide before writing a deck: anything that is not in it does not exist.",
        annotations(title = "The Tela language", read_only_hint = true, destructive_hint = false, idempotent_hint = true, open_world_hint = false)
    )]
    async fn tela_reference(&self, Parameters(args): Parameters<ReferenceArgs>) -> Result<CallToolResult, ErrorData> {
        let text = match args.part.unwrap_or(Part::Reference) {
            Part::Reference => props::reference(),
            Part::Guide => GUIDE.to_string(),
        };
        Ok(CallToolResult::success(vec![ContentBlock::text(text)]))
    }
}

#[tool_handler(router = self.tool_router)]
impl ServerHandler for Tela {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().enable_resources().build())
            .with_server_info(Implementation::new("tela", env!("CARGO_PKG_VERSION")).with_title("Tela, slides as text"))
            .with_instructions(INSTRUCTIONS)
    }

    /// The tools; `tela_edit` only for a client that shows apps, or one that has not said what it shows (a stateless
    /// HTTP call carries no handshake).
    async fn list_tools(&self, _request: Option<PaginatedRequestParams>, context: RequestContext<RoleServer>) -> Result<ListToolsResult, ErrorData> {
        let shows_apps = context.peer.peer_info().is_none_or(|client| client.capabilities.extensions.as_ref().is_some_and(|e| e.contains_key(APPS)));
        let tools = self.tool_router.list_all().into_iter().filter(|t| shows_apps || t.name != "tela_edit").collect();
        Ok(ListToolsResult::with_all_items(tools))
    }

    async fn list_resources(&self, _request: Option<PaginatedRequestParams>, _context: RequestContext<RoleServer>) -> Result<ListResourcesResult, ErrorData> {
        let page = Resource::new(EDITOR_URI, "tela-editor").with_title("The Tela editor").with_mime_type(APP_MIME);
        Ok(ListResourcesResult::with_all_items(vec![page]))
    }

    async fn read_resource(&self, request: ReadResourceRequestParams, _context: RequestContext<RoleServer>) -> Result<ReadResourceResponse, ErrorData> {
        if request.uri != EDITOR_URI {
            return Err(ErrorData::resource_not_found(format!("no resource {}: the server has only {EDITOR_URI}", request.uri), None));
        }
        let page = ResourceContents::TextResourceContents { uri: EDITOR_URI.to_string(), mime_type: Some(APP_MIME.to_string()), text: editor_page().to_string(), meta: None };
        Ok(ReadResourceResult::new(vec![page]).into())
    }
}

/// The server on stdin and stdout, until the client closes them.
pub fn run_stdio() -> Result<(), String> {
    runtime()?.block_on(async {
        let running = Tela::new().serve(rmcp::transport::stdio()).await.map_err(|e| e.to_string())?;
        running.waiting().await.map(|_| ()).map_err(|e| e.to_string())
    })
}

/// The server over streamable HTTP at `/mcp`, or at `/mcp/<token>` with a token; any other path is a 404. Says on
/// stderr where it listens.
pub fn run_http(addr: SocketAddr, token: Option<&str>) -> Result<(), String> {
    let path = match token {
        None => String::from("/mcp"),
        Some(t) if t.len() >= 16 && t.bytes().all(|b| b.is_ascii_alphanumeric() || b"-._~".contains(&b)) => format!("/mcp/{t}"),
        Some(_) => return Err(String::from("--token takes at least 16 letters, digits, - . _ or ~")),
    };
    runtime()?.block_on(async {
        let listener = tokio::net::TcpListener::bind(addr).await.map_err(|e| format!("{addr}: {e}"))?;
        let bound = listener.local_addr().map_err(|e| e.to_string())?;
        // Without a secret in the path only the machine itself may reach the server; behind a name, the secret is the guard.
        let mut config = StreamableHttpServerConfig::default().with_legacy_session_mode(false).with_json_response(true).with_max_request_body_bytes(MAX_REQUEST_BYTES);
        if token.is_some() {
            config = config.disable_allowed_hosts();
        }
        let stop = config.cancellation_token.clone();
        let tela = Tela::new();
        let service = StreamableHttpService::new(move || Ok(tela.clone()), Arc::new(NeverSessionManager::default()), config);
        let router = axum::Router::new().route_service(&path, service);
        eprintln!("tela mcp: listening on http://{bound}{}", if token.is_some() { "/mcp/<token>" } else { "/mcp" });
        axum::serve(listener, router)
            .with_graceful_shutdown(async move {
                let _ = tokio::signal::ctrl_c().await;
                stop.cancel();
            })
            .await
            .map_err(|e| e.to_string())
    })
}

fn runtime() -> Result<tokio::runtime::Runtime, String> {
    tokio::runtime::Builder::new_multi_thread().enable_all().build().map_err(|e| e.to_string())
}
