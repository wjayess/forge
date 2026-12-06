// What lies over what, for two of forge's rules:
//
// - Esc closes one thing at a time, topmost first (`useEsc`).
// - Tab moves between the typing boxes of the topmost window only, wrapping (`startKeys`).

import { useEffect, useRef } from "react";
import { call, copyText, pastedText, send } from "../bridge";
import { notify } from "./toasts";

// ── Esc ─────────────────────────────────────────────────────────────────────────────────

const escStack: { fn: () => void }[] = [];

/** While mounted (and `active`), Esc calls `fn` if nothing opened later takes it first. */
export function useEsc(fn: () => void, active = true) {
  const ref = useRef(fn);
  ref.current = fn;
  useEffect(() => {
    if (!active) return;
    const entry = { fn: () => ref.current() };
    escStack.push(entry);
    return () => {
      const i = escStack.indexOf(entry);
      if (i >= 0) escStack.splice(i, 1);
    };
  }, [active]);
}

function typingBox(el: Element | null): el is HTMLInputElement | HTMLTextAreaElement {
  return el instanceof HTMLTextAreaElement || (el instanceof HTMLInputElement && el.type !== "checkbox" && el.type !== "range");
}

/** Put on every typing box: no autocorrect, spell check, capitals or suggestions (what's typed
 *  goes into a database as typed). */
export const PLAIN = { spellCheck: false, autoCorrect: "off", autoCapitalize: "off", autoComplete: "off" } as const;

// ── Who gets the keyboard ───────────────────────────────────────────────────────────────

// The page while a window or a menu is open or a box is typed in, the world otherwise. forge
// is told when that changes, and again after every click here that doesn't want it (a click
// on the page takes the keyboard from the world).
let windowsOpen = 0;
let menusOpen = 0;
let keysTold: boolean | null = null;
const wantsKeys = () => windowsOpen > 0 || menusOpen > 0 || typingBox(document.activeElement);
function tellKeys(again = false) {
  const want = wantsKeys();
  if (!again && want === keysTold) return;
  keysTold = want;
  send({ t: "keys", want });
}

/** While mounted, the page has the keyboard without being modal for the world: a menu
 *  opened from the bar (so Esc closes it, and the world's keys don't act under it). */
export function useKeys(active = true) {
  useEffect(() => {
    if (!active) return;
    menusOpen += 1;
    tellKeys();
    return () => {
      menusOpen -= 1;
      tellKeys();
    };
  }, [active]);
}

/** A window or modal opened (+1) or closed (−1). */
export function countWindow(by: 1 | -1) {
  windowsOpen += by;
  send({ t: "modal", open: windowsOpen > 0 });
  tellKeys();
}

// ── Undo ────────────────────────────────────────────────────────────────────────────────

let undoFirst: (() => void) | null = null;

/** While `fn` is set, Ctrl/⌘+Z calls it instead of undoing forge's last change: an editor
 *  with unsaved changes reverts those first (and Redo waits for them). */
export function useUndoFirst(fn: (() => void) | null) {
  const ref = useRef(fn);
  ref.current = fn;
  const on = fn !== null;
  useEffect(() => {
    if (!on) return;
    const mine = () => ref.current?.();
    undoFirst = mine;
    return () => {
      if (undoFirst === mine) undoFirst = null;
    };
  }, [on]);
}

/** Ctrl/⌘+Z outside a typing box: forge's Undo (Shift: Redo), as the bar's Undo. Not while a
 *  prompt or wizard is up. */
function undoKey(redo: boolean) {
  if (document.querySelector(".modal-layer")) return;
  if (undoFirst) return redo ? notify("Redo: save or revert the unsaved changes first.") : undoFirst();
  call(redo ? "edit.redo" : "edit.undo").catch((e) => notify((e as Error).message));
}

/** Type `text` over the box's selection, as the keyboard would (the box's own undo and the
 *  editor both see it). */
