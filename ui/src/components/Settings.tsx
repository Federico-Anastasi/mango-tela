// Settings, opened from the gear: General, then Help, the same in every Mango app.

import { createSignal, For, onCleanup, onMount, Show } from "solid-js";
import { editor, type Theme } from "../store";
import { setSettingsOpen } from "./Bar";
import mark from "../mango-tela.svg";
import { Icon } from "./Icon";

const KEYS: [string, string][] = [
  ["Ctrl+Z · Ctrl+Shift+Z", "Undo, redo"],
  ["Delete", "Delete what is picked"],
  ["Ctrl+D", "Duplicate what is picked"],
  ["Alt+↑ · Alt+↓", "Move it before or after the one next to it"],
  ["Esc", "Pick what holds it"],
  ["Enter, double click", "Write a text on the slide"],
  ["← → (Shift: 10)", "Move what is placed with at"],
  ["↑ ↓", "The slide before or after, when nothing is picked"],
  ["F5", "Present from the slide shown"],
];

export function Settings() {
  const [section, setSection] = createSignal<"general" | "help">("general");
  onMount(() => {
    const keys = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        e.stopPropagation();
        setSettingsOpen(false);
      }
    };
    addEventListener("keydown", keys, true);
    onCleanup(() => removeEventListener("keydown", keys, true));
  });
  const themes: [Theme, string][] = [
    ["system", "System"],
    ["light", "Light"],
    ["dark", "Dark"],
  ];
  return (
    <div class="sheet-page" role="dialog" aria-label="Settings">
      <header class="bar">
        <div class="mark">
          <img src={mark} alt="" />
          <span class="word">
            mango <span>tela</span>
          </span>
        </div>
        <span class="muted">Settings</span>
        <div class="spacer" />
        <button class="btn minor" onClick={() => setSettingsOpen(false)}>
          <Icon name="close" />
          Close
        </button>
      </header>
      <div class="settings">
        <nav aria-label="Sections">
          <button classList={{ on: section() === "general" }} onClick={() => setSection("general")}>
            General
          </button>
          <button classList={{ on: section() === "help" }} onClick={() => setSection("help")}>
            Help
          </button>
          <span class="ver">Mango Tela {editor.language()?.version}</span>
        </nav>
        <section>
          <Show when={section() === "general"}>
            <h2>General</h2>
            <div class="card">
              <div class="srow">
                <div>
                  <b>Theme</b>
                  <small>Light or dark, or as the system is set</small>
                </div>
                <div class="segments" role="radiogroup" aria-label="Theme">
                  <For each={themes}>
                    {([t, label]) => (
                      <button classList={{ on: editor.theme() === t }} role="radio" aria-checked={editor.theme() === t} onClick={() => editor.setTheme(t)}>
                        {label}
                      </button>
                    )}
                  </For>
                </div>
              </div>
              <div class="srow">
                <div>
                  <b>Size</b>
                  <small>How large the editor is drawn; the slides keep their own size</small>
                </div>
                <div class="stepper" style={{ width: "auto" }}>
                  <button class="btn icon small" onClick={() => editor.setZoom(editor.zoom() - 10)} aria-label="Smaller">
                    −
                  </button>
                  <span class="mono" style={{ "min-width": "48px", "text-align": "center" }}>
                    {editor.zoom()}%
                  </span>
                  <button class="btn icon small" onClick={() => editor.setZoom(editor.zoom() + 10)} aria-label="Larger">
                    +
                  </button>
                </div>
              </div>
            </div>
          </Show>
          <Show when={section() === "help"}>
            <h2>Help</h2>
            <div class="card">
              <div class="srow">
                <div>
                  <b>Version</b>
                  <small>Mango Tela {editor.language()?.version}, with the Tela compiler of the same version</small>
                </div>
              </div>
              <div class="srow">
                <div>
                  <b>How it works</b>
                  <small>A deck is a .tela text file. Every change made here rewrites its lines, and every change made to the file elsewhere shows here at once.</small>
                </div>
              </div>
            </div>
            <span class="label" style={{ "margin-top": "12px" }}>
              Keys
            </span>
            <div class="card keys">
              <For each={KEYS}>
                {([k, what]) => (
                  <>
                    <span class="kbd">{k}</span>
                    <span>{what}</span>
                  </>
                )}
              </For>
            </div>
          </Show>
        </section>
      </div>
    </div>
  );
}
