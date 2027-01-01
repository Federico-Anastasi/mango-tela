// Code: the deck's source with the colours of its syntax, the problems on their lines and in a list. The line of the
// caret picks its element on the slide, and an element picked on the slide brings its line into view.

import { createEffect, createMemo, For, on, Show } from "solid-js";
import { pieces } from "../highlight";
import { editor } from "../store";

const esc = (s: string) => s.replace(/[&<>]/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;" })[c] ?? c);
const LINE = 20;

export function Code() {
  let area: HTMLTextAreaElement | undefined;
  let scroller: HTMLDivElement | undefined;
  const words = createMemo(() => {
    const l = editor.language();
    return { elements: new Set(l?.elements.map((e) => e.name) ?? []), props: new Set(l?.props.map((p) => p.name) ?? []) };
  });
  const lines = createMemo(() => editor.source().split("\n"));
  const html = createMemo(() => {
    const { elements, props } = words();
    return `${lines()
      .map((l) => pieces(l, elements, props).map((p) => (p.kind === "plain" ? esc(p.text) : `<span class="tk-${p.kind}">${esc(p.text)}</span>`)).join(""))
      .join("\n")}\n`;
  });
  const marks = createMemo(() => {
    const m = new Map<number, "e" | "w">();
    for (const d of editor.compiled()?.diagnostics ?? []) if (m.get(d.line) !== "e") m.set(d.line, d.warning ? "w" : "e");
    return m;
  });
  const caretLine = () => (area ? area.value.slice(0, area.selectionStart).split("\n").length : 1);
  /** The caret's line picks its element, when a slide draws it. */
  const follow = () => {
    const l = caretLine();
    if (l === editor.line()) return;
    const drawn = (editor.compiled()?.pages ?? []).some((p) => p.boxes.some((b) => b.line === l));
    if (drawn) editor.pickLine(l);
  };
  const goto = (l: number) => {
    if (!area) return;
    const at = lines()
      .slice(0, l - 1)
      .reduce((n, x) => n + x.length + 1, 0);
    area.focus();
    area.setSelectionRange(at, at + (lines()[l - 1]?.length ?? 0));
    if (scroller) scroller.scrollTop = Math.max(0, (l - 6) * LINE);
    follow();
  };
  // A line fixed while its slide was not drawn is picked as soon as the slide is.
  createEffect(
    on(editor.compiled, () => {
      if (document.activeElement === area) follow();
    }),
  );
  createEffect(
    on(editor.line, (l) => {
      if (l === null || !scroller || document.activeElement === area) return;
      const top = (l - 1) * LINE;
      if (top < scroller.scrollTop || top > scroller.scrollTop + scroller.clientHeight - 3 * LINE) scroller.scrollTop = Math.max(0, top - 4 * LINE);
    }),
  );
  const keys = (e: KeyboardEvent & { currentTarget: HTMLTextAreaElement }) => {
    const mod = e.ctrlKey || e.metaKey;
    if (mod && e.key.toLowerCase() === "z") {
      e.preventDefault();
      if (e.shiftKey) editor.redo();
      else editor.undo();
      return;
    }
    if (mod && e.key.toLowerCase() === "y") {
      e.preventDefault();
      editor.redo();
      return;
    }
    if (mod && e.key.toLowerCase() === "s") return;
    e.stopPropagation();
    const t = e.currentTarget;
    if (e.key === "Tab") {
      e.preventDefault();
      document.execCommand("insertText", false, "  ");
    } else if (e.key === "Enter" && !e.shiftKey && !mod) {
      const before = t.value.slice(0, t.selectionStart);
      const indent = /^ */.exec(before.slice(before.lastIndexOf("\n") + 1))?.[0] ?? "";
      e.preventDefault();
      document.execCommand("insertText", false, `\n${indent}`);
    }
  };
  return (
    <div class="code">
      <div class="editor" ref={scroller}>
        <div class="editor-in">
          <div class="gutter" aria-hidden="true">
            <For each={lines()}>{(_, i) => <div classList={{ [marks().get(i() + 1) ?? "none"]: marks().has(i() + 1), cur: editor.line() === i() + 1 }}>{i() + 1}</div>}</For>
          </div>
          <div class="layers">
            <Show when={editor.line()}>{(l) => <div class="band" style={{ top: `${10 + (l() - 1) * LINE}px` }} />}</Show>
            <pre innerHTML={html()} />
            <textarea
              ref={area}
              spellcheck={false}
              autocomplete="off"
              aria-label="The deck's code"
              value={editor.source()}
              onInput={(e) => void editor.write(e.currentTarget.value, null, true)}
              onKeyDown={keys}
              onKeyUp={follow}
              onClick={follow}
            />
          </div>
        </div>
      </div>
      <Show when={(editor.compiled()?.diagnostics.length ?? 0) > 0}>
        <div class="problems" role="list" aria-label="Problems">
          <For each={editor.compiled()?.diagnostics}>
            {(d) => (
              <button role="listitem" onClick={() => goto(d.line)}>
                <i class={`dot ${d.warning ? "ring" : "error"}`} />
                <span class="ln">line {d.line}</span>
                <span>{d.message}</span>
              </button>
            )}
          </For>
        </div>
      </Show>
    </div>
  );
}
