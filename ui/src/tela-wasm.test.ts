// The WebAssembly compiler answers as the native one does. It needs both built:
//   cargo build --profile wasm -p tela-wasm --target wasm32-unknown-unknown
//   cargo build --release
// The native answers come from `tela serve` (compile, fit, edit, language, PDF, PowerPoint) and `tela check`/`tela score`
// on a temporary port, over the decks in `examples/`.

import { afterAll, beforeAll, describe, expect, setDefaultTimeout, test } from "bun:test";
import { existsSync, readdirSync, readFileSync } from "node:fs";
import { join, relative } from "node:path";
import type { Subprocess } from "bun";
import { Tela } from "./tela-wasm";
import type { Compiled, Language } from "./types";

const root = join(import.meta.dir, "..", "..");
const target = process.env.CARGO_TARGET_DIR ?? join(root, "target");
const wasmPath = join(target, "wasm32-unknown-unknown", "wasm", "tela_wasm.wasm");
const tela = join(target, "release", process.platform === "win32" ? "tela.exe" : "tela");
const examples = join(root, "examples");

const KEPT = /\.(tela|csv|ttf|otf|png|jpe?g|webp)$/i;

function folder(dir: string, out: Map<string, Uint8Array> = new Map()): Map<string, Uint8Array> {
  for (const e of readdirSync(dir, { withFileTypes: true })) {
    const full = join(dir, e.name);
    if (e.isDirectory()) folder(full, out);
    else if (KEPT.test(e.name)) out.set(relative(examples, full).replaceAll("\\", "/"), new Uint8Array(readFileSync(full)));
  }
  return out;
}

/** The pages name images with a version that counts files as they are stored: only the path means the same. */
const unversioned = (text: string) => text.replace(/&(amp;)?v=\d+/g, "&v=0");

/** The same JSON but for numbers within a millionth: the grades are computed in single precision, which WebAssembly and
 * the native code round a hair apart. */
function near(got: unknown, want: unknown, at: string): void {
  if (typeof want === "number" && typeof got === "number") return expect(Math.abs(got - want), at).toBeLessThanOrEqual(1e-6 * Math.max(1, Math.abs(want)));
  if (Array.isArray(want) && Array.isArray(got)) {
    expect(got.length, at).toBe(want.length);
    return want.forEach((w, i) => near(got[i], w, `${at}[${i}]`));
  }
  if (want && typeof want === "object" && got && typeof got === "object") {
    expect(Object.keys(got).sort(), at).toEqual(Object.keys(want).sort());
    return Object.entries(want).forEach(([k, w]) => near((got as Record<string, unknown>)[k], w, `${at}.${k}`));
  }
  expect(got, at).toEqual(want);
}

setDefaultTimeout(30000);

let wasm: Tela;
let server: Subprocess;
let base: string;
const files = folder(examples);
const decks = [...files.keys()].filter((k) => k.endsWith(".tela")).sort();
const text = (path: string) => new TextDecoder().decode(files.get(path));

async function native(route: string, body?: string): Promise<Response> {
  return fetch(`${base}${route}`, { method: body === undefined ? "GET" : "POST", body });
}

beforeAll(async () => {
  if (!existsSync(wasmPath)) throw new Error(`build the module first: cargo build --profile wasm -p tela-wasm --target wasm32-unknown-unknown (${wasmPath})`);
  if (!existsSync(tela)) throw new Error(`build the compiler first: cargo build --release (${tela})`);
  wasm = await Tela.load(readFileSync(wasmPath));
  files.forEach((data, path) => wasm.setFile(path, data));

  const probe = Bun.serve({ port: 0, fetch: () => new Response("") });
  const port = probe.port;
  await probe.stop(true);
  server = Bun.spawn([tela, "serve", examples, "--port", String(port)], { stdout: "ignore", stderr: "ignore" });
  base = `http://127.0.0.1:${port}`;
  for (let i = 0; i < 100; i++) {
    if (await native("/language").then((r) => r.ok, () => false)) return;
    await Bun.sleep(100);
  }
  throw new Error("the native editor did not start");
});

afterAll(() => {
  server?.kill();
});

