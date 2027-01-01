//! Builds the editor's interface (`ui/`, Solid and TypeScript, with bun) and puts its files inside the executable, so
//! `tela serve` is one file with nothing beside it.

use std::path::{Path, PathBuf};
use std::process::Command;

fn bun(args: &[&str], dir: &Path, env: &[(&str, &str)]) {
    // On Windows bun may be installed as `bun.cmd`, which `bun` alone does not find.
    let ran = ["bun", "bun.cmd"].iter().find_map(|exe| Command::new(exe).args(args).current_dir(dir).envs(env.iter().copied()).status().ok());
    match ran {
        Some(s) if s.success() => {}
        Some(s) => panic!("`bun {}` in ui/ failed ({s})", args.join(" ")),
        None => panic!("the editor's interface is built with bun: install it from https://bun.sh"),
    }
}

fn files(dir: &Path, out: &mut Vec<PathBuf>) {
    for e in std::fs::read_dir(dir).expect("ui/dist").flatten() {
        let p = e.path();
        if p.is_dir() {
            files(&p, out);
        } else {
            out.push(p);
        }
    }
}

/// The editor for a chat (`tela mcp`): the page in one file, and the WebAssembly module it runs, built by a cargo of
/// its own in a folder of its own. A release takes the module's small build; any other build its quick one.
fn editor_for_chat(ui: &Path, out: &Path) {
    let version = std::env::var("CARGO_PKG_VERSION").expect("cargo sets the version");
    bun(&["run", "build:chat"], ui, &[("TELA_VERSION", &version)]);
    let page = ui.join("dist-chat").join("chat.html").canonicalize().expect("ui/dist-chat/chat.html after the build");

    let manifest = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").expect("cargo sets the manifest folder"));
    for watched in ["src", "wasm/src", "wasm/Cargo.toml", "fonts", "Cargo.toml", "Cargo.lock"] {
        println!("cargo:rerun-if-changed={watched}");
    }
    let target = std::env::var_os("CARGO_TARGET_DIR").map_or_else(|| manifest.join("target"), PathBuf::from).join("editor-wasm");
    let profile = if std::env::var("PROFILE").as_deref() == Ok("release") { "wasm" } else { "wasm-dev" };
    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let mut nested = Command::new(cargo);
    nested.args(["build", "-p", "tela-wasm", "--target", "wasm32-unknown-unknown", "--profile", profile]).arg("--target-dir").arg(&target).current_dir(&manifest);
    // What cargo tells this script about the outer build must not reach the inner one, which builds for another target.
    for (key, _) in std::env::vars_os() {
        let key = key.to_string_lossy();
        let outer = ["CARGO_FEATURE_", "CARGO_CFG_", "CARGO_PKG_", "CARGO_MANIFEST_"].iter().any(|p| key.starts_with(p))
            || ["CARGO_ENCODED_RUSTFLAGS", "CARGO_PRIMARY_PACKAGE", "CARGO_TARGET_DIR", "CARGO_BUILD_TARGET", "RUSTC_WORKSPACE_WRAPPER", "TARGET", "HOST", "OUT_DIR", "PROFILE", "OPT_LEVEL", "DEBUG", "NUM_JOBS", "RUSTC_LINKER"].contains(&key.as_ref());
        if outer {
            nested.env_remove(key.as_ref());
        }
    }
    let built = nested.status().expect("cargo, to build the WebAssembly module");
    assert!(built.success(), "the WebAssembly module did not build: `rustup target add wasm32-unknown-unknown` adds the target it needs");
    let module = target.join("wasm32-unknown-unknown").join(profile).join("tela_wasm.wasm");
    let source = format!(
        "/// The editor's page for a chat, in one file.\npub const EDITOR_PAGE: &str = include_str!({:?});\n/// The compiler the page runs.\npub const EDITOR_WASM: &[u8] = include_bytes!({:?});\n",
        page.to_string_lossy(),
        module.to_string_lossy()
    );
    std::fs::write(out.join("editor.rs"), source).expect("the editor for a chat");
}

fn main() {
    // Only the editor's server and `tela mcp` carry the interface; the library alone (the WebAssembly module) needs no bun.
    let (serve, mcp) = (std::env::var_os("CARGO_FEATURE_SERVE").is_some(), std::env::var_os("CARGO_FEATURE_MCP").is_some());
    if !serve {
        return;
    }
    let ui = Path::new("ui");
    for watched in ["ui/src", "ui/index.html", "ui/chat.html", "ui/package.json", "ui/bun.lock", "ui/vite.config.ts", "ui/vite.chat.config.ts", "ui/tsconfig.json", "suite"] {
        println!("cargo:rerun-if-changed={watched}");
    }
    if !ui.join("node_modules").exists() {
        bun(&["install", "--frozen-lockfile"], ui, &[]);
    }
    let out = PathBuf::from(std::env::var("OUT_DIR").expect("cargo sets OUT_DIR"));
    if mcp {
        editor_for_chat(ui, &out);
    }
    bun(&["run", "build"], ui, &[]);
    let dist = ui.join("dist").canonicalize().expect("ui/dist after the build");
    let mut all = Vec::new();
    files(&dist, &mut all);
    all.sort();
    let kind = |p: &Path| match p.extension().and_then(|e| e.to_str()).unwrap_or("") {
        "html" => "text/html; charset=utf-8",
        "js" => "text/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "svg" => "image/svg+xml",
        "woff2" => "font/woff2",
        "png" => "image/png",
        _ => "application/octet-stream",
    };
    let mut table = String::from("/// The editor's interface: its path in the page, its type, its bytes.\npub const UI: &[(&str, &str, &[u8])] = &[\n");
    for p in &all {
        let rel = p.strip_prefix(&dist).expect("inside dist").to_string_lossy().replace('\\', "/");
        table.push_str(&format!("    (\"/{rel}\", \"{}\", include_bytes!({:?})),\n", kind(p), p.to_string_lossy()));
    }
    table.push_str("];\n");
    std::fs::write(out.join("ui_files.rs"), table).expect("the table of the interface");
}
