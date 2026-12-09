// Every key that goes down on the page, in one place: `Keyboard` tries its rules in order,
// and the first whose key it is takes it. Each rule is a small method below; what a rule
// needs to know (who has Save, which list box is in focus, the Esc stack) is in the files
// beside this one.

import { call, copyText, pastedText } from "../../bridge";
import { notify } from "../toasts";
import { choiceKeys, claims } from "./claims";
import { escStack } from "./esc";
import { focusedBox } from "./focusedBox";
import { menuLines } from "./menuLines";
import { noteKey } from "./wrap";
import { keyOwner } from "./owner";
import { modalOpen, PLAIN, popoverOpen, topLayer, typeInto, typingBox, TypingBox } from "./page";

/** One key going down. */
class Press {
  /** What had the focus when it went down. */
  readonly was = document.activeElement;
  /** The typing box in focus (`readBox`). */
  box: TypingBox | null = null;
  /** That box, when it is a search box. */
  search: HTMLInputElement | null = null;

  constructor(readonly e: KeyboardEvent) {}

  get key() {
    return this.e.key;
  }
  /** No Alt, Ctrl or ⌘ held. */
  get plain() {
    return !this.e.altKey && !this.e.metaKey && !this.e.ctrlKey;
  }
  /** Ctrl or ⌘ held. */
  get command() {
    return this.e.metaKey || this.e.ctrlKey;
  }
  get upDown() {
    return this.key === "ArrowUp" || this.key === "ArrowDown";
  }
  get down() {
    return this.key === "ArrowDown";
  }

  /** Which typing box has the focus now. */
  readBox() {
    const a = document.activeElement;
    this.box = typingBox(a) ? a : null;
    this.search = this.box instanceof HTMLInputElement && this.box.classList.contains("search-input") ? this.box : null;
  }

  /** The key is taken: the web view does nothing of its own with it. */
  take() {
    this.e.preventDefault();
  }
}

type Rule = (p: Press) => boolean;

class Keyboard {
  /** Esc, Tab, copy / paste / undo keys and the keyboard's owner, for the whole page. */
  start() {
    // The web view's own right-click menu (Reload, AutoFill…) is off, except while the UI is
    // being worked on (`npm run dev`), where it has Inspect Element.
    document.addEventListener("contextmenu", (e) => {
      if (!import.meta.env.DEV) e.preventDefault();
    });
    document.addEventListener("dragstart", (e) => e.preventDefault());
    document.addEventListener("pointerdown", (e) => focusedBox.follow(e.target), true);
    document.addEventListener("focusin", (e) => {
      const t = e.target as Element;
      focusedBox.follow(t);
      if (t instanceof HTMLInputElement && t.classList.contains("search-input")) menuLines.cool();
      if (typingBox(t)) for (const [k, v] of Object.entries(PLAIN)) t.setAttribute(k.toLowerCase(), String(v));
      keyOwner.tell();
    });
    document.addEventListener("focusout", () => setTimeout(() => keyOwner.tell(), 0));
    document.addEventListener("pointerup", () => setTimeout(() => !keyOwner.wants() && keyOwner.tell(true), 0), true);
    document.addEventListener("keydown", this.keyDown, true);
  }

  private readonly keyDown = (e: KeyboardEvent) => {
    noteKey(e);
    const p = new Press(e);
    if (this.stepDropdown(p)) return;
    this.leaveListField(p);
    p.readBox();
    if (this.rules.some((rule) => rule(p))) return;
    this.keepFromWorld(p);
    this.escOrTab(p);
  };

  /** A dropdown with the focus and its list closed: ↑ / ↓ pick the option before / after. */
  private stepDropdown(p: Press): boolean {
    const step = p.was && p.upDown && p.plain && !p.e.shiftKey && !popoverOpen() ? choiceKeys.get(p.was) : undefined;
    if (!step) return false;
    p.take();
    step(p.down);
    return true;
  }

  /** ↑ / ↓ typing in a list box's field: done with the box (as Enter); the pick then moves. */
  private leaveListField(p: Press) {
    const a = p.was;
    if (p.upDown && p.plain && !p.e.shiftKey && a instanceof HTMLInputElement && typingBox(a) && !a.classList.contains("search-input") && a.closest(".listbox") && !popoverOpen()) {
      a.blur();
    }
  }

