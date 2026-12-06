// Talking to forge (Rust). Three ways:
//
//   send({ t: "preview.recenter" })           a message, no answer
//   await call("display.load", { id: 11 })    a question; resolves with forge's answer
//   useTopic<AppState>("app")                 a value forge keeps current (re-renders on change)
//
// forge calls window.forge.receive(msg). Outside forge (`npm run dev` in a browser) the mock
// in mock.ts answers instead, so the UI can be worked on without forge running.

import { useEffect, useState } from "react";

export type Msg = { t: string; [k: string]: unknown };

declare global {
  interface Window {
    ipc?: { postMessage(s: string): void };
    forge: { receive(m: Msg): void };
    __forgeQueue?: Msg[];
    /** Where forge's own protocol answers (`<base>/preview`, `<base>/tex/…`); unset outside
     *  forge. */
    __forgeBase?: string;
  }
}

let outside: ((m: Msg, receive: (m: Msg) => void) => void) | null = null;

export function send(m: Msg) {
  if (window.ipc) window.ipc.postMessage(JSON.stringify(m));
  else outside?.(m, receive);
}

// ── Calls ───────────────────────────────────────────────────────────────────────────────

let nextId = 1;
const waiting = new Map<number, { ok: (v: any) => void; fail: (e: Error) => void }>();

export function call<T = unknown>(fn: string, args: object = {}): Promise<T> {
  const id = nextId++;
  return new Promise<T>((ok, fail) => {
    waiting.set(id, { ok, fail });
    send({ t: "call", id, fn, args });
  });
}

// ── Topics ──────────────────────────────────────────────────────────────────────────────

const values = new Map<string, unknown>();
const watchers = new Map<string, Set<() => void>>();

/** A topic's current value (undefined until forge first sends it). */
export function topic<T>(name: string): T | undefined {
  return values.get(name) as T | undefined;
}

/** Follow a topic: forge is told someone is watching ("sub") and when no one is ("unsub"). */
export function useTopic<T>(name: string): T | undefined {
  const [, bump] = useState(0);
  useEffect(() => {
    let set = watchers.get(name);
    if (!set) watchers.set(name, (set = new Set()));
    const f = () => bump((n) => n + 1);
    set.add(f);
    if (set.size === 1) send({ t: "sub", topic: name });
    return () => {
      set!.delete(f);
      // The last value is kept: the next watcher shows it at once, and forge sends the
      // current one again when it's told someone watches.
      if (set!.size === 0) send({ t: "unsub", topic: name });
    };
  }, [name]);
  return values.get(name) as T | undefined;
}

// ── The clipboard ───────────────────────────────────────────────────────────────────────

// Through forge: the web view has no Edit menu, so its own copy and paste don't work there.
export function copyText(text: string) {
  if (window.ipc) void call("clipboard.write", { text }).catch(() => {});
  else void navigator.clipboard?.writeText(text).catch(() => {});
}

export async function pastedText(): Promise<string> {
  try {
    return window.ipc ? ((await call<string | null>("clipboard.read")) ?? "") : await navigator.clipboard.readText();
  } catch {
    return "";
  }
}

// ── Plain messages from forge ───────────────────────────────────────────────────────────

type Handler = (m: any) => void;
const handlers = new Map<string, Set<Handler>>();

export function on(t: string, h: Handler): () => void {
  let set = handlers.get(t);
  if (!set) handlers.set(t, (set = new Set()));
  set.add(h);
  return () => set!.delete(h);
}

function receive(m: Msg) {
  if (m.t === "reply") {
    const w = waiting.get(m.id as number);
    waiting.delete(m.id as number);
    if (m.ok) w?.ok(m.value);
    else w?.fail(new Error(String(m.error)));
  } else if (m.t === "push") {
    values.set(m.topic as string, m.value);
    watchers.get(m.topic as string)?.forEach((f) => f());
  } else {
    handlers.get(m.t)?.forEach((h) => h(m));
  }
}

export async function startBridge() {
  if (!window.ipc) outside = (await import("./mock")).mock;
  const queued = window.__forgeQueue ?? [];
  window.forge = { receive };
  window.__forgeQueue = [];
  queued.forEach(receive);
  send({ t: "ready" });
  watchHits();
}

// Where the page is UI: every element marked data-hit takes clicks; elsewhere they fall
// through to the world. Measured each frame, sent when they change.
function watchHits() {
  let last = "";
  const tick = () => {
    const rects: number[][] = [];
    document.querySelectorAll<HTMLElement>("[data-hit]").forEach((el) => {
      const r = el.getBoundingClientRect();
      if (r.width > 0 && r.height > 0) rects.push([r.x, r.y, r.width, r.height].map(Math.round));
    });
    const s = JSON.stringify(rects);
    if (s !== last) {
      last = s;
      send({ t: "hits", rects });
    }
    requestAnimationFrame(tick);
  };
  requestAnimationFrame(tick);
}

/** What forge says about itself (topic "app"). */
export type AppState = {
  connected: boolean;
  /** The sandbox exists: saving works. */
  sandbox: boolean;
  /** Counts history changes (saves, undo, redo): editors re-read their record when it moves. */
  history: number;
  /** The spawn selected in the world. */
  selection: { kind: "creature" | "gameobject"; entry: number; guid: number; name: string; display: number } | null;
};

export const NEEDS_SANDBOX = "The sandbox isn't ready (Settings › Sandbox)";
