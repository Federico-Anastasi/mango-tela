//! Tela's compiler as a WebAssembly module with a plain C interface, for a page to run the editor's calls with no
//! server (`ui/src/tela-wasm.ts` loads it).
//!
//! The folder's files (libraries, data, images, fonts) are put in memory with `tela_set_file`; a deck is named by its
//! path from that folder and its text is passed with each call. Every call takes its arguments as UTF-8 or raw bytes
//! in the module's memory (`tela_alloc` makes room, the caller writes, then frees), returns 0 or 1, and leaves its
//! answer in the output buffer (`tela_out_ptr`, `tela_out_len`): the result on 0, the error's words on 1. The answer
//! lasts until the next call.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::panic;

use mango_tela::api::{self, DeckFiles, Stored, stored};
use mango_tela::fonts::FontSet;
use mango_tela::score;

struct Engine {
    files: BTreeMap<String, Stored>,
    fonts: FontSet,
}

thread_local! {
    static ENGINE: RefCell<Option<Engine>> = const { RefCell::new(None) };
    static OUT: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
    static PANIC: RefCell<String> = const { RefCell::new(String::new()) };
}

/// Room for `len` bytes the caller fills before a call.
#[unsafe(no_mangle)]
pub extern "C" fn tela_alloc(len: usize) -> *mut u8 {
    let mut room = Vec::<u8>::with_capacity(len.max(1));
    let ptr = room.as_mut_ptr();
    std::mem::forget(room);
    ptr
}

/// # Safety
/// `ptr` and `len` are those given to `tela_alloc`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tela_free(ptr: *mut u8, len: usize) {
    drop(unsafe { Vec::from_raw_parts(ptr, 0, len.max(1)) });
}

#[unsafe(no_mangle)]
pub extern "C" fn tela_out_ptr() -> *const u8 {
    OUT.with_borrow(|o| o.as_ptr())
}

#[unsafe(no_mangle)]
pub extern "C" fn tela_out_len() -> usize {
    OUT.with_borrow(Vec::len)
}

/// Why the last call trapped, if one did: a panic cannot be unwound, so the module is to be made again.
#[unsafe(no_mangle)]
pub extern "C" fn tela_panic_ptr() -> *const u8 {
    PANIC.with_borrow(|p| p.as_ptr())
}

#[unsafe(no_mangle)]
pub extern "C" fn tela_panic_len() -> usize {
    PANIC.with_borrow(String::len)
}

/// Loads the built-in fonts; the first call to anything else would do it, this one makes the cost explicit.
#[unsafe(no_mangle)]
pub extern "C" fn tela_init() {
    ENGINE.with_borrow_mut(|e| {
        if e.is_none() {
            panic::set_hook(Box::new(|info| PANIC.with_borrow_mut(|p| *p = info.to_string())));
            *e = Some(Engine { files: BTreeMap::new(), fonts: FontSet::new() });
        }
    });
}

fn bytes<'a>(ptr: *const u8, len: usize) -> &'a [u8] {
    if len == 0 { &[] } else { unsafe { std::slice::from_raw_parts(ptr, len) } }
}

fn text<'a>(ptr: *const u8, len: usize) -> Result<&'a str, String> {
    std::str::from_utf8(bytes(ptr, len)).map_err(|e| format!("not UTF-8 text: {e}"))
}

fn answer(done: Result<Vec<u8>, String>) -> i32 {
    let (code, out) = match done {
        Ok(out) => (0, out),
        Err(e) => (1, e.into_bytes()),
    };
    OUT.with_borrow_mut(|o| *o = out);
    code
}

fn with_engine<T>(f: impl FnOnce(&mut Engine) -> Result<T, String>) -> Result<T, String> {
    tela_init();
    ENGINE.with_borrow_mut(|e| f(e.as_mut().expect("made by tela_init")))
}

/// A file of the folder, by its path from the folder with forward slashes: replaces the one it had.
#[unsafe(no_mangle)]
pub extern "C" fn tela_set_file(path: *const u8, path_len: usize, data: *const u8, data_len: usize) -> i32 {
    answer(text(path, path_len).and_then(|p| with_engine(|e| Ok(_ = e.files.insert(p.to_string(), stored(bytes(data, data_len).to_vec()))))).map(|()| Vec::new()))
}

/// Takes a file away; a path with `/` at its end takes the folder and everything in it.
#[unsafe(no_mangle)]
pub extern "C" fn tela_remove_file(path: *const u8, path_len: usize) -> i32 {
    answer(
        text(path, path_len)
            .and_then(|p| {
                with_engine(|e| {
                    e.files.retain(|k, _| if p.ends_with('/') { !k.starts_with(p) } else { k != p });
                    Ok(())
                })
            })
            .map(|()| Vec::new()),
    )
}

/// The files the folder holds now, as JSON: path and version of each.
#[unsafe(no_mangle)]
pub extern "C" fn tela_list_files() -> i32 {
    answer(with_engine(|e| Ok(serde_json::Value::Object(e.files.iter().map(|(k, f)| (k.clone(), f.version.into())).collect()).to_string().into_bytes())))
}

