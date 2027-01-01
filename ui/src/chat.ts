// The editor inside a chat, as an MCP App: the page speaks JSON-RPC with the host over `postMessage`, the compiler runs
// in the page, the deck comes with the call of the tool that opened the editor (`tela_edit` in `src/mcp.rs`), and
// what the person changes is given back to the model as context for its next turn.

import { type Backend, displayMode, setDisplayMode } from "./api";
import { Tela } from "./tela-wasm";

const PROTOCOL = "2026-01-26";
/** The height the editor asks for inside the conversation; full screen it takes what the host gives. */
const INLINE_HEIGHT = 680;

type Json = Record<string, unknown>;

interface HostContext {
  theme?: "light" | "dark";
  displayMode?: string;
  availableDisplayModes?: string[];
}

interface Initialized {
  hostCapabilities?: Json;
  hostContext?: HostContext;
}

/** What the model gave the tool: the deck and the files it reads. */
interface Opened {
  deck: string;
  name?: string;
  files?: Record<string, string>;
  files_base64?: Record<string, string>;
}

/** The host on the other side of `postMessage`. */
class Host {
  private next = 0;
  private readonly pending = new Map<number, { resolve: (v: unknown) => void; reject: (e: Error) => void }>();
  private readonly handlers = new Map<string, (params: Json) => void>();

  constructor() {
    addEventListener("message", (e: MessageEvent<Json>) => {
      if (e.source !== parent || e.data?.jsonrpc !== "2.0") return;
      const { id, method, params, result, error } = e.data;
      if (typeof method === "string") {
        this.handlers.get(method)?.((params ?? {}) as Json);
        if (id !== undefined) parent.postMessage({ jsonrpc: "2.0", id, result: {} }, "*");
        return;
      }
      const waiting = typeof id === "number" ? this.pending.get(id) : undefined;
      if (!waiting) return;
      this.pending.delete(id as number);
      if (error) waiting.reject(new Error(((error as Json).message as string) || "the host refused"));
      else waiting.resolve(result);
    });
  }

  request<T>(method: string, params: Json): Promise<T> {
    const id = ++this.next;
    return new Promise<T>((resolve, reject) => {
      this.pending.set(id, { resolve: resolve as (v: unknown) => void, reject });
      parent.postMessage({ jsonrpc: "2.0", id, method, params }, "*");
    });
  }

  notify(method: string, params: Json) {
    parent.postMessage({ jsonrpc: "2.0", method, params }, "*");
  }

  on(method: string, f: (params: Json) => void) {
    this.handlers.set(method, f);
  }
}

const base64 = (bytes: Uint8Array) => {
  let s = "";
  for (let i = 0; i < bytes.length; i += 0x8000) s += String.fromCharCode(...bytes.subarray(i, i + 0x8000));
  return btoa(s);
};
const unbase64 = (text: string) => Uint8Array.from(atob(text.trim()), (c) => c.charCodeAt(0));

const MIME: Record<string, string> = { png: "image/png", jpg: "image/jpeg", jpeg: "image/jpeg", webp: "image/webp", svg: "image/svg+xml", gif: "image/gif" };
const extension = (path: string) => path.slice(path.lastIndexOf(".") + 1).toLowerCase();

