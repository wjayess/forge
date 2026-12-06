// Windows, forge's way: fixed in the middle (never dragged or resized), one at a time, modal
// for the world; a window with unsaved changes asks before it makes way. Small prompts and
// wizards are modals over the window.
//
//   defineWindow("displays", DisplayEditor)       once, in app/windows.ts
//   openWindow("displays", { id: 11 })            from anywhere (asks the open window first)
//   const pick = await ask({ title, body, buttons })   a prompt; resolves with the button's key

import { ComponentType, ReactNode, useEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { Surface } from "./basics";
import { countWindow, useEsc } from "./layers";

// ── One window at a time ────────────────────────────────────────────────────────────────

type Open = { key: string; props: object; n: number } | null;
type Guard = () => Promise<boolean>;

const registry = new Map<string, ComponentType<any>>();
let current: Open = null;
let guard: Guard | null = null;
let opened = 0;
const hostSubs = new Set<() => void>();
const setCurrent = (o: Open) => {
  current = o;
  guard = null;
  hostSubs.forEach((f) => f());
};

export function defineWindow<P extends object>(key: string, component: ComponentType<P & { close: () => void }>) {
  registry.set(key, component);
}

/** Open a window. The one that's open makes way first (with unsaved changes it asks, and
 *  this resolves false if the user keeps editing). */
export async function openWindow(key: string, props: object = {}): Promise<boolean> {
  if (current && guard && !(await guard())) return false;
  setCurrent({ key, props, n: ++opened });
  return true;
}

/** Close the open window, through its unsaved-changes question. */
export async function closeWindow(): Promise<boolean> {
  if (current && guard && !(await guard())) return false;
  setCurrent(null);
  return true;
}

/** The open window's "may I leave?" (an editor asks about unsaved changes here). */
export function useLeaveGuard(fn: Guard) {
  const ref = useRef(fn);
  ref.current = fn;
  useEffect(() => {
    const g = () => ref.current();
    guard = g;
    return () => {
      if (guard === g) guard = null;
    };
  }, []);
}

/** Where the open window is drawn. */
export function WindowHost() {
  const [, bump] = useState(0);
  useEffect(() => {
    const f = () => bump((n) => n + 1);
    hostSubs.add(f);
    return () => {
      hostSubs.delete(f);
    };
  }, []);
  if (!current) return null;
  const C = registry.get(current.key);
  if (!C) return null;
  return <C key={current.n} {...current.props} close={() => void closeWindow()} />;
}

export function windowOpen(): string | null {
  return current?.key ?? null;
}

// ── Modal for the world ─────────────────────────────────────────────────────────────────

function useWorldModal() {
  useEffect(() => {
    countWindow(1);
    return () => countWindow(-1);
  }, []);
}

/** A window: a dim backdrop over the world (below the menu bar), the frame fixed in the
 *  middle, a title and ✖. Esc and ✖ call `onClose` (which may ask first). An editor's is the
 *  standard size; a small one (Settings, Find spawn) gives its `width`, and a `height` when it
 *  holds a list (else it is as tall as what's in it). */
export function Window(props: { title: string; onClose: () => void; children: ReactNode; width?: number; height?: number }) {
  useWorldModal();
  useEsc(props.onClose);
  const small = props.width !== undefined;
  return (
    <>
      <Surface className="backdrop" fill="backdrop-fill" hit />
      <Surface className={"window" + (small ? " small-window" : "")} fill="window-fill" hit layer style={small ? { width: props.width, height: props.height ?? "auto" } : undefined}>
        <div className="titlebar">
          <span className="strong">{props.title}</span>
          <button className="icon" title="Close (Esc)" onClick={props.onClose}>
            ✖
          </button>
        </div>
        {props.children}
      </Surface>
    </>
  );
}

/** A window over the window: a wizard, a prompt, the enlarged preview. Dims what's below and
 *  takes its clicks; Esc calls `onClose`. */
export function Modal(props: { title?: string; width?: number | string; onClose: () => void; children: ReactNode; x?: boolean }) {
  const ref = useRef<HTMLDivElement>(null);
  useWorldModal();
  useEsc(props.onClose);
  // Nothing under a modal is typed into: a box that had the keyboard lets go.
  useEffect(() => {
    const a = document.activeElement;
    if (a instanceof HTMLElement && !ref.current?.contains(a)) a.blur();
  }, []);
  // Drawn at the top of the page, whichever window it belongs to: later ones lie over
  // earlier ones.
  return createPortal(
    <div className="modal-layer" ref={ref} data-hit="">
      <Surface className="modal-dim" fill="modal-dim-fill" />
      <Surface className="modal" fill="window-fill" layer style={{ width: props.width }}>
        {(props.title || props.x) && (
          <div className="titlebar">
            <span className="strong">{props.title}</span>
            {props.x && (
              <button className="icon" title="Close (Esc)" onClick={props.onClose}>
                ✖
              </button>
            )}
          </div>
        )}
        {props.children}
      </Surface>
    </div>,
    document.body,
  );
}

// ── Prompts ─────────────────────────────────────────────────────────────────────────────

export type PromptButton = {
  key: string;
  label: string;
  /** The recommended answer: a white button. */
  white?: boolean;
  hover?: string;
  /** Why it can't be picked now (greyed, shown on hover). */
  off?: string | null;
};

type Prompt = { title: string; body: ReactNode; buttons: PromptButton[]; esc: string; done: (key: string) => void; n: number };
let prompts: Prompt[] = [];
let promptN = 0;
const promptSubs = new Set<() => void>();
const tellPrompts = () => promptSubs.forEach((f) => f());

/** Ask the user to pick one of a few answers; resolves with the picked button's key. Esc
 *  answers `esc` (the "cancel" or "keep editing" one). */
export function ask(p: { title: string; body: ReactNode; buttons: PromptButton[]; esc: string }): Promise<string> {
  return new Promise((done) => {
    prompts = [...prompts, { ...p, done, n: ++promptN }];
    tellPrompts();
  });
}

export function PromptHost() {
  const [, bump] = useState(0);
  useEffect(() => {
    const f = () => bump((n) => n + 1);
    promptSubs.add(f);
    return () => {
      promptSubs.delete(f);
    };
  }, []);
  return (
    <>
      {prompts.map((p) => {
        const answer = (key: string) => {
          prompts = prompts.filter((x) => x !== p);
          tellPrompts();
          p.done(key);
        };
        return (
          <Modal key={p.n} title={p.title} width={540} onClose={() => answer(p.esc)}>
            <div className="prompt-body">{p.body}</div>
            <div className="prompt-buttons">
              {p.buttons.map((b) => (
                <button
                  key={b.key}
                  className={b.white ? "white" : ""}
                  disabled={!!b.off}
                  title={b.off ?? b.hover}
                  onClick={() => answer(b.key)}
                >
                  {b.label}
                </button>
              ))}
            </div>
          </Modal>
        );
      })}
    </>
  );
}

// ── Busy ────────────────────────────────────────────────────────────────────────────────

/** While forge reads or saves: the window's content dims at once, with what's happening
 *  ("Loading…") in the middle; no clicks or typing under it. */
export function Cover({ text }: { text: string | null }) {
  if (!text) return null;
  return (
    <div className="cover">
      <div className="cover-text">{text}</div>
    </div>
  );
}
