// The list box in focus: the one last clicked or typed in. Only it has picked rows: one
// losing the focus lets go of them. A click in a menu or a prompt leaves it as it is.

import { Signal } from "../signal";

class FocusedBox {
  private el: Element | null = null;
  private readonly changed = new Signal();

  get(): Element | null {
    return this.el;
  }

  set(el: Element | null) {
    if (el === this.el) return;
    this.el = el;
    this.changed.tell();
  }

  /** Calls `fn` whenever the list box in focus changes; returns the letting go. */
  watch(fn: () => void): () => void {
    return this.changed.watch(fn);
  }

  /** A click or the focus landed on `target`: the list box it is in has the focus now. */
  follow(target: EventTarget | null) {
    if (!(target instanceof Element)) return;
    if (target.closest(".popover")) return;
    const box = target.closest(".listbox");
    const modal = target.closest(".modal-layer");
    // A prompt over the editor (no list box of its own) leaves the focus where it was.
    if (!box && modal && !(this.el && modal.contains(this.el))) return;
    this.set(box);
  }
}

export const focusedBox = new FocusedBox();