  /** A menu or a list picked from with the keyboard. */
  private readonly menuKeys: Rule = (p) => p.plain && menuLines.key(p.e, p.box, p.search);

  /** Tab with a dropdown's or id box's list open: it closes (the focus back on its button)
   *  and Tab goes on from there, to the next field. Any other menu keeps Tab to itself. */
  private readonly tabFromOpenList: Rule = (p) => {
    if (p.key !== "Tab" || !popoverOpen() || !p.plain) return false;
    p.take();
    if (!document.querySelector("button.choice.open")) return true;
    escStack.press();
    const back = p.e.shiftKey;
    setTimeout(() => {
      const halves = claims.halves.now;
      if (halves && !modalOpen()) halves.tab(back);
      else this.tabInTopWindow(back);
    }, 20);
    return true;
  };

  /** ← / → outside a typing box: the open editor's other half. */
  private readonly halfSide: Rule = (p) => {
    const halves = claims.halves.now;
    if (!halves || p.box || modalOpen() || !p.plain || (p.key !== "ArrowLeft" && p.key !== "ArrowRight") || popoverOpen()) return false;
    p.take();
    halves.side(p.key === "ArrowLeft");
    return true;
  };

  /** Tab in an editor: through the half in focus. */
  private readonly halfTab: Rule = (p) => {
    const halves = claims.halves.now;
    if (!halves || modalOpen() || p.key !== "Tab" || !p.plain || popoverOpen()) return false;
    p.take();
    halves.tab(p.e.shiftKey);
    return true;
  };

  /** ↑ / ↓ (Shift, Ctrl/⌘ too) step through a list: not while typing, nor while a prompt,
   *  menu or dropdown is up. An editor's half in focus decides; else the list box picked in
   *  last, else the window's record list. */
  private readonly listArrows: Rule = (p) => {
    if (!p.upDown || p.box || p.e.altKey || modalOpen() || popoverOpen()) return false;
    const arrow = claims.halves.now?.arrow ?? claims.rows.now ?? claims.records.now;
    if (!arrow) return false;
    p.take();
    arrow(p.down, p.e.shiftKey, p.command);
    return true;
  };

  /** Ctrl/⌘ with a letter. The web view has no Edit menu to do these, so they are done here
   *  (the same on Windows, with Ctrl). */
  private readonly commandKeys: Rule = (p) => {
    if (!p.command || p.e.altKey) return false;
    const k = p.key.toLowerCase();
    const box = p.box;
    if (k === "f" && !p.e.shiftKey && (topLayer() || claims.halves.now)) this.find(p);
    else if (k === "s") this.save(p);
    else if (k === "z" || k === "y") {
      p.take();
      const redo = k === "y" || p.e.shiftKey;
      if (box) document.execCommand(redo ? "redo" : "undo");
      else this.undo(redo);
    } else if (box && k === "a") {
      p.take();
      box.select();
    } else if (box && (k === "c" || k === "x")) {
      p.take();
      const picked = box.value.slice(box.selectionStart ?? 0, box.selectionEnd ?? 0);
      if (picked) {
        copyText(picked);
        if (k === "x") typeInto(box, "");
      }
    } else if (box && k === "v") {
      p.take();
      void pastedText().then((t) => {
        // One line into a one-line box.
        const text = box instanceof HTMLInputElement ? t.replace(/[\r\n]+/g, " ").trim() : t;
        if (text && document.activeElement === box) typeInto(box, text);
      });
    }
    return true;
  };

  /** Ctrl/⌘+F, into a search: an editor's half in focus, else the topmost window's first
   *  one (with no window open it stays forge's Find spawn). */
  private find(p: Press) {
    p.take();
    if (popoverOpen()) return;
    const halves = claims.halves.now;
    if (halves && !modalOpen()) return halves.find();
    const search = topLayer()?.querySelector<HTMLInputElement>("input.search-input");
    search?.focus();
    search?.select();
  }

  /** Ctrl/⌘+S: never the web view's own "save page". Not while a prompt or wizard is up. A
   *  box being typed in is left first, so what follows from leaving it is saved too. */
  private save(p: Press) {
    p.take();
    if (modalOpen() || !claims.save.now) return;
    p.box?.blur();
    setTimeout(() => claims.save.now?.(), 30);
  }

