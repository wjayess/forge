// Windows, forge's way: fixed in the middle (never dragged or resized), one at a time, modal
// for the world; a window with unsaved changes asks before it makes way. Small prompts and
// wizards are modals over the window.
//
//   defineWindow("displays", DisplayEditor)       once, in app/windows.ts
//   openWindow("displays", { id: 11 })            from anywhere (asks the open window first)
//   const pick = await ask({ title, body, buttons })   a prompt; resolves with the button's key

import { ComponentType, ReactNode, useEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { Cut, Surface } from "./basics";
import { Claim, useClaim } from "./claim";
import { useEsc, useWorldModal } from "./keyboard";
import { Signal, useSignal } from "./signal";

// ── One window at a time ────────────────────────────────────────────────────────────────

/** The open window's "may I leave?": resolves false when the user keeps editing. */
type Guard = () => Promise<boolean>;

class Windows {
  private readonly registry = new Map<string, ComponentType<any>>();
  /** The open window: which one, what it was opened with, and its number (each opening is
   *  drawn afresh). */
  private current: { key: string; props: object; n: number } | null = null;
  private opened = 0;
  readonly guard = new Claim<Guard>();
  /** Tells when another window is open, or none. */
  readonly changed = new Signal();

  private show(current: Windows["current"]) {
    this.current = current;
    this.guard.drop();
    this.changed.tell();
  }

  /** Whether the open window (if any) lets go. */
  private async mayLeave(): Promise<boolean> {
    const guard = this.current && this.guard.now;
    return !guard || (await guard());
  }

  readonly define = <P extends object>(key: string, component: ComponentType<P & { close: () => void }>) => {
    this.registry.set(key, component);
  };

  /** Open a window. The one that's open makes way first (with unsaved changes it asks, and
   *  this resolves false if the user keeps editing). */
  readonly open = async (key: string, props: object = {}): Promise<boolean> => {
    if (!(await this.mayLeave())) return false;
    this.show({ key, props, n: ++this.opened });
    return true;
  };

  /** Close the open window, through its unsaved-changes question. */
  readonly close = async (): Promise<boolean> => {
    if (!(await this.mayLeave())) return false;
    this.show(null);
    return true;
  };

  /** The open window, drawn. */
  render(): ReactNode {
    const now = this.current;
    const C = now && this.registry.get(now.key);
    if (!now || !C) return null;
    return <C key={now.n} {...now.props} close={() => void this.close()} />;
  }
}

const windows = new Windows();
export const { define: defineWindow, open: openWindow, close: closeWindow } = windows;

/** The open window's "may I leave?" (an editor asks about unsaved changes here). */
export const useLeaveGuard = (fn: Guard) => useClaim(windows.guard, fn);

/** Where the open window is drawn. */
export function WindowHost() {
  useSignal(windows.changed);
  return windows.render();
}

// ── Windows and popups (modal for the world) ────────────────────────────────────────────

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
            <Cut className="strong">{props.title ?? ""}</Cut>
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

// ── Submit ──────────────────────────────────────────────────────────────────────────────

/** Every popup's (prompt, wizard, question) answer to go ahead with: a white button (red with
 *  `danger`: it changes other records too). Enter or Space presses it while it can be clicked,
 *  unless a typing box, a button or a menu has the keyboard (the kit's keys); Esc is the
 *  popup's Cancel. One per popup. */
export function Submit(props: { children: ReactNode; onClick: () => void; disabled?: boolean; title?: string; danger?: boolean; className?: string }) {
  return (
    <button
      data-submit=""
      className={(props.danger ? "danger" : "white") + (props.className ? " " + props.className : "")}
      disabled={props.disabled}
      title={props.title}
      onClick={props.onClick}
    >
      {props.children}
    </button>
  );
}

// ── Prompts ─────────────────────────────────────────────────────────────────────────────

export type PromptButton = {
  key: string;
  label: string;
  /** The recommended answer: the popup's Submit (white; Enter or Space presses it). */
  submit?: boolean;
  hover?: string;
  /** Why it can't be picked now (greyed, shown on hover). */
  off?: string | null;
};

type Prompt = { title: string; body: ReactNode; buttons: PromptButton[]; esc: string; done: (key: string) => void; n: number };

class Prompts {
  private list: Prompt[] = [];
  private asked = 0;
  /** Tells when a prompt is asked or answered. */
  readonly changed = new Signal();

  /** Ask the user to pick one of a few answers; resolves with the picked button's key. Esc
   *  answers `esc` (the "cancel" or "keep editing" one). */
  readonly ask = (p: { title: string; body: ReactNode; buttons: PromptButton[]; esc: string }): Promise<string> =>
    new Promise((done) => {
      this.list = [...this.list, { ...p, done, n: ++this.asked }];
      this.changed.tell();
    });

  private answer(p: Prompt, key: string) {
    this.list = this.list.filter((x) => x !== p);
    this.changed.tell();
    p.done(key);
  }

  /** Every prompt waiting for its answer, drawn (later ones over earlier ones). */
  render(): ReactNode {
    return this.list.map((p) => (
      <Modal key={p.n} title={p.title} width={540} onClose={() => this.answer(p, p.esc)}>
        <div className="prompt-body">{p.body}</div>
        <div className="prompt-buttons">
          {p.buttons.map((b) =>
            b.submit ? (
              <Submit key={b.key} disabled={!!b.off} title={b.off ?? b.hover} onClick={() => this.answer(p, b.key)}>
                {b.label}
              </Submit>
            ) : (
              <button key={b.key} disabled={!!b.off} title={b.off ?? b.hover} onClick={() => this.answer(p, b.key)}>
                {b.label}
              </button>
            ),
          )}
        </div>
      </Modal>
    ));
  }
}

const prompts = new Prompts();
export const { ask } = prompts;

export function PromptHost() {
  useSignal(prompts.changed);
  return <>{prompts.render()}</>;
}

// ── Busy ────────────────────────────────────────────────────────────────────────────────

/** `on`, once it has held for `ms` (off at once). */
export function useLater(on: boolean, ms: number): boolean {
  const [later, setLater] = useState(false);
  useEffect(() => {
    if (!on) return setLater(false);
    const t = setTimeout(() => setLater(true), ms);
    return () => clearTimeout(t);
  }, [on, ms]);
  return on && later;
}

/** A see-through layer over a window's content: nothing under it takes a click while it's up
 *  (a load or a save), and nothing is dimmed. */
export function Hold({ on }: { on: boolean }) {
  return on ? <div className="cover clear" /> : null;
}

/** The window's content dimmed, with what's happening in the middle ("Loading…", "Waiting for
 *  the database…"); nothing under it takes a click. */
export function Cover({ text }: { text: string | null }) {
  if (!text) return null;
  return (
    <div className="cover">
      <div className="cover-text">{text}</div>
    </div>
  );
}
