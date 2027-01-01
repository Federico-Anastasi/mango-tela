// Tela's compiler as a WebAssembly module (`wasm/`), with the calls of `api.ts` as methods: the same arguments, the same
// answers, no server. The folder's files are put in with `setFile`; a deck is named by its path from that folder.

import type { Change, Compiled, Edited, Fitted, Inspected, Language } from "./types";

type Call = (...args: number[]) => number;

interface Exports {
  memory: WebAssembly.Memory;
  tela_alloc(len: number): number;
  tela_free(ptr: number, len: number): void;
  tela_init(): void;
  tela_out_ptr(): number;
  tela_out_len(): number;
  tela_panic_ptr(): number;
  tela_panic_len(): number;
  [call: string]: Call | WebAssembly.Memory | ((...args: number[]) => void);
}

export interface Check {
  slides: number;
  diagnostics: { line: number; message: string; warning: boolean; code?: string }[];
}

export interface BuiltInFace {
  family: string;
  weight: number;
  italic: boolean;
  file: string;
}

export interface Options {
  /** Where the page finds an image of the folder: given its path from the folder and its version. Without it the
   * pages name images as the editor's server does (`/file?path=…&v=…`). */
  imageUrl?: (path: string, version: number) => string;
}

export type Source = BufferSource | WebAssembly.Module | Response | Promise<Response> | URL | string;

/** The module asks for four functions of wasm-bindgen's runtime, which the zip crate drags in through its random number
 * source for encrypted archives. Tela never calls them: each is given as a function that says so if it ever is. */
function imports(module: WebAssembly.Module): WebAssembly.Imports {
  const out: Record<string, Record<string, () => never>> = {};
  for (const { module: from, name } of WebAssembly.Module.imports(module)) {
    (out[from] ??= {})[name] = () => {
      throw new TelaError(`the module called ${from}.${name}, which the page does not provide`);
    };
  }
  return out;
}

const encoder = new TextEncoder();
const decoder = new TextDecoder();
const bytesOf = (text: string) => encoder.encode(text);

/** The words of a compiler error. */
export class TelaError extends Error {}

export class Tela {
  private files = new Map<string, Uint8Array>();
  private faces: BuiltInFace[] | null = null;
  /** An instance made ahead, to go on with at once after a trap: a browser makes a large module's instance only
   * asynchronously, and a call cannot wait. */
  private spare: WebAssembly.Instance | null = null;

  private constructor(
    private wasm: Exports,
    private readonly module: WebAssembly.Module,
    private readonly options: Options,
  ) {
    this.prepare();
  }

  /** Instantiates the module and loads the built-in fonts into it. */
  static async load(source: Source, options: Options = {}): Promise<Tela> {
    const module = await compile(source);
    const instance = await WebAssembly.instantiate(module, imports(module));
    const tela = new Tela(instance.exports as unknown as Exports, module, options);
    tela.wasm.tela_init();
    return tela;
  }

  private prepare() {
    void WebAssembly.instantiate(this.module, imports(this.module)).then((i) => {
      this.spare = i;
    });
  }

  /** Puts a file of the folder in, by its path from the folder with forward slashes: a deck, a library, data, a picture
   * or a font. It replaces the file of that path. */
  setFile(path: string, data: Uint8Array | string): void {
    const bytes = typeof data === "string" ? bytesOf(data) : data;
    this.files.set(path, bytes);
    this.run("tela_set_file", [bytesOf(path), bytes]);
  }

  /** Takes a file away; a path ending in `/` takes the folder and everything in it. */
  removeFile(path: string): void {
    const folder = path.endsWith("/");
    for (const k of [...this.files.keys()]) if (folder ? k.startsWith(path) : k === path) this.files.delete(k);
    this.run("tela_remove_file", [bytesOf(path)]);
  }

  /** Each file of the folder with its version, which changes every time the file is put in. */
  versions(): Record<string, number> {
    return JSON.parse(decoder.decode(this.run("tela_list_files", []))) as Record<string, number>;
  }

  async language(): Promise<Language> {
    return this.json("tela_language", []);
  }