describe("the same answers as the native compiler", () => {
  test("every deck of the examples compiles to the same pages", async () => {
    expect(decks.length).toBeGreaterThanOrEqual(4);
    for (const deck of decks) {
      const want = unversioned(await (await native(`/compile?path=${encodeURIComponent(deck)}`, text(deck))).text());
      const got = unversioned(JSON.stringify(await wasm.compile(deck, text(deck))));
      const a = JSON.parse(want) as Compiled;
      const b = JSON.parse(got) as Compiled;
      expect(b.pages.length, deck).toBe(a.pages.length);
      a.pages.forEach((page, i) => expect(b.pages[i]?.svg, `${deck}, page ${i + 1}`).toBe(page.svg));
      expect(b, deck).toEqual(a);
    }
  });

  test("a deck has pages", async () => {
    const c = await wasm.compile("ruta-seed.tela", text("ruta-seed.tela"));
    expect(c.pages.length).toBeGreaterThan(3);
    expect(c.pages[0]?.svg.startsWith("<svg")).toBe(true);
  });

  test("check says what `tela check --json` says", async () => {
    for (const deck of decks) {
      const run = Bun.spawnSync([tela, "check", join(examples, deck), "--json"]);
      expect(await wasm.check(deck, text(deck)), deck).toEqual(JSON.parse(run.stdout.toString()));
    }
  });

  test("score says what `tela score --json` says", async () => {
    for (const deck of decks.filter((d) => !d.endsWith("-brand.tela"))) {
      const run = Bun.spawnSync([tela, "score", join(examples, deck), "--json"]);
      near(await wasm.score(deck, text(deck)), JSON.parse(run.stdout.toString()), deck);
    }
  });

  test("the language is the editor's", async () => {
    expect(await wasm.language()).toEqual((await (await native("/language")).json()) as Language);
  });

  test("a drag finds the same ways to land", async () => {
    const deck = "ruta-seed.tela";
    const c = await wasm.compile(deck, text(deck));
    const page = c.pages.find((p) => p.boxes.length > 2);
    const pick = page?.boxes.find((b) => b.parent !== null);
    if (!pick) throw new Error("a slide with an element in a box");
    const to: [number, number] = [pick.box[0] + 24, pick.box[1] + 12];
    const body = { source: text(deck), line: pick.line, instance: 0, to, reach: 6, free: true, symmetric: true };
    const want = ((await (await native(`/fit?path=${deck}`, JSON.stringify(body))).json()) as { ways: unknown[] }).ways;
    const got = await wasm.fit(deck, body.source, body.line, 0, to, 6, true, true);
    expect(want.length).toBeGreaterThan(0);
    expect(got).toEqual(want as typeof got);
  });

  test("the editor's changes give the same source", async () => {
    const source = text("ruta-seed.tela");
    const c = await wasm.compile("ruta-seed.tela", source);
    const line = c.pages.flatMap((p) => p.boxes).find((b) => b.kind === "text")?.line ?? 1;
    const asks = [
      { source, op: "set_prop", line, name: "size", value: "40" },
      { source, op: "duplicate", line },
      { source, op: "delete", line },
      { source, op: "insert", line, inside: false, snippet: 'text "Hello"' },
    ];
    for (const ask of asks) {
      const want = await (await native("/edit", JSON.stringify(ask))).json();
      expect(await wasm.change(source, ask as never), ask.op).toEqual(want);
    }
    const ask = (op: string) => native("/edit", JSON.stringify({ source, op, line, params: [] })).then((r) => r.json());
    expect(await wasm.inspect(source, line, [])).toEqual(await ask("inspect"));
    expect(await wasm.notesOf(source, line)).toEqual(await ask("notes_of"));
  });

  test("an edit that cannot be made says why, in the compiler's words", async () => {
    const want = ((await (await native("/edit", JSON.stringify({ source: "slide\n", op: "delete", line: 99 }))).json()) as { error: string }).error;
    await expect(wasm.change("slide\n", { op: "delete", line: 99 })).rejects.toThrow(want);
  });
});

describe("the files the wasm module writes", () => {
  test("the PDF is the native one, byte for byte", async () => {
    const deck = "ruta-seed.tela";
    const got = await wasm.pdf(deck, text(deck));
    expect(new TextDecoder().decode(got.slice(0, 5))).toBe("%PDF-");
    const want = new Uint8Array(await (await native(`/pdf?path=${deck}`)).arrayBuffer());
    expect(Buffer.from(got).equals(Buffer.from(want))).toBe(true);
  });

  test("the PDF with notes is longer than the plain one", async () => {
    const deck = "ostrica-talk.tela";
    const plain = await wasm.pdf(deck, text(deck));
    const notes = await wasm.pdf(deck, text(deck), true);
    expect(new TextDecoder().decode(notes.slice(0, 5))).toBe("%PDF-");
    expect(notes.length).not.toBe(plain.length);
  });

  test("the PowerPoint file is a package of the size of the native one (its dates differ)", async () => {
    const deck = "ruta-seed.tela";
    const got = await wasm.pptx(deck, text(deck));
    expect(got[0]).toBe(0x50);
    expect(got[1]).toBe(0x4b);
    const want = new Uint8Array(await (await native(`/pptx?path=${deck}`)).arrayBuffer());
    expect(got.length).toBe(want.length);
  });
});

describe("the folder in memory", () => {
  test("a library named by `use` comes from the files put in", async () => {
    const deck = decks.find((d) => /^\s*use\s+"/m.test(text(d)));
    expect(deck).toBeDefined();
    const bare = await Tela.load(readFileSync(wasmPath));
    const without = await bare.check(deck as string, text(deck as string));
    expect(without.diagnostics.some((d) => !d.warning)).toBe(true);
    files.forEach((data, path) => bare.setFile(path, data));
    expect((await bare.check(deck as string, text(deck as string))).diagnostics.some((d) => !d.warning)).toBe(false);
    bare.removeFile("photos/");
    expect(Object.keys(bare.versions()).some((k) => k.startsWith("photos/"))).toBe(false);
    expect(Object.keys(bare.versions()).length).toBeLessThan(files.size);
  });

  test("a changed file gets a new version, and the pages can name images by their own address", async () => {
    const own = await Tela.load(readFileSync(wasmPath), { imageUrl: (path, version) => `blob:${path}#${version}` });
    files.forEach((data, path) => own.setFile(path, data));
    const deck = decks.find((d) => /image "photos\//.test(text(d)));
    const photo = deck && /image "(photos\/[^"]+)"/.exec(text(deck))?.[1];
    if (!photo || !deck) throw new Error("a deck with a picture");
    const before = own.versions()[photo];
    own.setFile(photo, files.get(photo) as Uint8Array);
    expect(own.versions()[photo]).toBeGreaterThan(before as number);
    const c = await own.compile(deck, text(deck));
    expect(c.pages.some((p) => p.svg.includes(`href="blob:`))).toBe(true);
    expect(c.pages.some((p) => p.svg.includes("/file?path="))).toBe(false);
  });

  test("the built-in fonts are there for the page to load", () => {
    const faces = wasm.fontFaces();
    expect(faces.length).toBeGreaterThan(20);
    const first = faces[0];
    expect(wasm.font(first?.file ?? "").length).toBeGreaterThan(10000);
  });
});
