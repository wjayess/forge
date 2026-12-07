// Something only one thing at a time answers: a key (Ctrl/⌘+S is the open editor's Save,
// Delete the list box picked in last), the open window's "may I leave?". Whoever took it
// last has it, until it lets go.

import { useEffect, useRef } from "react";

export class Claim<T> {
  private holder: T | null = null;

  /** `holder` has it from now; returns the letting go (which does nothing once another has
   *  taken it). */
  take(holder: T): () => void {
    this.holder = holder;
    return () => {
      if (this.holder === holder) this.holder = null;
    };
  }

  /** Who has it now. */
  get now(): T | null {
    return this.holder;
  }

  /** Nobody has it any more. */
  drop() {
    this.holder = null;
  }
}

/** While mounted and `fn` is given, `fn` (the latest one given) has `claim`. */
export function useClaim<A extends unknown[], R>(claim: Claim<(...args: A) => R>, fn: ((...args: A) => R) | null) {
  const ref = useRef(fn);
  ref.current = fn;
  const on = fn !== null;
  useEffect(() => {
    if (!on) return;
    return claim.take((...args: A) => ref.current!(...args));
  }, [on, claim]);
}