  /** Ctrl/⌘+Z outside a typing box: forge's Undo (Shift: Redo), as the bar's Undo. Not while
   *  a prompt or wizard is up. */
  private undo(redo: boolean) {
    if (modalOpen()) return;
    const first = claims.undoFirst.now;
    if (first) return redo ? notify("Redo: save or revert the unsaved changes first.") : first();
    call(redo ? "edit.redo" : "edit.undo").catch((e) => notify((e as Error).message));
  }

  /** Delete / ⌫ outside a typing box: the open editor's half in focus, else the picked rows
   *  of the list box picked in last. */
  private readonly deleteKey: Rule = (p) => {
    const halves = claims.halves.now;
    const rows = claims.deleteRows.now;
    if ((p.key !== "Delete" && p.key !== "Backspace") || p.box || !(halves || rows) || modalOpen()) return false;
    p.take();
    if (halves) halves.del();
    else rows?.();
    return true;
  };

  /** Enter or Space in a popup presses its Submit (while it can be clicked). Not from a typing
   *  box (Enter leaves it first), a dropdown or id box (they open) or a menu; Space not from
   *  any button or check box either (it presses or ticks that one). */
  private readonly submitKey: Rule = (p) => {
    const space = p.key === " ";
    if ((p.key !== "Enter" && !space) || !p.plain || p.e.isComposing || p.box || popoverOpen()) return false;
    const modals = document.querySelectorAll<HTMLElement>(".modal-layer");
    const top = modals[modals.length - 1];
    const a = p.was;
    const opens = a instanceof HTMLButtonElement && a.classList.contains("choice");
    const own = space && (a instanceof HTMLButtonElement || a instanceof HTMLInputElement);
    if (!top || opens || own) return false;
    p.take();
    const submit = top.querySelector<HTMLButtonElement>("[data-submit]");
    if (submit && !submit.disabled) submit.click();
    return true;
  };

  /** The rules, in the order they are tried. */
  private readonly rules: Rule[] = [this.menuKeys, this.tabFromOpenList, this.halfSide, this.halfTab, this.listArrows, this.commandKeys, this.deleteKey, this.submitKey];

  /** While the page has the keyboard, a key it doesn't use stops here: the web view would
   *  pass it on to the world, which then sees it go down but never come up. */
  private keepFromWorld(p: Press) {
    const a = p.was;
    const used =
      a instanceof HTMLInputElement ||
      a instanceof HTMLTextAreaElement ||
      a instanceof HTMLSelectElement ||
      // A dropdown or id box reached with Tab opens with Enter or Space.
      (a instanceof HTMLButtonElement && (p.key === "Enter" || p.key === " "));
    if (!used && keyOwner.wants()) p.take();
  }

  /** Esc: a focused typing box lets go first, else the topmost thing closes. Tab: from the
   *  focused box to the next in the same window. */
  private escOrTab(p: Press) {
    if (p.key === "Escape") {
      p.take();
      if (p.box) p.box.blur();
      else escStack.press();
    } else if (p.key === "Tab") {
      p.take();
      this.tabInTopWindow(p.e.shiftKey);
    }
  }

  /** Tab outside an editor's halves: from the focused box (typing box, dropdown or id box) to
   *  the next in the topmost window, wrapping; never to another button or window. */
  private tabInTopWindow(back: boolean) {
    const top = topLayer();
    if (!top) return;
    const boxes = [...top.querySelectorAll<HTMLElement>("input, textarea, button.choice")].filter(
      (b) => (b instanceof HTMLButtonElement || typingBox(b)) && !(b as HTMLInputElement).disabled && b.offsetParent !== null,
    );
    if (boxes.length === 0) return;
    const at = boxes.indexOf(document.activeElement as HTMLElement);
    const next = at < 0 ? (back ? boxes.length - 1 : 0) : (at + (back ? -1 : 1) + boxes.length) % boxes.length;
    boxes[next].focus();
    (boxes[next] as HTMLInputElement).select?.();
  }
}

const keyboard = new Keyboard();

/** Starts listening, once, as the page starts. */
export const startKeys = () => keyboard.start();
