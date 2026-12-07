// Where in a record the editor is: the tab shown, which "Other"s are open, and how far the
// contents are scrolled.

import { useCallback, useEffect, useLayoutEffect, useRef, useState } from "react";
import type { Kept } from "./kept";
import type { EditorSpec, Loaded } from "./spec";

export type Place = ReturnType<typeof usePlace>;

/** `back`: where it was when it closed, when it opens on the record it had. */
export function usePlace<X>(spec: EditorSpec<X>, back: Kept | null) {
  const [tab, setTab] = useState(back?.tab ?? spec.tabs[0].name);
  const [others, setOthers] = useState<Set<string>>(() => new Set(back?.others ?? []));
  /** The scrolling element of the open tab. */
  const body = useRef<HTMLDivElement>(null);
  const scrollNow = useRef(0);
  const scrollBack = useRef(back?.scroll ?? 0);
  const toTop = useRef(false);

  /** Another record: the first tab, every "Other" shut, the top. */
  const reset = useCallback(() => {
    toTop.current = true;
    scrollBack.current = 0;
    setTab(spec.tabs[0].name);
    setOthers(new Set());
  }, [spec]);
  /** A section's "Other", by `<tab>/<section title>`. */
  const toggleOther = useCallback(
    (key: string) =>
      setOthers((o) => {
        const n = new Set(o);
        if (!n.delete(key)) n.add(key);
        return n;
      }),
    [],
  );
  const openOther = useCallback((key: string) => setOthers((o) => new Set(o).add(key)), []);

  // A tab opens at its top.
  useEffect(() => {
    scrollNow.current = body.current?.scrollTop ?? 0;
  }, [tab]);

  return { tab, setTab, others, toggleOther, openOther, body, scrollNow, scrollBack, toTop, reset };
}

/** Another record starts at the top; reopened, the contents scroll back to where they were
 *  once the record is all in (`settling` over). */
export function useScrollBack(place: Place, loaded: Loaded<any> | null, settling: boolean) {
  const { body, scrollNow, scrollBack, toTop } = place;
  useLayoutEffect(() => {
    if (toTop.current && body.current) body.current.scrollTop = 0;
    toTop.current = false;
  }, [loaded]); // eslint-disable-line react-hooks/exhaustive-deps
  useLayoutEffect(() => {
    if (settling || !scrollBack.current || !body.current) return;
    body.current.scrollTop = scrollBack.current;
    scrollNow.current = body.current.scrollTop;
    scrollBack.current = 0;
  }, [settling, loaded]); // eslint-disable-line react-hooks/exhaustive-deps
}
