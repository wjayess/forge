// An editor window's two halves and the keys that follow them: the record list (left) and
// the contents (right). A click or typing in a half gives it the focus, and so do ← / →
// (outside a typing box). Keys follow the focus:
// - the list: ↑ / ↓ step through the records, Tab does nothing, Delete / ⌫ is the header's
//   🗑 Delete;
// - Ctrl/⌘+F goes to the half's search (the list's, or Find a field);
// - the contents: Tab goes through the open tab's boxes and dropdowns (wrapping; Shift+Tab
//   back), ↑ / ↓ move the pick in the list box in focus, Delete / ⌫ removes its picked rows
//   (no list box in focus: nothing).

import { RefObject, useRef, useState } from "react";
import { boxKeys, focusedBox, recordArrows, useFocusKeys } from "../kit/keyboard";

/** `body`: the open tab's scrolling element. `onRecord`: the window opens on a record (✏,
 *  ✚ New, or the one it had when it closed), so the contents have the focus and Ctrl/⌘+F
 *  goes straight to Find a field; with no record yet, the list has it. `del`: Delete / ⌫
 *  while the list has the focus. */
export function useHalves(p: { body: RefObject<HTMLDivElement | null>; onRecord: boolean; del(): void }) {
  const [focus, setFocus] = useState<"list" | "body">(p.onRecord ? "body" : "list");
  const contents = useRef<HTMLDivElement>(null);
  const listHalf = useRef<HTMLDivElement>(null);
  const inContents = (el: Element | null) => !!el && !!contents.current?.contains(el) && boxKeys.has(el);
  const toList = () => {
    setFocus("list");
    focusedBox.set(null);
    const a = document.activeElement;
    if (a instanceof HTMLElement && contents.current?.contains(a)) a.blur();
  };
  /** Where Tab stops in the open tab: typing boxes, id boxes and dropdowns, in order. */
  const stops = () =>
    [...(p.body.current?.querySelectorAll<HTMLElement>("input, textarea, button.choice, button.id-open") ?? [])].filter((el) => {
      if ((el as HTMLInputElement).disabled || el.offsetParent === null) return false;
      if (el instanceof HTMLInputElement) return el.type !== "checkbox" && el.type !== "range" && !el.classList.contains("search-input");
      return true;
    });

  useFocusKeys({
    arrow: (down, shift, add) => {
      if (focus === "list") return recordArrows()?.(down, shift, add);
      const box = focusedBox.get();
      if (inContents(box)) boxKeys.get(box!)!.arrow(down, shift, add);
    },
    del: () => {
      if (focus === "list") return p.del();
      const box = focusedBox.get();
      if (inContents(box)) boxKeys.get(box!)!.remove();
    },
    side: (left) => {
      if (left && focus === "body") toList();
      else if (!left && focus === "list") setFocus("body");
    },
    tab: (back) => {
      // Tab in the list does nothing (Ctrl/⌘+F goes to its search).
      if (focus === "list") return;
      const all = stops();
      if (all.length === 0) return;
      const at = all.indexOf(document.activeElement as HTMLElement);
      const next = at < 0 ? (back ? all.length - 1 : 0) : (at + (back ? -1 : 1) + all.length) % all.length;
      all[next].focus();
      all[next].scrollIntoView({ block: "nearest" });
      (all[next] as HTMLInputElement).select?.();
    },
    // Ctrl/⌘+F: the search of the half in focus (the list's, or Find a field).
    find: () => {
      const half = focus === "list" ? listHalf.current : contents.current?.querySelector(".find");
      const search = half?.querySelector<HTMLInputElement>("input.search-input");
      search?.focus();
      search?.select();
    },
  });

  /** Once the field named `label` is drawn: bring it into view, flash it, and give its first
   *  box the focus (as Tab would: ↑ / ↓ then change a dropdown). */
  const showField = (label: string) => {
    setTimeout(() => {
      const el = [...(p.body.current?.querySelectorAll<HTMLElement>("[data-field]") ?? [])].find((e) => e.dataset.field === label);
      el?.scrollIntoView({ block: "center" });
      el?.classList.add("found");
      setTimeout(() => el?.classList.remove("found"), 1500);
      const stop = stops().find((s) => el?.contains(s));
      if (stop) {
        setFocus("body");
        stop.focus({ preventScroll: true });
        (stop as HTMLInputElement).select?.();
      }
    }, 50);
  };

  return {
    /** Which half has the focus. */
    focus,
    /** Props for the half's element: a click or typing in it gives it the focus. */
    list: { ref: listHalf, onPointerDownCapture: () => setFocus("list"), onFocusCapture: () => setFocus("list") },
    body: { ref: contents, onPointerDownCapture: () => setFocus("body"), onFocusCapture: () => setFocus("body") },
    showField,
  };
}