/** Speaks with the host, loads the compiler written into the page, and waits for the deck: the editor's backend. */
export async function connect(version: string): Promise<{ backend: Backend; theme: "light" | "dark" | undefined }> {
  const host = new Host();
  const module = document.getElementById("tela-wasm")?.textContent;
  if (!module) throw new Error("the page carries no compiler");
  const images = new Map<string, string>();
  const loading = Tela.load(unbase64(module), {
    imageUrl: (path) => images.get(path) ?? "",
  });
  const opened = new Promise<Opened>((resolve) => host.on("ui/notifications/tool-input", (p) => resolve(p.arguments as Opened)));
  host.on("ui/notifications/host-context-changed", (p) => {
    const mode = (p as HostContext).displayMode;
    if (mode) setDisplayMode(mode);
  });
  const init = await host.request<Initialized>("ui/initialize", {
    protocolVersion: PROTOCOL,
    appInfo: { name: "Tela", version },
    appCapabilities: { availableDisplayModes: ["inline", "fullscreen"] },
  });
  host.notify("ui/notifications/initialized", {});
  const can = init.hostCapabilities ?? {};
  const modes = init.hostContext?.availableDisplayModes ?? [];
  setDisplayMode(init.hostContext?.displayMode ?? "inline");
  host.notify("ui/notifications/size-changed", { width: document.documentElement.clientWidth, height: INLINE_HEIGHT });

  const tela = await loading;
  await tela.installFonts();
  const given = await opened;
  const main = given.name?.endsWith(".tela") ? given.name : `${given.name || "deck"}.tela`;
  const decks: Record<string, string> = { [main]: given.deck };
  const keep = (path: string, bytes: Uint8Array) => {
    const mime = MIME[extension(path)];
    if (mime) images.set(path, `data:${mime};base64,${base64(bytes)}`);
    tela.setFile(path, bytes);
  };
  for (const [path, text] of Object.entries(given.files ?? {})) {
    if (path.endsWith(".tela")) decks[path] = text;
    tela.setFile(path, text);
  }
  for (const [path, data] of Object.entries(given.files_base64 ?? {})) keep(path, unbase64(data));
  tela.setFile(main, given.deck);
  /** Pictures the person added: the model does not have them. */
  const added: string[] = [];

  /** The model learns of the person's changes in its next turn: each update replaces the one before. */
  const tell = async () => {
    if (!can.updateModelContext) return;
    const files = Object.entries(decks).map(([path, text]) => `--- ${path}\n${text}`);
    const pictures = added.length
      ? `\n\nThe person added pictures that only the editor has, so your tools cannot read them: ${added.join(", ")}. Keep the lines that use them; the person exports the deck from the editor.`
      : "";
    const text = `The person changed the deck in the Tela editor. The files as they are now:\n\n${files.join("\n\n")}${pictures}`;
    await host.request("ui/update-model-context", { content: [{ type: "text", text }], structuredContent: { files: decks } });
  };

  const backend: Backend = {
    folder: false,
    opens: main,
    expand: modes.includes("fullscreen")
      ? async () => {
          const want = displayMode() === "fullscreen" ? "inline" : "fullscreen";
          const got = await host.request<{ mode: string }>("ui/request-display-mode", { mode: want });
          setDisplayMode(got.mode);
        }
      : null,
    readFiles: async () => ({ ...decks }),
    readLanguage: () => tela.language(),
    compileDeck: (path, source) => tela.compile(path, source),
    async saveDeck(path, source) {
      decks[path] = source;
      tela.setFile(path, source);
      await tell();
    },
    edit: (body) => tela.edit(body),
    fit: (path, a) => tela.fit(path, a.source, a.line, a.instance, a.to, a.reach, a.free, a.symmetric),
    async upload(path, data) {
      const taken = tela.versions();
      const dot = path.lastIndexOf(".");
      let free = path;
      for (let n = 2; free in taken; n++) free = `${path.slice(0, dot)}-${n}${path.slice(dot)}`;
      keep(free, new Uint8Array(await data.arrayBuffer()));
      added.push(free);
      return free;
    },
    async download(path, kind) {
      if (!can.downloadFile) throw new Error("this chat does not let the editor hand over files");
      const source = decks[path] ?? "";
      const name = path.slice(path.lastIndexOf("/") + 1).replace(/\.tela$/, "");
      const [bytes, file, mime] =
        kind === "pptx"
          ? [await tela.pptx(path, source), `${name}.pptx`, "application/vnd.openxmlformats-officedocument.presentationml.presentation"]
          : [await tela.pdf(path, source, kind === "pdf-notes"), kind === "pdf-notes" ? `${name}-notes.pdf` : `${name}.pdf`, "application/pdf"];
      await host.request("ui/download-file", { contents: [{ type: "resource", resource: { uri: `file:///${file}`, mimeType: mime, blob: base64(bytes) } }] });
    },
    // Nothing else writes these files: the model sends a new deck by opening the editor again.
    watch: () => () => undefined,
  };
  return { backend, theme: init.hostContext?.theme };
}
