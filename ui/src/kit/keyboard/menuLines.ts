// Lists picked from with the keyboard: a menu (any popover with lines) or a list marked
// `data-keylist` (Find spawn). ↓ / ↑ from its search, or with nothing typed in, light a line
// (`hot`; past the last or first it goes round: wrap.ts); Enter or Space takes it; typing
// goes back to the search. A `pinned` line (an id
// box's "✚ New …", above its matches) is reached with the arrows, never by Enter in the search
// or the first ↓ while a match is there.

import { typeInto, TypingBox } from "./page";
import { lineAfter } from "./wrap";

class MenuLines {
  /** The search the lit line was reached from: typing goes back into it. */
  private searchedFrom: HTMLInputElement | null = null;

  /** The list the keys go to: the topmost menu, else the last list marked `data-keylist`. */
  private list(): HTMLElement | null {
    const pops = document.querySelectorAll<HTMLElement>(".popover");
    if (pops.length) return pops[pops.length - 1];
    const lists = document.querySelectorAll<HTMLElement>("[data-keylist]");
    return lists.length ? lists[lists.length - 1] : null;
  }

  /** Its lines that can be taken, as shown. */
  private lines(list: HTMLElement): HTMLElement[] {
    return [...list.querySelectorAll<HTMLElement>(".menu-item:not(.off)")].filter((e) => e.offsetParent !== null);
  }

  /** Where a list starts: its first line that isn't pinned (the first line when all are). */
  private first(all: HTMLElement[]): number {
    return Math.max(0, all.findIndex((e) => !e.classList.contains("pinned")));
  }

  /** No line is lit any more. */
  cool() {
    document.querySelectorAll(".menu-item.hot").forEach((e) => e.classList.remove("hot"));
  }

  private light(line: HTMLElement, from: HTMLInputElement | null) {
    if (from) {
      this.searchedFrom = from;
      from.blur();
    }
    this.cool();
    line.classList.add("hot");
    line.scrollIntoView({ block: "nearest" });
  }

  /** A key went down with no Alt, Ctrl or ⌘: `box` = the typing box in focus, `search` = it
   *  when it is a search box. Returns whether the key was the list's. */
  key(e: KeyboardEvent, box: TypingBox | null, search: HTMLInputElement | null): boolean {
    const list = this.list();
    if (!list || (box && !search)) return false;
    const all = this.lines(list);
    const hot = list.querySelector<HTMLElement>(".menu-item.hot");
    if (e.key === "ArrowUp" || e.key === "ArrowDown") {
      const down = e.key === "ArrowDown";
      if (all.length) {
        // From the lit line; with none lit, from the current choice when it's shown
        // (`.on`: the line after or before it), else the first or last line.
        const on = list.querySelector<HTMLElement>(".menu-item.on");
        const from = hot && !search ? all.indexOf(hot) : on ? all.indexOf(on) : -1;
        const next = from < 0 ? (down ? this.first(all) : all.length - 1) : lineAfter(all.length, from, down);
        this.light(all[next], search);
      }
      // An open menu keeps ↑ / ↓ to itself even when it has no lines.
      if (!all.length && !list.classList.contains("popover")) return false;
      e.preventDefault();
      return true;
    }
    if ((e.key === "Enter" || e.key === " ") && hot && !box) {
      // Enter or Space takes the lit line.
      e.preventDefault();
      hot.click();
      return true;
    }
    if (e.key === "Enter" && search && all.length && !e.isComposing) {
      // Enter in the search goes to the first line, wherever the current choice is (and
      // nothing else hears it).
      e.preventDefault();
      e.stopPropagation();
      this.light(all[this.first(all)], search);
      return true;
    }
    if (hot && !box && (e.key.length === 1 || e.key === "Backspace") && this.searchedFrom?.isConnected) {
      // Back into the search, the key typed there.
      this.cool();
      this.searchedFrom.focus();
      if (e.key === "Backspace") {
        e.preventDefault();
        typeInto(this.searchedFrom, "");
      }
      return true;
    }
    return false;
  }
}

export const menuLines = new MenuLines();
