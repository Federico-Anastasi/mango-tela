// The bar of the suite: the name, the deck open, the states, the gear last.

import { createMemo, createSignal, Show } from "solid-js";
import { backend, displayMode } from "../api";
import mark from "../mango-tela.svg";
import { editor, isLibrary } from "../store";
import { Icon } from "./Icon";
import { openMenu, type MenuEntry } from "./Menu";

export const [settingsOpen, setSettingsOpen] = createSignal(false);
const [naming, setNaming] = createSignal(false);

const STARTER = `deck page 1920 1080 font "Inter" color #17171B fill #FAF9F6

slide padding 120 gap 32 valign middle
  text "The title of the talk" size 96 weight bold leading 1.05
  text "One line on what it is about." size 40 color #5F5D56
`;

function NewDeck() {
  const [name, setName] = createSignal("untitled");
  const [problem, setProblem] = createSignal("");
  const file = () => `${name().trim().replace(/\.tela$/i, "")}.tela`;
  const create = async () => {
    const f = file();
    if (!/^[A-Za-z0-9][A-Za-z0-9 _-]*\.tela$/.test(f)) {
      setProblem("A name of letters, digits, spaces, - and _.");
      return;
    }
    if (f in editor.decks()) {
      setProblem(`${f} is already in the folder.`);
      return;
    }
    try {
      await backend.saveDeck(f, STARTER, null);
      setNaming(false);
      // The folder's watcher brings the new file in; it is opened as soon as it is there.
      await editor.adopt(f, STARTER);
    } catch (e) {
      setProblem((e as Error).message);
    }
  };
  return (
    <div class="sheet-page dialog" onClick={(e) => e.target === e.currentTarget && setNaming(false)}>
      <div class="card dialog-card" role="dialog" aria-label="New deck">
        <h2>New deck</h2>
        <label class="muted" for="deck-name">
          Its name, in the folder the editor shows
        </label>
        <input
          id="deck-name"
          class="field"
          value={name()}
          ref={(el) => setTimeout(() => el.select())}
          onInput={(e) => {
            setName(e.currentTarget.value);
            setProblem("");
          }}
          onKeyDown={(e) => {
            if (e.key === "Enter") void create();
            if (e.key === "Escape") setNaming(false);
          }}
        />
        <Show when={problem()}>
          <div class="problem-text">{problem()}</div>
        </Show>
        <div class="dialog-acts">
          <button class="btn minor" onClick={() => setNaming(false)}>
            Cancel
          </button>
          <button class="btn primary" onClick={() => void create()}>
            Create {file()}
          </button>
        </div>
      </div>
    </div>
  );
}

function deckMenu(at: HTMLElement) {
  const all = Object.keys(editor.decks()).sort();
  const decks = all.filter((d) => !isLibrary(d));
  const libraries = all.filter(isLibrary);
  const entry = (d: string): MenuEntry => ({ label: d, icon: "file", on: d === editor.path(), run: () => void editor.open(d) });
  const entries: MenuEntry[] = [{ head: "Decks" }, ...decks.map(entry)];
  if (libraries.length) entries.push({ head: "Libraries" }, ...libraries.map(entry));
  if (backend.folder) entries.push("rule", { label: "New deck…", icon: "filePlus", run: () => setNaming(true) });
  openMenu(at, entries);
}

function States() {
  const problems = createMemo(() => {
    const d = editor.compiled()?.diagnostics ?? [];
    const errors = d.filter((x) => !x.warning).length;
    return { errors, warnings: d.length - errors };
  });
  const save = createMemo(() => {
    switch (editor.saveState()) {
      case "saving":
        return { dot: "busy", text: "Saving" };
      case "failed":
        return { dot: "error", text: "Not saved" };
      default:
        return { dot: "ready", text: "Saved" };
    }
  });
  const toProblems = () => editor.setTab("code");
  return (
    <div class="states">
      <Show when={problems().errors > 0}>
        <button class="state" onClick={toProblems} title="Show the problems in the code">
          <i class="dot error" />
          <span>
            {problems().errors} {problems().errors === 1 ? "error" : "errors"}
          </span>
        </button>
      </Show>
      <Show when={problems().warnings > 0}>
        <button class="state" onClick={toProblems} title="Show the problems in the code">
          <i class="dot ring" />
          <span>
            {problems().warnings} {problems().warnings === 1 ? "warning" : "warnings"}
          </span>
        </button>
      </Show>
      <Show when={editor.path()}>
        <span class="state" title={editor.saveState() === "failed" ? editor.saveError() : backend.folder ? "Every change is saved by itself" : "The model sees every change in its next answer"}>
          <i class={`dot ${save().dot}`} />
          <span>{save().text}</span>
        </span>
      </Show>
    </div>
  );
}

export function Bar() {
  return (
    <header class="bar">
      <div class="mark">
        <img src={mark} alt="" />
        <span class="word">
          mango <span>tela</span>
        </span>
      </div>
      <button class="btn minor deck" onClick={(e) => deckMenu(e.currentTarget)} title="Open a deck">
        <span class="deck-name">{editor.path() ?? "Open a deck"}</span>
        <Icon name="down" size={14} />
      </button>
      <div class="spacer" />
      <States />
      <Show when={backend.expand}>
        {(expand) => (
          <button
            class="btn icon minor"
            onClick={() => void expand()().catch((e: unknown) => editor.say((e as Error).message))}
            aria-label={displayMode() === "fullscreen" ? "Back into the conversation" : "Full screen"}
            title={displayMode() === "fullscreen" ? "Back into the conversation" : "Full screen"}
          >
            <Icon name={displayMode() === "fullscreen" ? "minimize" : "maximize"} size={18} />
          </button>
        )}
      </Show>
      <button class="btn icon minor" onClick={() => setSettingsOpen(true)} aria-label="Settings" title="Settings">
        <Icon name="settings" size={18} />
      </button>
      <Show when={naming()}>
        <NewDeck />
      </Show>
    </header>
  );
}
