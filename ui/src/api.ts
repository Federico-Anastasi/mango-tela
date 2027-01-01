// What the editor asks of Tela, and who answers: the editor's server (`tela serve`), or the compiler inside the page
// when the editor is open in a chat (`chat.ts`). Every failure becomes an `Error` with Tela's own words.

import { createSignal } from "solid-js";
import type { Change, Compiled, Edited, Fitted, Inspected, Language } from "./types";

export type Export = "pdf" | "pdf-notes" | "pptx";

/** Where to put the element on `line`, in the turn `instance` of its loop: its top left corner at `to`. */
export interface FitAsk {
  source: string;
  line: number;
  instance: number;
  to: [number, number];
  reach: number;
  free: boolean;
  symmetric: boolean;
}

export interface Backend {
  /** The decks of the folder by path, with their text. */
  readFiles(): Promise<Record<string, string>>;
  readLanguage(): Promise<Language>;
  compileDeck(path: string, source: string): Promise<Compiled>;
  /** Keeps a deck written over `base`, the version it was made from (`null` for a new one). */
  saveDeck(path: string, source: string, base: string | null): Promise<void>;
  edit(body: object): Promise<unknown>;
  fit(path: string, ask: FitAsk): Promise<Fitted[]>;
  /** Keeps an image; the answer is the path it was kept at, which may carry a number. */
  upload(path: string, data: Blob): Promise<string>;
  /** Hands the deck to the person as a file. */
  download(path: string, kind: Export): Promise<void>;
  /** Follows the decks as others change them; returns how to stop. */
  watch(on: (path: string, source: string | null) => void, replace: (found: Record<string, string>) => void): () => void;
  /** A folder of decks the editor can add to, and a browser that can open the presenter's own window. */
  readonly folder: boolean;
  /** Takes the editor from its place in a conversation to the whole window and back, where the host allows it. */
  readonly expand: (() => Promise<void>) | null;
  /** The deck to open first, when the editor was given one; otherwise the one open last. */
  readonly opens: string | null;
}

/** The deck changed on disk since the version a save was made from: `source` is what is there now. */
export class Changed extends Error {
  constructor(readonly source: string) {
    super("the deck changed outside the editor");
  }
}

/** The deck was removed from the folder since the version a save was made from. */
export class Removed extends Error {
  constructor() {
    super("the deck was removed outside the editor");
  }
}

async function answer(res: Response): Promise<Response> {
  if (res.ok) return res;
  const text = await res.text();
  let message = text;
  try {
    const parsed: unknown = JSON.parse(text);
    if (parsed && typeof parsed === "object" && "error" in parsed && typeof parsed.error === "string") message = parsed.error;
  } catch {
    // The server answered in plain words.
  }
  throw new Error(message || `${res.status} ${res.statusText}`);
}

const q = (path: string) => `path=${encodeURIComponent(path)}`;

const readFiles = async () => ((await (await answer(await fetch("/files"))).json()) as { files: Record<string, string> }).files;

/** The editor's server: the decks of a folder on disk. */
const server: Backend = {
  folder: true,
  expand: null,
  // `?deck=talk.tela`, the deck's path in the folder as `tela serve` lists it: the page opens with that deck.
  opens: new URLSearchParams(location.search).get("deck"),
  readFiles,
  readLanguage: async () => (await (await answer(await fetch("/language"))).json()) as Language,
  compileDeck: async (path, source) => (await (await answer(await fetch(`/compile?${q(path)}`, { method: "POST", body: source }))).json()) as Compiled,
  async saveDeck(path, source, base) {
    const res = await fetch(`/save?${q(path)}`, { method: "POST", body: JSON.stringify({ source, base }) });
    if (res.status === 409) throw new Changed(((await res.json()) as { source: string }).source);
    if (res.status === 410) throw new Removed();
    await answer(res);
  },
  edit: async (body) => (await answer(await fetch("/edit", { method: "POST", body: JSON.stringify(body) }))).json(),
  fit: async (path, ask) => ((await (await answer(await fetch(`/fit?${q(path)}`, { method: "POST", body: JSON.stringify(ask) }))).json()) as { ways: Fitted[] }).ways,
  upload: async (path, data) => ((await (await answer(await fetch(`/upload?${q(path)}`, { method: "POST", body: data }))).json()) as { path: string }).path,
  async download(path, kind) {
    location.href = kind === "pptx" ? `/pptx?${q(path)}` : `/pdf?${q(path)}${kind === "pdf-notes" ? "&notes=1" : ""}`;
  },
  // After the server was away what changed meanwhile was not announced: `replace` is given the decks as they now are,
  // all of them, so those removed meanwhile can be told apart.
  watch(on, replace) {
    const events = new EventSource("/events");
    let opened = false;
    events.onopen = () => {
      if (opened) void readFiles().then(replace);
      opened = true;
    };
    events.onmessage = (m: MessageEvent<string>) => {
      const { path, source } = JSON.parse(m.data) as { path: string; source: string | null };
      on(path, source);
    };
    return () => events.close();
  },
};

/** Where the host shows an editor that lives in a conversation: inside it, or over the whole window. */
export const [displayMode, setDisplayMode] = createSignal("inline");

/** Who answers: the server, unless the page that starts the editor says otherwise before it starts. */
export let backend: Backend = server;

export function useBackend(b: Backend) {
  backend = b;
}

/** The rules of the layout that put the element on `line` with its top left corner at `to`, best first; with `free`,
 * a free position is the last way; with `symmetric`, a padding stays the same above and below, left and right. */
export const fit = (path: string, source: string, line: number, instance: number, to: [number, number], reach: number, free: boolean, symmetric: boolean) =>
  backend.fit(path, { source, line, instance, to, reach, free, symmetric });

export const change = async (source: string, c: Change) => (await backend.edit({ source, ...c })) as Edited;

export const inspect = async (source: string, line: number, params: string[]) => (await backend.edit({ source, op: "inspect", line, params })) as Inspected | null;

export const textOf = async (source: string, line: number, shown: string) => ((await backend.edit({ source, op: "text_of", line, shown })) as { text: string | null }).text;

export const notesOf = async (source: string, line: number) => (await backend.edit({ source, op: "notes_of", line })) as { text: string; fixed: number[] };
