// The state of the editor, with one owner: the deck open, its source, what the compiler made of it, what is picked,
// and the saving. Every change to the source goes through `write`, so undo, compiling and saving follow it.

import { batch, createMemo, createResource, createRoot, createSignal } from "solid-js";
import { backend, Changed, change, inspect, Removed } from "./api";
import { History, type Snapshot } from "./history";
import { sameLine } from "./hit";
import { keepDrawn, problemsOf } from "./pages";
import type { Change, Compiled, Language } from "./types";

// Files come in with the line ends of their disk (CRLF from a Windows checkout); the editor keeps one kind, as the browser
// does in its code box (a textarea's value is always LF): a stray \r would draw a line of its own after every comment and shift the caret against the lines.
const lf = (text: string) => text.replace(/\r\n?/g, "\n");

export type SaveState = "saved" | "saving" | "failed";
export type Theme = "system" | "light" | "dark";

export const read = (key: string): string | null => {
  try {
    return localStorage.getItem(key);
  } catch {
    return null;
  }
};
export const keep = (key: string, value: string) => {
  try {
    localStorage.setItem(key, value);
  } catch {
    // A private window keeps nothing: the editor works the same.
  }
};

function create() {
  const [language, setLanguage] = createSignal<Language | null>(null);
  const [decks, setDecks] = createSignal<Record<string, string>>({});
  const [path, setPath] = createSignal<string | null>(null);
  const [source, setSource] = createSignal("");
  const [compiled, setCompiled] = createSignal<Compiled | null>(null);
  // Whether the open deck could not be compiled even once: nothing to show, and nothing still on its way.
  const [unread, setUnread] = createSignal(false);
  const [slide, setSlide] = createSignal(0);
  const [line, setLine] = createSignal<number | null>(null);
  const [instance, setInstance] = createSignal(0);
  const [hovered, setHovered] = createSignal<number | null>(null);
  const [saveState, setSaveState] = createSignal<SaveState>("saved");
  const [saveError, setSaveError] = createSignal("");
  const [notice, setNotice] = createSignal<string | null>(null);
  const [steps, setSteps] = createSignal(0);
  const [presenting, setPresenting] = createSignal<number | null>(null);
  const [theme, setThemeSignal] = createSignal<Theme>((read("theme") as Theme | null) ?? "system");
  const [zoom, setZoomSignal] = createSignal(Number(read("zoom")) || 100);
  const [tab, setTabSignal] = createSignal<"design" | "code">(read("tab") === "code" ? "code" : "design");
  const [free, setFreeSignal] = createSignal(read("free") === "on");
  const [symmetric, setSymmetricSignal] = createSignal(read("symmetric") !== "off");
  const history = new History();

  const page = createMemo(() => compiled()?.pages[slide()] ?? null);
  /** The problems of each slide, in the order of the slides. */
  const problems = createMemo(() => {
    const c = compiled();
    return c ? problemsOf(c.pages, c.diagnostics) : [];
  });
  /** The box picked on the slide shown: the line picked, in the turn of the loop that was clicked. */
  const selected = createMemo<number | null>(() => {
    const p = page();
    const l = line();
    if (!p || l === null) return null;
    const all = sameLine(p.boxes, l);
    return all[Math.min(instance(), all.length - 1)] ?? null;
  });
  const canUndo = createMemo(() => (steps(), history.canUndo));
  const canRedo = createMemo(() => (steps(), history.canRedo));
  /** A line of the source, from 1. */
  const lineText = (l: number) => source().split("\n")[l - 1] ?? "";
  /** The name a line starts with: an element, or the definition it calls. */
  const headOf = (l: number) => lineText(l).trim().split(/[\s(]/)[0] ?? "";
  const defOf = (l: number) => compiled()?.defs.find((d) => d.name === headOf(l));
  /** What the line picked says, or the slide's when nothing is picked, read by the server: its name, its values, its
   * properties. */
  const [inspected] = createResource(
    () => {
      const l = line() ?? page()?.line ?? null;
      return l === null ? null : { text: source(), l, params: defOf(l)?.params.map((p) => p.name) ?? [] };
    },
    async (k) => ({ line: k.l, said: await inspect(k.text, k.l, k.params).catch(() => null) }),
  );

  let compiling = 0;
  /** The text this page last sent to be saved: the server tells it back to every page, this one too. */
  let sent: string | null = null;
  /** The open deck, when its file was removed from the folder outside this page: it is not written again. */
  let gone: string | null = null;
  let compileTimer: ReturnType<typeof setTimeout> | undefined;
  let saveTimer: ReturnType<typeof setTimeout> | undefined;
  let noticeTimer: ReturnType<typeof setTimeout> | undefined;

  function say(message: string) {
    setNotice(message);
    clearTimeout(noticeTimer);
    noticeTimer = setTimeout(() => setNotice(null), 6000);
  }

  /** The slide that shows a line: the one shown, if it does; otherwise the first that does, or the one written around it. */
  function slideOf(l: number): number | null {
    const pages = compiled()?.pages ?? [];
    if (pages[slide()]?.boxes.some((b) => b.line === l)) return slide();
    const holding = pages.findIndex((p) => p.boxes.some((b) => b.line === l));
    if (holding >= 0) return holding;
    let around: number | null = null;
    pages.forEach((p, i) => {
      if (p.line !== null && p.line <= l) around = i;
    });
    return around;
  }

  async function compile(text = source()) {
    const p = path();
    if (p === null) return;
    const mine = ++compiling;
    try {
      const out = await backend.compileDeck(p, text);
      if (mine !== compiling) return;
      batch(() => {
        setCompiled({ ...out, pages: keepDrawn(compiled()?.pages ?? [], out.pages) });
        if (slide() >= out.pages.length) setSlide(Math.max(0, out.pages.length - 1));
        const l = line();
        if (l !== null) {
          const s = slideOf(l);
          if (s !== null && s !== slide()) setSlide(s);
        }
      });
    } catch (e) {
      if (mine === compiling && compiled() === null) setUnread(true);
      say(`The deck could not be read: ${(e as Error).message}`);
    }
  }

  function compileSoon(delay: number) {
    clearTimeout(compileTimer);
    compileTimer = setTimeout(() => void compile(), delay);
  }

  async function saveNow() {
    clearTimeout(saveTimer);
    saveTimer = undefined;
    const p = path();
    if (p === null) return;
    const text = source();
    const base = decks()[p];
    if (base === text) {
      setSaveState("saved");
      return;
    }
    if (base === undefined) {
      removedOutside(p);
      return;
    }
    setSaveState("saving");
    sent = text;
    try {
      await backend.saveDeck(p, text, base);
      setDecks({ ...decks(), [p]: text });
      if (source() === text && path() === p) setSaveState("saved");
    } catch (e) {
      if (e instanceof Changed) {
        outsideWins(p, e.source);
        return;
      }
      if (e instanceof Removed) {
        removedOutside(p);
        return;
      }
      setSaveError((e as Error).message);
      setSaveState("failed");
    }
  }

  /** The open deck is no longer in the folder: what is here stays on the page, and is not written back as a new file. */
  function removedOutside(p: string) {
    clearTimeout(saveTimer);
    saveTimer = undefined;
    const message = "The deck was removed from the folder outside the editor, so it is not saved.";
    batch(() => {
      const rest = { ...decks() };
      delete rest[p];
      setDecks(rest);
      setSaveError(message);
      setSaveState("failed");
    });
    if (gone !== p) say(message);
    gone = p;
  }

  /**
   * The deck changed on disk while this page had a change of its own to save: what is on disk is shown, since an agent
   * or another program wrote it after this page's version, and this page's version stays one undo away.
   */
  function outsideWins(p: string, text: string) {
    clearTimeout(saveTimer);
    saveTimer = undefined;
    history.record(snapshot(), false, Date.now());
    batch(() => {
      setDecks({ ...decks(), [p]: text });
      setSource(text);
      setSaveState("saved");
      setSteps(steps() + 1);
    });
    say("The deck changed outside the editor: that version is shown. Ctrl+Z brings back the one here.");
    compileSoon(0);
  }

  function saveSoon() {
    setSaveState("saving");
    clearTimeout(saveTimer);
    saveTimer = setTimeout(() => void saveNow(), 700);
  }

  const snapshot = (): Snapshot => ({ source: source(), line: line() });

  /** The one way the source changes in the editor: kept for undo, compiled, saved. A gesture is compiled at once, and
   * the promise keeps until its slides are shown; typing is compiled when it pauses. */
  function write(next: string, pick: number | null, typing: boolean): Promise<void> {
    if (next === source()) return Promise.resolve();
    history.record(snapshot(), typing, Date.now());
    batch(() => {
      setSource(next);
      if (pick !== null && pick !== line()) {
        setLine(pick);
        setInstance(0);
      }
      setSteps(steps() + 1);
    });
    saveSoon();
    if (typing) {
      compileSoon(90);
      return Promise.resolve();
    }
    clearTimeout(compileTimer);
    return compile();
  }

  /** Shows a source on the slides without keeping it: what a drag would write, while the drag lasts. */
  function preview(text: string): Promise<void> {
    clearTimeout(compileTimer);
    return compile(text);
  }

  async function apply(c: Change): Promise<boolean> {
    try {
      const out = await change(source(), c);
      await write(out.source, out.line, false);
      return true;
    } catch (e) {
      say((e as Error).message);
      return false;
    }
  }

  function restore(s: Snapshot | null) {
    if (!s) return;
    batch(() => {
      setSource(s.source);
      setLine(s.line);
      setInstance(0);
      setSteps(steps() + 1);
    });
    compileSoon(0);
    saveSoon();
  }

  async function open(p: string) {
    if (path() !== null && saveTimer !== undefined) await saveNow();
    const text = decks()[p];
    if (text === undefined) return;
    history.clear();
    gone = null;
    batch(() => {
      setPath(p);
      setSource(text);
      setSaveState("saved");
      setCompiled(null);
      setUnread(false);
      setSlide(0);
      setLine(null);
      setSteps(steps() + 1);
    });
    keep("deck", p);
    await compile();
  }

  /** A deck changed on disk, by an agent or another program: shown at once, over anything not yet saved here. */
  function changedOnDisk(p: string, disk: string | null) {
    const text = disk === null ? null : lf(disk);
    if (!p.endsWith(".tela")) {
      compileSoon(0);
      return;
    }
    if (text === null) {
      if (p === path()) {
        removedOutside(p);
        return;
      }
      const rest = { ...decks() };
      delete rest[p];
      setDecks(rest);
      return;
    }
    if (p === gone) {
      gone = null;
      if (text === source()) {
        batch(() => {
          setDecks({ ...decks(), [p]: text });
          setSaveState("saved");
        });
      } else {
        outsideWins(p, text);
      }
      return;
    }
    const known = decks()[p];
    setDecks({ ...decks(), [p]: text });
    if (p !== path()) {
      compileSoon(0);
      return;
    }
    if (text === source() || text === sent || known === undefined) return;
    if (saveState() !== "saved") {
      outsideWins(p, text);
      return;
    }
    history.record(snapshot(), false, Date.now());
    setSource(text);
    setSteps(steps() + 1);
    compileSoon(0);
  }

  /** The decks as the folder has them now, after the server was away: those no longer there are removed. */
  function replaceDecks(found: Record<string, string>) {
    Object.keys(decks()).forEach((p) => {
      if (!(p in found)) changedOnDisk(p, null);
    });
    Object.entries(found).forEach(([p, text]) => changedOnDisk(p, text));
  }

  async function start() {
    const [lang, files] = await Promise.all([backend.readLanguage(), backend.readFiles()]);
    const found = Object.fromEntries(Object.entries(files).map(([p, text]) => [p, lf(text)]));
    batch(() => {
      setLanguage(lang);
      setDecks(found);
    });
    backend.watch(changedOnDisk, replaceDecks);
    const last = backend.opens ?? read("deck");
    const decksFound = Object.keys(found).filter((d) => !isLibrary(d)).sort();
    const first = last !== null && last in found ? last : (decksFound[0] ?? Object.keys(found).sort()[0]);
    if (first !== undefined) await open(first);
  }

  /** A deck the editor has just written: known at once, without waiting for the folder's watcher. */
  async function adopt(p: string, text: string) {
    setDecks({ ...decks(), [p]: text });
    await open(p);
  }

  function pickBox(i: number | null) {
    const p = page();
    const b = i === null ? null : p?.boxes[i];
    if (!p || !b) {
      setLine(null);
      return;
    }
    batch(() => {
      setLine(b.line);
      setInstance(sameLine(p.boxes, b.line).indexOf(i ?? -1));
    });
  }

  function pickLine(l: number | null) {
    batch(() => {
      setLine(l);
      setInstance(0);
      if (l !== null) {
        const s = slideOf(l);
        if (s !== null) setSlide(s);
      }
    });
  }

  function showSlide(i: number) {
    const count = compiled()?.pages.length ?? 0;
    if (count === 0) return;
    batch(() => {
      setSlide(Math.max(0, Math.min(count - 1, i)));
      setLine(null);
    });
  }

  function setTheme(t: Theme) {
    setThemeSignal(t);
    keep("theme", t);
  }
  function setZoom(z: number) {
    const v = Math.max(80, Math.min(140, z));
    setZoomSignal(v);
    keep("zoom", String(v));
  }
  function setTab(t: "design" | "code") {
    setTabSignal(t);
    keep("tab", t);
  }
  /** Whether an element dragged in the flow may end in a free position when no rule of the layout puts it there. */
  function setFree(on: boolean) {
    setFreeSignal(on);
    keep("free", on ? "on" : "off");
  }
  /** Whether a padding written by a drag stays the same above and below, and left and right. */
  function setSymmetric(on: boolean) {
    setSymmetricSignal(on);
    keep("symmetric", on ? "on" : "off");
  }

  return {
    language,
    decks,
    path,
    source,
    compiled,
    unread,
    page,
    problems,
    slide,
    line,
    selected,
    inspected,
    lineText,
    headOf,
    defOf,
    hovered,
    setHovered,
    saveState,
    saveError,
    notice,
    say,
    canUndo,
    canRedo,
    presenting,
    setPresenting,
    theme,
    setTheme,
    zoom,
    setZoom,
    tab,
    setTab,
    free,
    setFree,
    symmetric,
    setSymmetric,
    start,
    open,
    adopt,
    write,
    preview,
    apply,
    undo: () => restore(history.undo(snapshot())),
    redo: () => restore(history.redo(snapshot())),
    saveNow,
    pickBox,
    pickLine,
    showSlide,
    slideOf,
  };
}

export const editor = createRoot(create);

/** The files another deck brings in with `use`: libraries, not decks to open first. */
const libraries = createRoot(() =>
  createMemo(() => {
    const used = new Set<string>();
    for (const [p, text] of Object.entries(editor.decks())) {
      const dir = p.includes("/") ? p.slice(0, p.lastIndexOf("/") + 1) : "";
      for (const m of text.matchAll(/^use\s+"([^"]+\.tela)"/gm)) used.add(`${dir}${m[1] ?? ""}`);
    }
    return used;
  }),
);

export const isLibrary = (path: string) => libraries().has(path);
