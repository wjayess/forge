// Esc closes one thing at a time, topmost first: every window, popup and menu puts its
// "close me" on the stack while it is open.

import { useEffect, useRef } from "react";

class EscStack {
  private readonly stack: { close: () => void }[] = [];

  /** `close` answers Esc until something opened later does; returns the taking out. */
  push(close: () => void): () => void {
    const entry = { close };
    this.stack.push(entry);
    return () => {
      const i = this.stack.indexOf(entry);
      if (i >= 0) this.stack.splice(i, 1);
    };
  }

  /** Esc: the topmost closes. */
  press() {
    this.stack[this.stack.length - 1]?.close();
  }
}

export const escStack = new EscStack();

/** While mounted (and `active`), Esc calls `fn` if nothing opened later takes it first. */
export function useEsc(fn: () => void, active = true) {
  const ref = useRef(fn);
  ref.current = fn;
  useEffect(() => {
    if (!active) return;
    return escStack.push(() => ref.current());
  }, [active]);
}
