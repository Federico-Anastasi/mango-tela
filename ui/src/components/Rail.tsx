// The slides of the deck, small, on the left: pick one, add one, copy, move or delete it; drag one to reorder.

import { createMemo, createSignal, For, Show } from "solid-js";
import { moveSlide, newSlide, slideGesture } from "../gestures";
import { editor } from "../store";
import { Icon } from "./Icon";
import { openMenu, type MenuEntry } from "./Menu";

function addMenu(at: HTMLElement | { x: number; y: number }) {
  const kinds = (editor.compiled()?.defs ?? []).filter((d) => d.slide);
  const entries: MenuEntry[] = [{ label: "New slide", sub: "Laid out like the one shown", icon: "plus", run: () => void newSlide() }];
  if (kinds.length) entries.push("rule", { head: "Kinds of slide in this deck" }, ...kinds.map((k) => ({ label: k.name, sub: k.params.map((p) => p.name).join(", ") || undefined, icon: "file" as const, run: () => void newSlide(k) })));
  openMenu(at, entries);
}

function slideMenu(i: number, at: HTMLElement | { x: number; y: number }) {
  const count = editor.compiled()?.pages.length ?? 0;
  const entries: MenuEntry[] = [
    { label: "New slide after it", icon: "plus", run: () => (editor.showSlide(i), void newSlide()) },
    { label: "Duplicate", icon: "copy", hint: "Ctrl+D", run: () => void slideGesture(i, "duplicate") },
  ];
  if (i > 0) entries.push({ label: "Move up", icon: "up", hint: "Alt+↑", run: () => void slideGesture(i, "up") });
  if (i < count - 1) entries.push({ label: "Move down", icon: "down", hint: "Alt+↓", run: () => void slideGesture(i, "down") });
  entries.push("rule", { label: "Delete slide", icon: "trash", danger: true, hint: "Delete", run: () => void slideGesture(i, "delete") });
  openMenu(at, entries);
}

export function Rail() {
  const [dragging, setDragging] = createSignal<number | null>(null);
  const [drop, setDrop] = createSignal<{ at: number; before: boolean } | null>(null);
  const pages = () => editor.compiled()?.pages ?? [];
  const troubled = createMemo(() => editor.problems().map((own) => (own.length === 0 ? null : own.some((x) => !x.warning) ? "error" : "ring")));
  const ratio = () => `${editor.compiled()?.width ?? 16} / ${editor.compiled()?.height ?? 9}`;
  const finish = (to: { at: number; before: boolean }) => {
    const from = dragging();
    setDragging(null);
    setDrop(null);
    if (from === null) return;
    let dest = to.before ? to.at : to.at + 1;
    if (dest > from) dest -= 1;
    void moveSlide(from, dest);
  };
  const keys = (i: number, e: KeyboardEvent) => {
    const mod = e.ctrlKey || e.metaKey;
    if (e.altKey && (e.key === "ArrowUp" || e.key === "ArrowDown")) void slideGesture(i, e.key === "ArrowUp" ? "up" : "down");
    else if (e.key === "ArrowUp" || e.key === "ArrowDown") editor.showSlide(i + (e.key === "ArrowUp" ? -1 : 1));
    else if (e.key === "Delete" || e.key === "Backspace") void slideGesture(i, "delete");
    else if (mod && e.key.toLowerCase() === "d") void slideGesture(i, "duplicate");
    else return;
    e.preventDefault();
    e.stopPropagation();
    queueMicrotask(() => document.querySelector<HTMLButtonElement>(".thumb.on")?.focus());
  };
  return (
    <aside class="rail" aria-label="Slides">
      <div class="rail-top">
        <span class="label">
          Slides <span class="faint">{pages().length || ""}</span>
        </span>
        <button class="btn icon small minor" disabled={editor.path() === null} onClick={(e) => addMenu(e.currentTarget)} aria-label="New slide" title="New slide">
          <Icon name="plus" />
        </button>
      </div>
      <div class="thumbs" onDragOver={(e) => e.preventDefault()}>
        <For each={pages()}>
          {(p, i) => (
            <button
              class="thumb"
              classList={{
                on: i() === editor.slide(),
                dragging: dragging() === i(),
                "drop-before": drop()?.at === i() && drop()?.before === true,
                "drop-after": drop()?.at === i() && drop()?.before === false,
              }}
              draggable={true}
              aria-label={`Slide ${i() + 1}`}
              aria-current={i() === editor.slide() ? "true" : undefined}
              onClick={() => editor.showSlide(i())}
              onKeyDown={(e) => keys(i(), e)}
              onContextMenu={(e) => {
                e.preventDefault();
                editor.showSlide(i());
                slideMenu(i(), { x: e.clientX, y: e.clientY });
              }}
              onDragStart={(e) => {
                setDragging(i());
                e.dataTransfer?.setData("text/plain", String(i()));
                if (e.dataTransfer) e.dataTransfer.effectAllowed = "move";
              }}
              onDragEnd={() => {
                setDragging(null);
                setDrop(null);
              }}
              onDragOver={(e) => {
                if (dragging() === null) return;
                e.preventDefault();
                const r = e.currentTarget.getBoundingClientRect();
                setDrop({ at: i(), before: e.clientY < r.top + r.height / 2 });
              }}
              onDrop={(e) => {
                e.preventDefault();
                const d = drop();
                if (d) finish(d);
              }}
            >
              <span class="n">{i() + 1}</span>
              <span class="pic" classList={{ stale: p.broken }}>
                <span class="art" style={{ "aspect-ratio": ratio() }} innerHTML={p.svg} />
                <Show when={troubled()[i()]}>{(kind) => <i class={`dot bad ${kind()}`} title={p.broken ? "This slide has an error: it is shown as it was before" : "This slide has a problem"} />}</Show>
                <span class="thumb-actions">
                  <span
                    class="btn icon small"
                    role="button"
                    tabIndex={-1}
                    aria-label="More"
                    onClick={(e) => {
                      e.stopPropagation();
                      editor.showSlide(i());
                      slideMenu(i(), e.currentTarget);
                    }}
                  >
                    <Icon name="more" />
                  </span>
                </span>
              </span>
            </button>
          )}
        </For>
        <Show when={editor.path() !== null}>
          <button class="btn minor new-slide" onClick={(e) => addMenu(e.currentTarget)}>
            <Icon name="plus" />
            New slide
          </button>
        </Show>
      </div>
    </aside>
  );
}
