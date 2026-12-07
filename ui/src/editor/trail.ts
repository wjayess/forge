// Going from one record to another in an editor, and ⏴ Back / Forward ⏵ between records
// opened from each other (✏ inside the editor).

import { useCallback, useState } from "react";
import { closeWindow } from "../kit/windows";
import type { Session } from "./session";

/** How many records ⏴ Back (and Forward ⏵) remember. */
const TRAIL = 5;

export type Trail = ReturnType<typeof useTrail>;

export function useTrail<X>(s: Session<X>) {
  const [trail, setTrail] = useState<{ back: number[]; fwd: number[] }>({ back: [], fwd: [] });

  /** Another record: picked in the list (a fresh trail), opened from this one (✏: it can be
   *  gone back to), or ⏴ Back / Forward ⏵ along the trail. Unsaved changes ask first. */
  const go = useCallback(
    async (id: number, how: "pick" | "open" | "back" | "forward" = "pick") => {
      const from = s.shownId();
      if (id === s.wantedId() && from !== null) return;
      if (!(await s.leave("switch"))) return;
      setTrail((t) => {
        const push = (list: number[]) => (from === null ? list : [...list, from].slice(-TRAIL));
        if (how === "open") return { back: push(t.back), fwd: [] };
        if (how === "back") return { back: t.back.slice(0, -1), fwd: push(t.fwd) };
        if (how === "forward") return { back: push(t.back), fwd: t.fwd.slice(0, -1) };
        return { back: [], fwd: [] };
      });
      void s.load(id);
    },
    [s.leave, s.load], // eslint-disable-line react-hooks/exhaustive-deps
  );
  const pick = useCallback((id: number) => go(id, "pick"), [go]);
  const clear = useCallback(() => setTrail({ back: [], fwd: [] }), []);

  // What a spec's functions reach through `Ctx.open` and `Ctx.leaveTo`.
  s.links.current = {
    pick: (id) => void go(id, "open"),
    // closeWindow asks through the leave guard.
    leaveTo: (then) =>
      void closeWindow().then((closed) => {
        if (closed) then();
      }),
  };

  return { back: trail.back, fwd: trail.fwd, go, pick, clear };
}
