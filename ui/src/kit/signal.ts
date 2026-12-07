// Something that changes and that others follow: a list of toasts, the open window, a topic
// forge keeps current. Whoever changes it calls `tell()`; a component follows it with
// `useSignal(signal)` and is drawn again each time.

import { useEffect, useState } from "react";

export class Signal {
  private readonly watchers = new Set<() => void>();

  /** Calls `fn` at every `tell()`; returns the letting go. */
  watch(fn: () => void): () => void {
    this.watchers.add(fn);
    return () => void this.watchers.delete(fn);
  }

  /** It changed. */
  tell() {
    for (const w of [...this.watchers]) w();
  }

  /** Whether anything follows it. */
  get watched(): boolean {
    return this.watchers.size > 0;
  }
}

/** Draws the component again whenever `signal` tells. */
export function useSignal(signal: Signal) {
  const [, bump] = useState(0);
  useEffect(() => signal.watch(() => bump((n) => n + 1)), [signal]);
}
