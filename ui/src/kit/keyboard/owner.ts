// Who gets the keyboard: the page while a window or a menu is open or a box is typed in, the
// world otherwise. forge is told when that changes, and again after every click here that
// doesn't want it (a click on the page takes the keyboard from the world).

import { useEffect } from "react";
import { send } from "../../bridge";
import { typingBox } from "./page";

class KeyOwner {
  private windows = 0;
  private menus = 0;
  /** What forge was last told. */
  private told: boolean | null = null;

  /** Whether the page wants the keyboard now. */
  wants(): boolean {
    return this.windows > 0 || this.menus > 0 || typingBox(document.activeElement);
  }

  /** Tells forge when it changed (`again`: even when it didn't). */
  tell(again = false) {
    const want = this.wants();
    if (!again && want === this.told) return;
    this.told = want;
    send({ t: "keys", want });
  }

  /** A menu opened from the bar opened (+1) or closed (−1). */
  menu(by: 1 | -1) {
    this.menus += by;
    this.tell();
  }

  /** A window or popup opened (+1) or closed (−1): the world gets no clicks under one. */
  window(by: 1 | -1) {
    this.windows += by;
    send({ t: "modal", open: this.windows > 0 });
    this.tell();
  }
}

export const keyOwner = new KeyOwner();

/** While mounted, the page has the keyboard without being modal for the world: a menu
 *  opened from the bar (so Esc closes it, and the world's keys don't act under it). */
export function useKeys(active = true) {
  useEffect(() => {
    if (!active) return;
    keyOwner.menu(1);
    return () => keyOwner.menu(-1);
  }, [active]);
}

/** While mounted, a window or popup is open: modal for the world. */
export function useWorldModal() {
  useEffect(() => {
    keyOwner.window(1);
    return () => keyOwner.window(-1);
  }, []);
}
