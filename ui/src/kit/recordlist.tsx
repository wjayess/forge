// The record list on the left of an editor (and of any window that picks from many things):
// a search over a virtual list of every record in id order (its id in a column of its own,
// then its name), the open one lit, ↑ / ↓ stepping through them as shown.

import { CSSProperties, ReactNode, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { Cut } from "./basics";
import { SearchBox } from "./boxes";
import { claimArrows } from "./keyboard";

export type ListItem = {
  id: number;
  text: string;
  /** Lowercased text the search looks in. */
  lc: string;
  /** More about it, on hover. */
  more?: string;
  /** Its id as shown, when that isn't `id` (a script: its own id, `id` being its table and
   *  id packed into one number). */
  shown?: string;
  color?: string;
};

const ROW_H = 20;

/** Every record of a kind: a search (an exact id first, then names) over a list that only
 *  draws the rows in view. */
export function RecordList(props: {
  items: ListItem[];
  selected: number | null;
  onPick: (id: number) => void;
  /** What the things are called, for the count ("12,034 displays", "1 display"). */
  noun: string;
  plural: string;
  loading?: boolean;
  /** Shown under the search box, over the count and the rows, while nothing is searched for
   *  (Add spawn's Recent): the search is always the first thing in a list. */
  first?: ReactNode;
  /** An editor's list: ↑ / ↓ open the previous / next one when the key comes up (else they
   *  only light it, and Enter takes it). */
  arrows?: boolean;
  /** The open record has unsaved changes: ↑ / ↓ ask at once instead of waiting. */
  dirty?: boolean;
  /** The other half of the window has the focus: the open record shows dull. */
  dull?: boolean;
}) {
  const [query, setQuery] = useState("");
  const [top, setTop] = useState(0);
  const [height, setHeight] = useState(400);
  const scroller = useRef<HTMLDivElement>(null);
  // Every list is in id order (the id shown; equal ones keep the order given: a script's table).
  const sorted = useMemo(() => {
    const idOf = (it: ListItem) => Number(it.shown ?? it.id);
    return props.items.map((it, k) => [it, k] as const).sort(([a, j], [b, k]) => idOf(a) - idOf(b) || j - k).map(([it]) => it);
  }, [props.items]);
  const shown = useMemo(() => {
    const q = query.trim().toLowerCase();
    if (!q) return sorted;
    // A typed id that exists goes first, so Enter opens it; the rest stay in id order.
    const isId = (it: ListItem) => (it.shown ?? String(it.id)) === q;
    const exact = sorted.filter(isId);
    return exact.concat(sorted.filter((it) => !isId(it) && it.lc.includes(q)));
  }, [sorted, query]);
  useLayoutEffect(() => {
    const el = scroller.current;
    if (!el) return;
    const ro = new ResizeObserver(() => setHeight(el.clientHeight));
    ro.observe(el);
    return () => ro.disconnect();
  }, []);
  const searched = useRef(query);
  useLayoutEffect(() => {
    if (searched.current === query) return;
    searched.current = query;
    if (scroller.current) scroller.current.scrollTop = 0;
    setTop(0);
  }, [query]);
  // The record it opens on is in view (in the middle) once the list is there.
  const shownSelected = useRef(false);
  useLayoutEffect(() => {
    const el = scroller.current;
    if (shownSelected.current || !el || props.items.length === 0) return;
    shownSelected.current = true;
    const i = shown.findIndex((it) => it.id === props.selected);
    if (i < 0) return;
    el.scrollTop = Math.max(0, i * ROW_H - el.clientHeight / 2);
    setTop(el.scrollTop);
  }, [shown, props.items.length, props.selected]);
  // ↑ / ↓: the record before or after the lit one, in the list as shown (searched or not).
  // The highlight moves with every press (held, it runs); an editor's list opens the record
  // when the key comes up (holding ↓ reads one record, not ten a second), or at once with
  // unsaved changes (the question comes first). Elsewhere (Add spawn) Enter takes it.
  const [moving, setMoving] = useState<number | null>(null);
  const waiting = useRef<number | null>(null);
  useEffect(() => {
    if (waiting.current === null) setMoving(null);
  }, [props.selected]);
  const lit = moving ?? props.selected;
  const open = (id: number) => {
    waiting.current = null;
    setMoving(null);
    props.onPick(id);
  };
  const into = (next: number) => {
    const el = scroller.current;
    if (!el) return;
    const y = next * ROW_H;
    if (y < el.scrollTop) el.scrollTop = y;
    else if (y + ROW_H > el.scrollTop + el.clientHeight) el.scrollTop = y + ROW_H - el.clientHeight;
    setTop(el.scrollTop);
  };
  const light = (next: number) => {
    const id = shown[next].id;
    into(next);
    if (props.arrows && props.dirty) {
      if (waiting.current === null && moving === null) open(id);
      return;
    }
    setMoving(id);
    if (props.arrows) waiting.current = id;
  };
  const step = useRef((_down: boolean) => {});
  step.current = (down: boolean) => {
    if (shown.length === 0) return;
    const i = shown.findIndex((it) => it.id === lit);
    const next = i < 0 ? (down ? 0 : shown.length - 1) : Math.max(0, Math.min(shown.length - 1, i + (down ? 1 : -1)));
    if (next !== i) light(next);
  };
  const keys = useRef({ open, moving, arrows: props.arrows });
  keys.current = { open, moving, arrows: props.arrows };
  useEffect(() => claimArrows("records", (down) => step.current(down)), []);
  useEffect(() => {
    const up = (e: KeyboardEvent) => {
      if ((e.key === "ArrowUp" || e.key === "ArrowDown") && waiting.current !== null) keys.current.open(waiting.current);
    };
    const enter = (e: KeyboardEvent) => {
      const k = keys.current;
      // Enter or Space takes the lit line (a list that only lights: Add spawn).
      if ((e.key !== "Enter" && e.key !== " ") || k.arrows || k.moving === null || document.activeElement instanceof HTMLInputElement) return;
      if (document.querySelector(".modal-layer, .popover")) return;
      k.open(k.moving);
    };
    document.addEventListener("keyup", up);
    document.addEventListener("keydown", enter);
    return () => {
      document.removeEventListener("keyup", up);
      document.removeEventListener("keydown", enter);
    };
  }, []);
  const first = Math.max(0, Math.floor(top / ROW_H) - 5);
  const last = Math.min(shown.length, Math.ceil((top + height) / ROW_H) + 5);
  // The ids are a column as wide as the longest of all (searched or not, so it never jumps):
  // every name starts at the same place.
  const idWidth = useMemo(() => props.items.reduce((w, it) => Math.max(w, String(it.shown ?? it.id).length), 1), [props.items]);
  return (
    <div className={"reclist" + (props.dull ? " dull" : "")} style={{ "--rec-id": `${idWidth}ch` } as CSSProperties}>
      <SearchBox
        value={query}
        onChange={setQuery}
        // ↓ leaves the search for the first line, ↑ for the last.
        // ↓ / ↑ go from the open record when it's in the list as shown (the one after or
        // before it), else to the first or last line; Enter always goes to the first.
        onKeyDown={(e) => {
          if (e.altKey || shown.length === 0) return;
          if (e.key === "Enter" && !e.nativeEvent.isComposing) {
            e.preventDefault();
            e.currentTarget.blur();
            if (props.arrows) open(shown[0].id);
            else light(0);
            into(0);
            return;
          }
          if (e.key !== "ArrowDown" && e.key !== "ArrowUp") return;
          e.preventDefault();
          e.currentTarget.blur();
          const down = e.key === "ArrowDown";
          const from = shown.findIndex((it) => it.id === props.selected);
          light(from < 0 ? (down ? 0 : shown.length - 1) : Math.max(0, Math.min(shown.length - 1, from + (down ? 1 : -1))));
        }}
      />
      {!query.trim() && props.first}
      <div className="weak small">
        {props.loading
          ? `Reading the ${props.plural}…`
          : query.trim()
            ? `${shown.length.toLocaleString()} of ${props.items.length.toLocaleString()} ${props.plural}`
            : `${props.items.length.toLocaleString()} ${props.items.length === 1 ? props.noun : props.plural}`}
      </div>
      <div className="scroll" ref={scroller} onScroll={(e) => setTop(e.currentTarget.scrollTop)}>
        <div style={{ height: shown.length * ROW_H, position: "relative" }}>
          {shown.slice(first, last).map((it, k) => (
            <div
              key={it.id}
              className={"rec" + (it.id === lit ? " on" : "")}
              style={{ top: (first + k) * ROW_H, color: it.id === lit ? undefined : it.color }}
              onClick={() => open(it.id)}
            >
              <span className="rec-id">{it.shown ?? it.id}</span>
              <Cut more={it.more}>{it.text}</Cut>
            </div>
          ))}
        </div>
      </div>
    </div>
  );
}
