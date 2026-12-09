// ↑ / ↓ through a list's lines, wherever the list is (a menu, a record list, a list box's
// rows, the Changes window, a closed dropdown): past either end the light goes round to the
// other. A key being held stops at the end instead, so holding ↓ reaches the bottom and
// stays there.

/** Whether the key now down is a repeat of one being held (the keyboard notes every key). */
let held = false;

/** Every key that goes down, before anything acts on it. */
export function noteKey(e: KeyboardEvent) {
  held = e.repeat;
}

/** The line after (`down`) or before line `from` of `n` lines: round to the other end past
 *  the last or first, unless the key is held. */
export function lineAfter(n: number, from: number, down: boolean): number {
  const next = from + (down ? 1 : -1);
  if (next >= 0 && next < n) return next;
  return held ? from : down ? 0 : n - 1;
}
