// Switching records in one go: a part of an editor that reads something of its own after the
// record arrives (a loot list, a lock, a weapon's damage per second) says so with
// `useReading(true)` while it waits. RecordEditor keeps showing what it had (a still copy of
// it) until every such part of the new record is in, then shows the new one whole.

import { createContext, useContext, useEffect } from "react";

/** RecordEditor's counter of parts still reading (+1 / -1). */
export const Settle = createContext<((delta: number) => void) | null>(null);

/** This part is still reading what it shows. */
export function useReading(reading: boolean) {
  const tell = useContext(Settle);
  useEffect(() => {
    if (!reading || !tell) return;
    tell(1);
    return () => tell(-1);
  }, [reading, tell]);
}