/// The bytes of a file of the folder.
#[unsafe(no_mangle)]
pub extern "C" fn tela_get_file(path: *const u8, path_len: usize) -> i32 {
    answer(text(path, path_len).and_then(|p| with_engine(|e| e.files.get(p).map(|f| f.data.to_vec()).ok_or_else(|| format!("no file {p}")))))
}

/// The elements, properties and fonts of the language, as the editor reads them (`GET /language`).
#[unsafe(no_mangle)]
pub extern "C" fn tela_language() -> i32 {
    answer(with_engine(|e| Ok(api::language_json(&e.fonts).into_bytes())))
}

/// The deck at `path` compiled for the editor (`POST /compile`).
#[unsafe(no_mangle)]
pub extern "C" fn tela_compile(path: *const u8, path_len: usize, source: *const u8, source_len: usize) -> i32 {
    answer(text(path, path_len).and_then(|p| {
        let s = text(source, source_len)?;
        with_engine(|e| Ok(api::compile_json(&DeckFiles::of(e.files.clone(), p), &mut e.fonts, s).into_bytes()))
    }))
}

/// `tela check --json` of the deck at `path`.
#[unsafe(no_mangle)]
pub extern "C" fn tela_check(path: *const u8, path_len: usize, source: *const u8, source_len: usize) -> i32 {
    answer(text(path, path_len).and_then(|p| {
        let s = text(source, source_len)?;
        with_engine(|e| {
            let files = DeckFiles::of(e.files.clone(), p);
            let c = mango_tela::compile(s, &files, &mut e.fonts);
            Ok(api::check_json(s, &files, &c).to_string().into_bytes())
        })
    }))
}

/// `tela score --json` of the deck at `path`, against the built-in ranges.
#[unsafe(no_mangle)]
pub extern "C" fn tela_score(path: *const u8, path_len: usize, source: *const u8, source_len: usize) -> i32 {
    answer(text(path, path_len).and_then(|p| {
        let s = text(source, source_len)?;
        with_engine(|e| {
            let c = mango_tela::compile(s, &DeckFiles::of(e.files.clone(), p), &mut e.fonts);
            let r = score::score(&c, &e.fonts);
            Ok(api::score_json(&r, &score::grade(&r, &score::Calibration::built_in())).to_string().into_bytes())
        })
    }))
}

/// The ways to put an element where a drag lets it go (`POST /fit`); `body` is the request as JSON.
#[unsafe(no_mangle)]
pub extern "C" fn tela_fit(path: *const u8, path_len: usize, body: *const u8, body_len: usize) -> i32 {
    answer(text(path, path_len).and_then(|p| {
        let b = text(body, body_len)?;
        with_engine(|e| api::fit_json(&DeckFiles::of(e.files.clone(), p), &mut e.fonts, b).map(|v| v.to_string().into_bytes()))
    }))
}

/// A gesture of the editor, or a question about the source (`POST /edit`); `body` is the request as JSON.
#[unsafe(no_mangle)]
pub extern "C" fn tela_edit(body: *const u8, body_len: usize) -> i32 {
    answer(text(body, body_len).and_then(api::edit_json).map(|v| v.to_string().into_bytes()))
}

/// The deck as a PDF (`notes` not 0: each slide over its speaker notes).
#[unsafe(no_mangle)]
pub extern "C" fn tela_pdf(path: *const u8, path_len: usize, source: *const u8, source_len: usize, notes: i32) -> i32 {
    answer(text(path, path_len).and_then(|p| {
        let s = text(source, source_len)?;
        with_engine(|e| api::export(&DeckFiles::of(e.files.clone(), p), &mut e.fonts, s, false, notes != 0))
    }))
}

/// The deck as a PowerPoint package.
#[unsafe(no_mangle)]
pub extern "C" fn tela_pptx(path: *const u8, path_len: usize, source: *const u8, source_len: usize) -> i32 {
    answer(text(path, path_len).and_then(|p| {
        let s = text(source, source_len)?;
        with_engine(|e| api::export(&DeckFiles::of(e.files.clone(), p), &mut e.fonts, s, true, false))
    }))
}

/// The built-in faces as JSON: family, weight, style and the file name to ask `tela_font` for.
#[unsafe(no_mangle)]
pub extern "C" fn tela_font_faces() -> i32 {
    answer(with_engine(|e| Ok(api::font_faces_json(&e.fonts).to_string().into_bytes())))
}

/// The bytes of a built-in face, by its file name.
#[unsafe(no_mangle)]
pub extern "C" fn tela_font(file: *const u8, file_len: usize) -> i32 {
    answer(text(file, file_len).and_then(|name| {
        with_engine(|e| e.fonts.faces.values().find(|f| f.built_in && f.file == name).map(|f| (*f.data).as_ref().to_vec()).ok_or_else(|| format!("no font {name}")))
    }))
}
