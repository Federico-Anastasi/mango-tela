// The tools over the slide: undo and redo, what can be added to it, and the ways out of the editor: export, present.

import { Show } from "solid-js";
import { backend, type Export } from "../api";
import { addImages, callSnippet, insert, SNIPPETS } from "../gestures";
import { editor } from "../store";
import { Icon } from "./Icon";
import { openMenu, type MenuEntry } from "./Menu";
import { openPresenter } from "./Present";

function components(at: HTMLElement) {
  const defs = (editor.compiled()?.defs ?? []).filter((d) => !d.slide);
  const entries: MenuEntry[] = defs.length
    ? defs.map((d) => ({
        label: d.name,
        sub: `${d.params.map((p) => p.name).join(", ") || "no values"} · ${d.file || "this deck"}, line ${d.line}`,
        icon: "component",
        run: () => void insert(callSnippet(d)),
      }))
    : [{ head: "This deck and its libraries define no components yet" }];
  openMenu(at, entries);
}

function exportMenu(at: HTMLElement) {
  const p = editor.path();
  if (p === null) return;
  const download = (kind: Export) => {
    void editor
      .saveNow()
      .then(() => backend.download(p, kind))
      .catch((e: unknown) => editor.say(`The deck was not exported: ${(e as Error).message}`));
  };
  openMenu(at, [
    { label: "PDF", sub: "The slides, one a page", icon: "download", run: () => download("pdf") },
    { label: "PDF with notes", sub: "Each slide over what the speaker says", icon: "download", run: () => download("pdf-notes") },
    { label: "PowerPoint", sub: "Editable shapes, one slide each", icon: "download", run: () => download("pptx") },
  ]);
}

export function Tools() {
  let picker: HTMLInputElement | undefined;
  const has = () => (editor.compiled()?.pages.length ?? 0) > 0;
  return (
    <div class="tools" role="toolbar" aria-label="Tools">
      <button class="btn icon minor" disabled={!editor.canUndo()} onClick={() => editor.undo()} title="Undo (Ctrl+Z)" aria-label="Undo">
        <Icon name="undo" />
      </button>
      <button class="btn icon minor" disabled={!editor.canRedo()} onClick={() => editor.redo()} title="Redo (Ctrl+Shift+Z)" aria-label="Redo">
        <Icon name="redo" />
      </button>
      <div class="sep" />
      <button class="btn minor" onClick={() => void insert(SNIPPETS.text)} title="Add a text" aria-label="Text">
        <Icon name="text" />
        <span class="lbl">Text</span>
      </button>
      <button
        class="btn minor"
        title="Add a shape"
        aria-label="Shape"
        onClick={(e) =>
          openMenu(e.currentTarget, [
            { label: "Rectangle", icon: "rect", run: () => void insert(SNIPPETS.rect) },
            { label: "Ellipse", icon: "ellipse", run: () => void insert(SNIPPETS.ellipse) },
            { label: "Line", icon: "line", run: () => void insert(SNIPPETS.line) },
          ])
        }
      >
        <Icon name="rect" />
        <span class="lbl">Shape</span>
        <Icon name="down" size={12} />
      </button>
      <button class="btn minor" onClick={() => picker?.click()} title="Add an image: a PNG, JPEG or WebP file" aria-label="Image">
        <Icon name="image" />
        <span class="lbl">Image</span>
      </button>
      <input
        ref={picker}
        type="file"
        accept=".png,.jpg,.jpeg,.webp"
        multiple
        hidden
        onChange={(e) => {
          void addImages([...(e.currentTarget.files ?? [])]);
          e.currentTarget.value = "";
        }}
      />
      <button
        class="btn minor"
        title="Add a row, a column, a stack or a grid"
        aria-label="Layout"
        onClick={(e) =>
          openMenu(e.currentTarget, [
            { label: "Row", sub: "Side by side", icon: "row", run: () => void insert(SNIPPETS.row) },
            { label: "Column", sub: "One under the other", icon: "column", run: () => void insert(SNIPPETS.column) },
            { label: "Stack", sub: "On top of each other", icon: "stack", run: () => void insert(SNIPPETS.stack) },
            { label: "Grid", sub: "Cells in columns", icon: "grid", run: () => void insert(SNIPPETS.grid) },
          ])
        }
      >
        <Icon name="row" />
        <span class="lbl">Layout</span>
        <Icon name="down" size={12} />
      </button>
      <button class="btn minor" onClick={(e) => components(e.currentTarget)} title="Add a component of this deck or its libraries" aria-label="Components">
        <Icon name="component" />
        <span class="lbl">Components</span>
        <Icon name="down" size={12} />
      </button>
      <div class="sep" />
      <label class="toggle" title="When no rule of the layout puts a dragged element where it is let go, it may stay there in a free position">
        <button class="switch" classList={{ on: editor.free() }} role="switch" aria-checked={editor.free()} onClick={() => editor.setFree(!editor.free())} />
        <span class="lbl">Free position</span>
      </label>
      <label class="toggle" title="A padding written by a drag stays the same above and below, and left and right">
        <button class="switch" classList={{ on: editor.symmetric() }} role="switch" aria-checked={editor.symmetric()} onClick={() => editor.setSymmetric(!editor.symmetric())} />
        <span class="lbl">Symmetric</span>
      </label>
      <div class="outs">
        <button class="btn minor" disabled={editor.path() === null} onClick={(e) => exportMenu(e.currentTarget)} title="Export the deck" aria-label="Export">
          <Icon name="download" />
          <span class="lbl">Export</span>
          <Icon name="down" size={12} />
        </button>
        <Show when={backend.folder}>
          <button class="btn icon minor" disabled={!has()} onClick={() => openPresenter()} title="Presenter view, in a window of its own" aria-label="Presenter view">
            <Icon name="monitor" />
          </button>
        </Show>
        <button class="btn primary" disabled={!has()} onClick={() => editor.setPresenting(editor.slide())} title="Present from this slide (F5)">
          <Icon name="play" size={14} />
          Present
        </button>
      </div>
    </div>
  );
}
