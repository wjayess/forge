// Where each editor was when it closed, so it opens there again: on the same record, tab,
// open "Other"s and scroll (until forge closes). The record is kept whole with what was read
// beside it, so when nothing has changed since (the same history) it shows at once, with
// nothing to read. Another record (picked, ✏, ⏴ ⏵, new) always starts on the first tab at
// the top.

import { RefObject, useEffect, useRef } from "react";
import type { Loaded } from "./spec";

export type Kept = {
  id: number | null;
  loaded: Loaded<any> | null;
  side: Record<string, any>;
  /** The patch row picked. */
  at: number;
  /** forge's history count when it closed. */
  history: number;
  tab: string;
  others: string[];
  scroll: number;
};

const kept = new Map<string, Kept>();

/** How an editor opens. */
export type Opening = {
  /** The record it opens on: the one ✏ named, else the one it had when it closed; null = none. */
  first: number | null;
  /** That record as it was read, when nothing has changed since: shown at once. */
  reuse: Kept | null;
  /** The tab, open "Other"s and scroll to go back to, when it opens on the record it had. */
  back: Kept | null;
};

/** How the editor `key` opens: `open` = the record ✏ named; `fresh` = on its first tab at the
 *  top even when that is the record it had; `history` = forge's history count now. */
export function opening(key: string, open: number | undefined, fresh: boolean | undefined, history: number): Opening {
  const keep = kept.get(key);
  const first = open ?? keep?.id ?? null;
  return {
    first,
    reuse: keep?.loaded && keep.loaded.id === first && keep.history === history ? keep : null,
    back: keep && first === keep.id && !fresh ? keep : null,
  };
}

/** Remembers `now` (and where the contents are scrolled to) when the editor closes. Closing
 *  asked about unsaved changes, so what is loaded is what is saved. */
export function useKeep(key: string, now: Omit<Kept, "scroll">, scroll: RefObject<number>) {
  const latest = useRef(now);
  latest.current = now;
  useEffect(
    () => () => {
      kept.set(key, { ...latest.current, scroll: scroll.current ?? 0 });
    },
    [], // eslint-disable-line react-hooks/exhaustive-deps
  );
}