  async compile(path: string, source: string): Promise<Compiled> {
    const compiled = this.json<Compiled>("tela_compile", [bytesOf(path), bytesOf(source)]);
    const { imageUrl } = this.options;
    if (!imageUrl) return compiled;
    const image = /href="\/file\?path=([^"&]*)&amp;v=(\d+)"/g;
    for (const page of compiled.pages)
      page.svg = page.svg.replace(image, (_, p: string, v: string) => `href="${imageUrl(decodeURIComponent(p), Number(v)).replace(/&/g, "&amp;")}"`);
    return compiled;
  }

  /** What `tela check --json` prints. */
  async check(path: string, source: string): Promise<Check> {
    return this.json("tela_check", [bytesOf(path), bytesOf(source)]);
  }

  /** What `tela score --json` prints. */
  async score(path: string, source: string): Promise<unknown> {
    return this.json("tela_score", [bytesOf(path), bytesOf(source)]);
  }

  async fit(path: string, source: string, line: number, instance: number, to: [number, number], reach: number, free: boolean, symmetric: boolean): Promise<Fitted[]> {
    const body = JSON.stringify({ source, line, instance, to, reach, free, symmetric });
    return this.json<{ ways: Fitted[] }>("tela_fit", [bytesOf(path), bytesOf(body)]).ways;
  }

  async change(source: string, c: Change): Promise<Edited> {
    return this.edit({ source, ...c }) as Promise<Edited>;
  }

  async inspect(source: string, line: number, params: string[]): Promise<Inspected | null> {
    return this.edit({ source, op: "inspect", line, params }) as Promise<Inspected | null>;
  }

  async textOf(source: string, line: number, shown: string): Promise<string | null> {
    return ((await this.edit({ source, op: "text_of", line, shown })) as { text: string | null }).text;
  }

  async notesOf(source: string, line: number): Promise<{ text: string; fixed: number[] }> {
    return (await this.edit({ source, op: "notes_of", line })) as { text: string; fixed: number[] };
  }

  /** The deck as a PDF; with `notes`, each slide over its speaker notes. */
  async pdf(path: string, source: string, notes = false): Promise<Uint8Array> {
    return this.run("tela_pdf", [bytesOf(path), bytesOf(source), notes ? 1 : 0]);
  }

  async pptx(path: string, source: string): Promise<Uint8Array> {
    return this.run("tela_pptx", [bytesOf(path), bytesOf(source)]);
  }

  /** The faces built in: what the pages name by family, weight and style. */
  fontFaces(): BuiltInFace[] {
    this.faces ??= this.json<BuiltInFace[]>("tela_font_faces", []);
    return this.faces;
  }

  /** The bytes of a built-in face by its file name. */
  font(file: string): Uint8Array {
    return this.run("tela_font", [bytesOf(file)]);
  }

  /** Makes the built-in fonts known to the page, so the SVG pages are drawn in them. */
  async installFonts(into: FontFaceSet = document.fonts): Promise<void> {
    const loaded = this.fontFaces().map(async (f) => {
      const face = new FontFace(f.family, this.font(f.file).slice().buffer, { weight: String(f.weight), style: f.italic ? "italic" : "normal" });
      into.add(await face.load());
    });
    await Promise.all(loaded);
  }

  /** What `src/edit.rs` answers: a change to the source, or what a line says. */
  async edit(body: object): Promise<unknown> {
    return this.json("tela_edit", [bytesOf(JSON.stringify(body))]);
  }

  private json<T>(name: string, args: (Uint8Array | number)[]): T {
    return JSON.parse(decoder.decode(this.run(name, args))) as T;
  }

  /** One call: byte arguments are copied into the module's memory, numbers are passed as they are; the answer is
   * copied out. */
  private run(name: string, args: (Uint8Array | number)[]): Uint8Array {
    const w = this.wasm;
    const call = w[name] as Call;
    const placed: [number, number][] = [];
    const flat: number[] = [];
    try {
      for (const a of args) {
        if (typeof a === "number") {
          flat.push(a);
          continue;
        }
        const ptr = w.tela_alloc(a.length);
        new Uint8Array(w.memory.buffer, ptr, a.length).set(a);
        placed.push([ptr, a.length]);
        flat.push(ptr, a.length);
      }
      const code = call(...flat);
      const out = new Uint8Array(w.memory.buffer, w.tela_out_ptr(), w.tela_out_len()).slice();
      if (code !== 0) throw new TelaError(decoder.decode(out));
      return out;
    } catch (e) {
      if (e instanceof WebAssembly.RuntimeError) throw this.revive(e);
      throw e;
    } finally {
      if (this.wasm === w) placed.forEach(([ptr, len]) => w.tela_free(ptr, len));
    }
  }

  /** A trap leaves the module in no state to go on: the words of the panic are taken, and the spare instance takes
   * over with the folder's files. */
  private revive(trap: WebAssembly.RuntimeError): TelaError {
    const w = this.wasm;
    const why = decoder.decode(new Uint8Array(w.memory.buffer, w.tela_panic_ptr(), w.tela_panic_len()));
    const spare = this.spare;
    if (!spare) return new TelaError(`${why || trap.message}; the compiler cannot go on until the page is opened again`);
    this.spare = null;
    this.wasm = spare.exports as unknown as Exports;
    this.wasm.tela_init();
    for (const [path, data] of this.files) this.run("tela_set_file", [bytesOf(path), data]);
    this.prepare();
    return new TelaError(why || trap.message);
  }
}

async function compile(source: Source): Promise<WebAssembly.Module> {
  if (typeof source === "string" || source instanceof URL) source = fetch(source);
  const waited = await source;
  if (waited instanceof WebAssembly.Module) return waited;
  if (!(waited instanceof Response)) return WebAssembly.compile(waited);
  return waited.headers.get("Content-Type")?.startsWith("application/wasm") ? WebAssembly.compileStreaming(waited) : WebAssembly.compile(await waited.arrayBuffer());
}
