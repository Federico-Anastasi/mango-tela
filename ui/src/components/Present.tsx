// Presenting: the slides on the whole screen, and the presenter's view in a window of its own, with the next slide,
// the notes and the time. The two windows speak over a channel of the browser.

import { createEffect, createMemo, createSignal, For, onCleanup, onMount, Show } from "solid-js";
import { editor } from "../store";
import mark from "../mango-tela.svg";
import { Icon } from "./Icon";

interface Deck {
  pages: { svg: string; notes: string[] }[];
  width: number;
  height: number;
  at: number;
  name: string;
}
type Message = { type: "hello" } | { type: "go"; at: number } | ({ type: "deck" } & Deck);

const channel = new BroadcastChannel("mango-tela");
const send = (m: Message) => channel.postMessage(m);

export function openPresenter() {
  window.open("/?presenter", "mango-tela-presenter", "popup,width=1280,height=800");
}

/** In the editor's window: tells the presenter's window what is shown, and follows it when it moves on. */
export function PresenterLink() {
  const state = createMemo<Deck>(() => {
    const c = editor.compiled();
    return {
      pages: (c?.pages ?? []).map((p) => ({ svg: p.svg, notes: p.notes })),
      width: c?.width ?? 1920,
      height: c?.height ?? 1080,
      at: editor.presenting() ?? editor.slide(),
      name: editor.path() ?? "",
    };
  });
  createEffect(() => send({ type: "deck", ...state() }));
  const listen = (e: MessageEvent<Message>) => {
    if (e.data.type === "hello") send({ type: "deck", ...state() });
    if (e.data.type === "go") {
      if (editor.presenting() !== null) editor.setPresenting(e.data.at);
      else editor.showSlide(e.data.at);
    }
  };
  channel.addEventListener("message", listen);
  onCleanup(() => channel.removeEventListener("message", listen));
  return null;
}

const step = (e: KeyboardEvent): number | "end" | null => {
  if (["ArrowRight", "ArrowDown", "PageDown", " ", "Enter", "n"].includes(e.key)) return 1;
  if (["ArrowLeft", "ArrowUp", "PageUp", "Backspace", "p"].includes(e.key)) return -1;
  if (e.key === "Escape") return "end";
  return null;
};

/** The slides on the whole screen, from the slide shown in the editor. */
export function Slideshow() {
  const count = () => editor.compiled()?.pages.length ?? 0;
  const go = (d: number) => {
    const at = editor.presenting();
    if (at === null) return;
    editor.setPresenting(Math.max(0, Math.min(count() - 1, at + d)));
  };
  const end = () => {
    const at = editor.presenting();
    editor.setPresenting(null);
    if (at !== null) editor.showSlide(at);
    if (document.fullscreenElement) void document.exitFullscreen();
  };
  const svg = () => editor.compiled()?.pages[editor.presenting() ?? 0]?.svg ?? "";
  const ratio = () => (editor.compiled()?.width ?? 1920) / (editor.compiled()?.height ?? 1080);
  onMount(() => {
    void document.documentElement.requestFullscreen?.().catch(() => undefined);
    const keys = (e: KeyboardEvent) => {
      const s = step(e);
      if (s === null) return;
      e.preventDefault();
      e.stopPropagation();
      if (s === "end") end();
      else go(s);
    };
    const left = () => {
      if (!document.fullscreenElement) end();
    };
    addEventListener("keydown", keys, true);
    document.addEventListener("fullscreenchange", left);
    onCleanup(() => {
      removeEventListener("keydown", keys, true);
      document.removeEventListener("fullscreenchange", left);
    });
  });
  return (
    <div class="show" onClick={() => go(1)} onContextMenu={(e) => (e.preventDefault(), go(-1))}>
      <div class="frame" style={{ width: `min(100vw, calc(100vh * ${ratio()}))`, "aspect-ratio": String(ratio()) }} innerHTML={svg()} />
    </div>
  );
}

const clock = (ms: number) => {
  const s = Math.floor(ms / 1000);
  const two = (n: number) => String(n).padStart(2, "0");
  return `${Math.floor(s / 60)}:${two(s % 60)}`;
};

/** The presenter's window: this slide, the next one, the notes, how long the talk has run. */
export function Presenter() {
  const [deck, setDeck] = createSignal<Deck | null>(null);
  const [started, setStarted] = createSignal(Date.now());
  const [now, setNow] = createSignal(Date.now());
  onMount(() => {
    document.title = "Presenter view · Mango Tela";
    const listen = (e: MessageEvent<Message>) => {
      if (e.data.type === "deck") {
        const { type: _, ...d } = e.data;
        setDeck(d);
      }
    };
    channel.addEventListener("message", listen);
    send({ type: "hello" });
    // A clock has to tick: it is the one thing on the page that changes by itself.
    const tick = setInterval(() => setNow(Date.now()), 1000);
    const keys = (e: KeyboardEvent) => {
      const s = step(e);
      const d = deck();
      if (s === null || s === "end" || !d) return;
      e.preventDefault();
      send({ type: "go", at: Math.max(0, Math.min(d.pages.length - 1, d.at + s)) });
    };
    addEventListener("keydown", keys);
    onCleanup(() => {
      channel.removeEventListener("message", listen);
      clearInterval(tick);
      removeEventListener("keydown", keys);
    });
  });
  const go = (d: number) => {
    const s = deck();
    if (s) send({ type: "go", at: Math.max(0, Math.min(s.pages.length - 1, s.at + d)) });
  };
  return (
    <div class="presenter">
      <header class="bar">
        <div class="mark">
          <img src={mark} alt="" />
          <span class="word">
            mango <span>tela</span>
          </span>
        </div>
        <span class="muted">Presenter view · {deck()?.name}</span>
        <div class="spacer" />
        <span class="clock" title="How long the talk has run">
          {clock(now() - started())}
        </span>
        <button class="btn minor" onClick={() => setStarted(Date.now())}>
          Restart the time
        </button>
      </header>
      <Show when={deck()} fallback={<div class="empty">Open the editor in the other window: this view follows it.</div>}>
        {(d) => (
          <div class="presenter-body">
            <div class="side">
              <div class="now" innerHTML={d().pages[d().at]?.svg ?? ""} />
              <div class="tools">
                <button class="btn" onClick={() => go(-1)} disabled={d().at === 0}>
                  <Icon name="left" />
                  Back
                </button>
                <span class="mono muted">
                  {d().at + 1} / {d().pages.length}
                </span>
                <button class="btn" onClick={() => go(1)} disabled={d().at >= d().pages.length - 1}>
                  Next
                  <Icon name="right" />
                </button>
                <div class="spacer" />
                <span class="faint">{new Date(now()).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" })}</span>
              </div>
            </div>
            <div class="side">
              <span class="label">Next</span>
              <Show when={d().pages[d().at + 1]} fallback={<div class="card hint-card">The last slide.</div>}>
                {(next) => <div class="next" innerHTML={next().svg} />}
              </Show>
              <span class="label">Notes</span>
              <div class="card said">
                <Show when={(d().pages[d().at]?.notes.length ?? 0) > 0} fallback={<p class="faint">No notes on this slide.</p>}>
                  <For each={d().pages[d().at]?.notes}>{(n) => <p>{n}</p>}</For>
                </Show>
              </div>
            </div>
          </div>
        )}
      </Show>
    </div>
  );
}