function typeInto(box: HTMLInputElement | HTMLTextAreaElement, text: string) {
  box.focus();
  if (document.execCommand(text === "" ? "delete" : "insertText", false, text)) return;
  box.setRangeText(text, box.selectionStart ?? 0, box.selectionEnd ?? 0, "end");
  box.dispatchEvent(new Event("input", { bubbles: true }));
}

/** Esc, Tab, copy / paste / undo keys and the keyboard's owner, for the whole page. */
export function startKeys() {
  // The web view's own right-click menu (Reload, AutoFill…) is off, except while the UI is
  // being worked on (`npm run dev`), where it has Inspect Element.
  document.addEventListener("contextmenu", (e) => {
    if (!import.meta.env.DEV) e.preventDefault();
  });
  document.addEventListener("dragstart", (e) => e.preventDefault());
  document.addEventListener("focusin", (e) => {
    const t = e.target as Element;
    if (typingBox(t)) for (const [k, v] of Object.entries(PLAIN)) t.setAttribute(k.toLowerCase(), String(v));
    tellKeys();
  });
  document.addEventListener("focusout", () => setTimeout(tellKeys, 0));
  document.addEventListener("pointerup", () => setTimeout(() => !wantsKeys() && tellKeys(true), 0), true);

  document.addEventListener(
    "keydown",
    (e) => {
      const a = document.activeElement;
      const box = typingBox(a) ? a : null;
      if ((e.metaKey || e.ctrlKey) && !e.altKey) {
        // The web view has no Edit menu to do these, so they are done here (the same on
        // Windows, with Ctrl).
        const k = e.key.toLowerCase();
        if (k === "z" || k === "y") {
          e.preventDefault();
          const redo = k === "y" || e.shiftKey;
          if (box) document.execCommand(redo ? "redo" : "undo");
          else undoKey(redo);
        } else if (box && k === "a") {
          e.preventDefault();
          box.select();
        } else if (box && (k === "c" || k === "x")) {
          e.preventDefault();
          const picked = box.value.slice(box.selectionStart ?? 0, box.selectionEnd ?? 0);
          if (picked) {
            copyText(picked);
            if (k === "x") typeInto(box, "");
          }
        } else if (box && k === "v") {
          e.preventDefault();
          void pastedText().then((t) => {
            // One line into a one-line box.
            const text = box instanceof HTMLInputElement ? t.replace(/[\r\n]+/g, " ").trim() : t;
            if (text && document.activeElement === box) typeInto(box, text);
          });
        }
        return;
      }
      // While the page has the keyboard, a key it doesn't use stops here: the web view would
      // pass it on to the world, which then sees it go down but never come up.
      const used = a instanceof HTMLInputElement || a instanceof HTMLTextAreaElement || a instanceof HTMLSelectElement;
      if (!used && wantsKeys()) e.preventDefault();
      if (e.key === "Escape") {
        e.preventDefault();
        // A focused text box lets go first.
        if (box) box.blur();
        else escStack[escStack.length - 1]?.fn();
      } else if (e.key === "Tab") {
        // From the focused typing box to the next in the same window, wrapping; never to a
        // button, never to another window.
        e.preventDefault();
        const layers = document.querySelectorAll<HTMLElement>("[data-layer]");
        const top = layers[layers.length - 1];
        if (!top) return;
        const boxes = [...top.querySelectorAll<HTMLElement>("input, textarea")].filter(
          (b) => typingBox(b) && !(b as HTMLInputElement).disabled && b.offsetParent !== null,
        );
        if (boxes.length === 0) return;
        const at = boxes.indexOf(document.activeElement as HTMLElement);
        const next = at < 0 ? 0 : (at + (e.shiftKey ? -1 : 1) + boxes.length) % boxes.length;
        boxes[next].focus();
        (boxes[next] as HTMLInputElement).select?.();
      }
    },
    true,
  );
}
