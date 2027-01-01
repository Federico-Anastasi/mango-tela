// The editor's page: the bar, the slides on the left, the slide in the middle with its notes, Design and Code on the
// right. The keys that act on what is picked are read here, once.

import { createEffect, createSignal, onCleanup, onMount, Show } from "solid-js";
import { Bar, settingsOpen } from "./components/Bar";
import { Canvas, nudge } from "./components/Canvas";
import { Code } from "./components/Code";
import { Icon } from "./components/Icon";
import { Inspector } from "./components/Inspector";
import { MenuLayer } from "./components/Menu";
import { Notes } from "./components/Notes";
import { Presenter, PresenterLink, Slideshow } from "./components/Present";
import { Rail } from "./components/Rail";
import { Settings } from "./components/Settings";
import { Tools } from "./components/Tools";
import { pickedText, startWriting } from "./components/Writer";
import { elementGesture, slideGesture } from "./gestures";
import { editor, keep, read } from "./store";

const typingIn = (t: EventTarget | null) => t instanceof HTMLElement && (t.isContentEditable || ["INPUT", "TEXTAREA", "SELECT"].includes(t.tagName));

function keys(e: KeyboardEvent) {
  const mod = e.ctrlKey || e.metaKey;
  const k = e.key.toLowerCase();
  if (mod && k === "s") {
    e.preventDefault();
    void editor.saveNow();
    return;
  }
  if (typingIn(e.target) || editor.presenting() !== null || settingsOpen()) return;
  const box = editor.selected() === null ? null : editor.page()?.boxes[editor.selected() ?? 0];
  const element = box !== null && box !== undefined && box.parent !== null;
  const act = (f: () => void) => {
    e.preventDefault();
    f();
  };
  if (mod && k === "z") return act(() => (e.shiftKey ? editor.redo() : editor.undo()));
  if (mod && k === "y") return act(() => editor.redo());
  if (e.key === "F5") return act(() => editor.setPresenting(editor.slide()));
  if (mod && k === "d") return act(() => (element ? void elementGesture("duplicate") : void slideGesture(editor.slide(), "duplicate")));
  if (e.key === "Delete" || e.key === "Backspace") {
    if (element) act(() => void elementGesture("delete"));
    return;
  }
  if (e.altKey && (e.key === "ArrowUp" || e.key === "ArrowDown")) {
    const dir = e.key === "ArrowUp" ? "up" : "down";
    return act(() => (element ? void elementGesture(dir) : void slideGesture(editor.slide(), dir)));
  }
  if (e.key === "Escape") return act(() => editor.pickBox(box?.parent ?? null));
  if (e.key === "Enter") {
    const t = pickedText();
    if (t) act(() => void startWriting(t));
    return;
  }
  const arrows: Record<string, [number, number]> = { ArrowLeft: [-1, 0], ArrowRight: [1, 0], ArrowUp: [0, -1], ArrowDown: [0, 1] };
  const d = arrows[e.key];
  if (!d) return;
  const by = e.shiftKey ? 10 : 1;
  if (element && nudge(d[0] * by, d[1] * by)) return act(() => undefined);
  if (editor.line() === null) act(() => editor.showSlide(editor.slide() + d[0] + d[1]));
}

function Panel() {
  // Design and Code each keep their own width: code wants more room.
  const stored = (tab: string, fallback: number) => Number(read(`panel-${tab}`)) || fallback;
  const [widths, setWidths] = createSignal({ design: stored("design", 360), code: stored("code", 520) });
  const width = () => widths()[editor.tab()];
  const setWidth = (w: number) => setWidths({ ...widths(), [editor.tab()]: w });
  const [resizing, setResizing] = createSignal(false);
  createEffect(() => document.documentElement.style.setProperty("--panel", `${width()}px`));
  const drag = (e: PointerEvent) => {
    const el = e.currentTarget as HTMLElement;
    el.setPointerCapture(e.pointerId);
    setResizing(true);
    const right = el.parentElement?.getBoundingClientRect().right ?? innerWidth;
    const move = (m: PointerEvent) => setWidth(Math.round(Math.max(280, Math.min(760, right - m.clientX))));
    const up = () => {
      setResizing(false);
      el.removeEventListener("pointermove", move);
      el.removeEventListener("pointerup", up);
      keep(`panel-${editor.tab()}`, String(width()));
    };
    el.addEventListener("pointermove", move);
    el.addEventListener("pointerup", up);
  };
  return (
    <aside class="panel" aria-label="Design and code">
      <div class="resizer" classList={{ on: resizing() }} onPointerDown={drag} role="separator" aria-label="Panel width" />
      <div class="panel-top">
        <div class="segments" role="tablist">
          <button role="tab" classList={{ on: editor.tab() === "design" }} aria-selected={editor.tab() === "design"} onClick={() => editor.setTab("design")}>
            Design
          </button>
          <button role="tab" classList={{ on: editor.tab() === "code" }} aria-selected={editor.tab() === "code"} onClick={() => editor.setTab("code")}>
            Code
          </button>
        </div>
      </div>
      <Show when={editor.tab() === "design"} fallback={<Code />}>
        <Inspector />
      </Show>
    </aside>
  );
}

export function App() {
  createEffect(() => {
    const t = editor.theme();
    if (t === "system") delete document.documentElement.dataset.mangoTheme;
    else document.documentElement.dataset.mangoTheme = t;
  });
  createEffect(() => {
    document.documentElement.style.zoom = String(editor.zoom() / 100);
  });
  if (new URLSearchParams(location.search).has("presenter")) return <Presenter />;
  onMount(() => {
    void editor.start();
    addEventListener("keydown", keys);
    onCleanup(() => removeEventListener("keydown", keys));
  });
  return (
    <div class="app">
      <Bar />
      <div class="work">
        <Rail />
        <main class="middle">
          <Tools />
          <Canvas />
          <Notes />
        </main>
        <Panel />
      </div>
      <MenuLayer />
      <PresenterLink />
      <Show when={editor.presenting() !== null}>
        <Slideshow />
      </Show>
      <Show when={settingsOpen()}>
        <Settings />
      </Show>
      <Show when={editor.notice()}>
        {(n) => (
          <div class="notice" role="status">
            <span>{n()}</span>
            <button class="btn icon small minor" aria-label="Close" onClick={() => editor.say("")}>
              <Icon name="close" size={14} />
            </button>
          </div>
        )}
      </Show>
    </div>
  );
}
