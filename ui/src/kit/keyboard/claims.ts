// The keys one thing at a time answers, and who has each now (kit/claim.ts): the open
// editor's Save and its halves, the list box picked in last, a dropdown with the focus.

import { useEffect, useRef } from "react";
import { Claim, useClaim } from "../claim";

/** ↑ / ↓ outside a typing box: `down`, Shift held, Ctrl/⌘ held. */
export type Arrow = (down: boolean, shift: boolean, add: boolean) => void;

/** An editor window's keys: ↑ / ↓, ← / →, Tab and Delete / ⌫ go to the half in focus (its
 *  record list, or its contents). While one is set, it decides alone (prompts and wizards
 *  keep the page's own Tab). */
export type FocusKeys = {
  arrow: Arrow;
  del: () => void;
  /** ← (`left`) or → outside a typing box. */
  side: (left: boolean) => void;
  tab: (back: boolean) => void;
  /** Ctrl/⌘+F: into the search of the half in focus. */
  find: () => void;
};

export const claims = {
  /** Ctrl/⌘+Z before forge's own Undo: an editor's unsaved changes are reverted first. */
  undoFirst: new Claim<() => void>(),
  /** Ctrl/⌘+S: the open editor's Save, while it can be clicked. */
  save: new Claim<() => void>(),
  /** Delete / ⌫ outside a typing box: the picked rows of the list box picked in last. */
  deleteRows: new Claim<() => void>(),
  /** ↑ / ↓: the list box picked in last (its rows) … */
  rows: new Claim<Arrow>(),
  /** … else the open window's record list. */
  records: new Claim<Arrow>(),
  /** The open editor's halves. */
  halves: new Claim<FocusKeys>(),
};

/** While `fn` is set, Ctrl/⌘+Z calls it instead of undoing forge's last change: an editor
 *  with unsaved changes reverts those first (and Redo waits for them). */
export const useUndoFirst = (fn: (() => void) | null) => useClaim(claims.undoFirst, fn);

/** Ctrl/⌘+S saves, while `fn` is given (the editor has changes Save can take). */
export const useSaveKey = (fn: (() => void) | null) => useClaim(claims.save, fn);

/** A list box with picked rows takes Delete / ⌫; returns the letting go. */
export const claimDelete = (fn: () => void) => claims.deleteRows.take(fn);

/** A list box with picked rows (`rows`) or a window's record list (`records`) takes ↑ / ↓;
 *  returns the letting go. */
export const claimArrows = (which: "rows" | "records", fn: Arrow) => claims[which].take(fn);

/** The record list's ↑ / ↓ (for an editor whose list has the focus). */
export const recordArrows = (): Arrow | null => claims.records.now;

/** While mounted, the editor's focus decides where ↑ / ↓, ← / →, Tab and Delete / ⌫ go. */
export function useFocusKeys(keys: FocusKeys) {
  const ref = useRef(keys);
  ref.current = keys;
  useEffect(
    () =>
      claims.halves.take({
        arrow: (d, s, a) => ref.current.arrow(d, s, a),
        del: () => ref.current.del(),
        side: (l) => ref.current.side(l),
        tab: (b) => ref.current.tab(b),
        find: () => ref.current.find(),
      }),
    [],
  );
}

/** A list box's own keys, found by its element (an editor's contents pick the box). */
export const boxKeys = new WeakMap<Element, { arrow: Arrow; remove: () => void }>();

/** A closed dropdown's own ↑ / ↓ (the option before / after), found by its button. */
export const choiceKeys = new WeakMap<Element, (down: boolean) => void>();
