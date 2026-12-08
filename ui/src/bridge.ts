// Talking to forge (Rust). Three ways:
//
//   send({ t: "preview.recenter" })           a message, no answer
//   await call("display.load", { id: 11 })    a question; resolves with forge's answer
//   useTopic<AppState>("app")                 a value forge keeps current (re-renders on change)
//
// forge calls window.forge.receive(msg). Outside forge (`npm run dev` in a browser) the mock
// in mock.ts answers instead, so the UI can be worked on without forge running.
//
// `Bridge` is the one object behind all three: the calls waiting for their answer, each
// topic's last value and who watches it, and who hears which plain message. It also tells
// forge where the page is UI (`hits`) and which mouse pointer it wants (`cursor`).

import { useEffect, useState } from "react";
import { Signal } from "./kit/signal";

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

type Handler = (m: any) => void;

class Bridge {
  /** Outside forge: what answers instead (the mock). */
  private outside: ((m: Msg, receive: (m: Msg) => void) => void) | null = null;
  /** The calls waiting for their answer, by id. */
  private readonly waiting = new Map<number, { ok: (v: any) => void; fail: (e: Error) => void }>();
  private nextId = 1;
  /** Each topic's last value (kept while nobody watches: the next watcher shows it at once). */
  private readonly values = new Map<string, unknown>();
  private readonly topics = new Map<string, Signal>();
  private readonly handlers = new Map<string, Set<Handler>>();

  /** Whether the page runs inside forge (else in a browser, with the mock). */
  get inForge(): boolean {
    return !!window.ipc;
  }

  /** A message to forge, no answer. */
  readonly send = (m: Msg) => {
    if (window.ipc) window.ipc.postMessage(JSON.stringify(m));
    else this.outside?.(m, this.receive);
  };

  /** A question to forge; resolves with its answer (or fails with its error). */
  readonly call = <T = unknown>(fn: string, args: object = {}): Promise<T> => {
    const id = this.nextId++;
    return new Promise<T>((ok, fail) => {
      this.waiting.set(id, { ok, fail });
      this.send({ t: "call", id, fn, args });
    });
  };

  /** Calls `h` with every plain message of kind `t` forge sends; returns the letting go. */
  readonly on = (t: string, h: Handler): (() => void) => {
    let set = this.handlers.get(t);
    if (!set) this.handlers.set(t, (set = new Set()));
    set.add(h);
    return () => set!.delete(h);
  };

  /** A topic's last value. */
  value<T>(topic: string): T | undefined {
    return this.values.get(topic) as T | undefined;
  }

  /** Calls `fn` whenever `topic` gets a new value; returns the letting go. forge is told
   *  when someone starts watching a topic ("sub") and when no one does any more ("unsub"). */
  watch(topic: string, fn: () => void): () => void {
    let signal = this.topics.get(topic);
    if (!signal) this.topics.set(topic, (signal = new Signal()));
    const first = !signal.watched;
    const stop = signal.watch(fn);
    if (first) this.send({ t: "sub", topic });
    return () => {
      stop();
      // forge sends the current value again when it's told someone watches.
      if (!signal!.watched) this.send({ t: "unsub", topic });
    };
  }

  /** What forge sent: a call's answer, a topic's new value, or a plain message. */
  private readonly receive = (m: Msg) => {
    if (m.t === "reply") {
      const w = this.waiting.get(m.id as number);
      this.waiting.delete(m.id as number);
      if (m.ok) w?.ok(m.value);
      else w?.fail(new Error(String(m.error)));
    } else if (m.t === "push") {
      this.values.set(m.topic as string, m.value);
      this.topics.get(m.topic as string)?.tell();
    } else {
      this.handlers.get(m.t)?.forEach((h) => h(m));
    }
  };

  /** Once, as the page starts: forge's messages come in from now (those it sent before are
   *  taken first), and it is told the page is ready. */
  readonly start = async () => {
    if (!window.ipc) this.outside = (await import("./mock")).mock;
    const queued = window.__forgeQueue ?? [];
    window.forge = { receive: this.receive };
    window.__forgeQueue = [];
    queued.forEach(this.receive);
    this.send({ t: "ready" });
    this.watchHits();
    this.watchPointer();
  };

  /** Where the page is UI: every element marked data-hit takes clicks; elsewhere they fall
   *  through to the world. Measured each frame, sent when they change. */
  private watchHits() {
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
        this.send({ t: "hits", rects });
      }
      requestAnimationFrame(tick);
    };
    requestAnimationFrame(tick);
  }

  /** The mouse pointer the page's style asks for where it is (an I-beam over a text box, a
   *  hand, a grab), sent when it changes: forge shows it (on macOS the window's own pointer
   *  covers the web view's). */
  private watchPointer() {
    let last = "";
    document.addEventListener("pointerover", (e) => {
      const css = e.target instanceof Element ? getComputedStyle(e.target).cursor : "default";
      if (css === last) return;
      last = css;
      this.send({ t: "cursor", css });
    });
  }
}

const bridge = new Bridge();
export const { send, call, on, start: startBridge } = bridge;

/** Follow a topic: the component is drawn again whenever forge sends a new value. */
export function useTopic<T>(name: string): T | undefined {
  const [, bump] = useState(0);
  useEffect(() => bridge.watch(name, () => bump((n) => n + 1)), [name]);
  return bridge.value<T>(name);
}

// ── The clipboard ───────────────────────────────────────────────────────────────────────

// Through forge: the web view has no Edit menu, so its own copy and paste don't work there.
export function copyText(text: string) {
  if (bridge.inForge) void call("clipboard.write", { text }).catch(() => {});
  else void navigator.clipboard?.writeText(text).catch(() => {});
}

export async function pastedText(): Promise<string> {
  try {
    return bridge.inForge ? ((await call<string | null>("clipboard.read")) ?? "") : await navigator.clipboard.readText();
  } catch {
    return "";
  }
}

/** What forge says about itself (topic "app"). */
export type AppState = {
  connected: boolean;
  /** Counts history changes (saves, undo, redo): editors re-read their record when it moves. */
  history: number;
  /** The spawn selected in the world. */
  selection: { kind: "creature" | "gameobject"; entry: number; guid: number; name: string; display: number; faction: number } | null;
};

export const NEEDS_DATABASE = "The database isn't connected (Settings › Database)";
