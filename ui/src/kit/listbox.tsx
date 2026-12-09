// The list box: anything holding several things is one framed box, with a title and header
// controls, striped rows and + / - in its footer. A row is picked by a click on it off any
// field (Shift+click picks every row from the last picked, Ctrl/⌘+click adds or drops one), or
// at once by typing in one of its fields; only the list box in focus has picked rows. ↑ / ↓
// move the pick (round to the other end past the last or first row) and Delete / ⌫ removes
// the picked rows (kit/keyboard); the row that takes a removed row's place is picked then,
// else the row above. A box may have a side
// panel beside its rows (`aside`: the script box's inspector of the step marked), inside the
// frame, so a click in it keeps the box's focus; it goes under the rows when the box is narrow.
// Its rows grow it up to a height (`--lb-most` in kit.css), then scroll inside it (headings
// kept on top): the rows fade out at an edge with more past it, and the footer says how many
// ("8 more below ⏷"). The wheel over the rows scrolls them, and the window behind once they
// are at their end.

import { MouseEvent, PointerEvent, ReactNode, RefObject, useEffect, useLayoutEffect, useRef, useState } from "react";
import { Named, Popover } from "./basics";
import { boxKeys, claimArrows, claimDelete, focusedBox, lineAfter } from "./keyboard";

/** A column: its heading and ?; `fill` takes the room left (several share it evenly), never
 *  under `least` px, so what's in it stays readable when the other columns are wide; `most` =
 *  the widest it grows (px) before its content wraps (tags that pile up), else as wide as its
 *  widest cell. */
export type Col = { heading: string; help?: string; fill?: boolean; least?: number; most?: number };

/** The least a fill column is, unless it says (`least`). */
const FILL_LEAST = 120;

const track = (c: Col) => (c.fill ? `minmax(${c.least ?? FILL_LEAST}px, 1fr)` : c.most ? `fit-content(${c.most}px)` : "max-content");

/** A click on something in a row that does its own thing (a box, a button, a dropdown, a ?)
 *  doesn't pick the row; anywhere else on the row does. A click that only reaches the row
 *  through React (a search or dropdown drawn at the top of the page) isn't on the row at all. */
const FIELD = "input, textarea, select, button, label, a, [data-nopick]";
function onAField(target: EventTarget, cell: Element): boolean {
  if (!(target instanceof Node) || !cell.contains(target)) return true;
  const f = target instanceof Element ? target.closest(FIELD) : null;
  return !!f && cell.contains(f);
}

/** Several things in one framed box: a title (+ ? and header controls, wrapping onto more
 *  lines rather than running off), striped rows, a row picked by clicking it anywhere that
 *  isn't a field (or its number), + / - in the footer (- removes the picked row). Never wider
 *  than its room: what still doesn't fit is cut at the edge. */
export function ListBox(props: {
  title: string;
  help?: string;
  header?: ReactNode;
  columns: Col[];
  rows: ReactNode[][];
  onAdd?: () => void;
  /** + opens this menu instead (`close` shuts it). */
  addMenu?: (close: () => void) => ReactNode;
  /** + hover. */
  addHover?: string;
  /** Why + is off (a full list), shown on hover. */
  addOff?: string;
  /** - with rows picked: their indexes, highest first (so each can be spliced out in turn). */
  onRemove?: (picked: number[]) => void;
  empty?: string;
  note?: ReactNode;
  /** Drawn beside the rows, inside the frame (under them when the box is narrow). */
  aside?: ReactNode;
  /** A row shown as the one `aside` is about, picked or not. */
  marked?: number;
  /** The picked rows changed (in the order picked). */
  onPicked?: (picked: number[]) => void;
}) {
  const [picked, setPicked] = useState<number[]>([]);
  const anchor = useRef(0);
  const [menu, setMenu] = useState(false);
  const plus = useRef<HTMLButtonElement>(null);
  const at = picked.filter((i) => i < props.rows.length);
  const onPicked = useRef(props.onPicked);
  onPicked.current = props.onPicked;
  const pickedKey = at.join(",");
  useEffect(() => {
    onPicked.current?.(pickedKey ? pickedKey.split(",").map(Number) : []);
  }, [pickedKey]);
  const pick = (i: number, e: MouseEvent) => {
    cursor.current = i;
    setPicked(nextPick(at, i, e, anchor));
  };
  // The row a press started on, off any field: a click picks it (a press in a box let go of
  // on the row isn't a click on the row). A press in one of a row's fields, or typing in one,
  // picks that row at once (unless it is picked already).
  const down = useRef<number | null>(null);
  const editing = (i: number) => {
    if (at.includes(i)) return;
    cursor.current = i;
    anchor.current = i;
    setPicked([i]);
  };
  const press = (i: number) => (e: PointerEvent<HTMLElement>) => {
    const field = onAField(e.target, e.currentTarget);
    down.current = field ? null : i;
    if (field && e.currentTarget.contains(e.target as Node)) editing(i);
  };
  const clicked = (i: number) => (e: MouseEvent<HTMLElement>) => {
    const ok = down.current === i && !onAField(e.target, e.currentTarget);
    down.current = null;
    if (ok) pick(i, e);
  };
  // Delete / ⌫ (outside a typing box) removes the picked rows, as -; the list picked in last.
  // The row that moves into the first removed row's place is picked next; with none after
  // it, the row above (`at` drops a pick past the rows that are left).
  const remove = () => {
    if (!at.length) return;
    props.onRemove?.([...at].sort((x, y) => y - x));
    const left = props.rows.length - at.length;
    const next = Math.min(Math.min(...at), left - 1);
    cursor.current = anchor.current = Math.max(0, next);
    setPicked(next < 0 ? [] : [next]);
  };
  const removeRef = useRef(remove);
  removeRef.current = remove;
  const canDelete = !!props.onRemove && at.length > 0;
  useEffect(() => (canDelete ? claimDelete(() => removeRef.current()) : undefined), [canDelete, picked]);
  // ↑ / ↓ move the pick from the row last clicked or moved to; Shift picks every row from
  // where it started, Ctrl/⌘ adds the row moved to.
  const cursor = useRef(0);
  const grid = useRef<HTMLDivElement>(null);
  const arrow = (down: boolean, shift: boolean, add: boolean) => {
    const n = props.rows.length;
    if (n === 0) return;
    // Nothing picked yet: the first arrow picks the row it starts from (the first, or the one
    // last clicked).
    const from = Math.min(cursor.current, n - 1);
    // Past the last or first row: round to the other end (a Shift pick stops there).
    const next = at.length === 0 ? from : shift ? Math.max(0, Math.min(n - 1, from + (down ? 1 : -1))) : lineAfter(n, from, down);
    cursor.current = next;
    if (shift) {
      const [a, b] = [Math.min(anchor.current, next), Math.max(anchor.current, next)];
      setPicked([...Array(b - a + 1).keys()].map((k) => a + k));
    } else {
      anchor.current = next;
      setPicked(add ? (at.includes(next) ? at : [...at, next]) : [next]);
    }
    setTimeout(() => showRow(grid.current, next), 0);
  };
  const arrowRef = useRef(arrow);
  arrowRef.current = arrow;
  const anyPicked = at.length > 0;
  useEffect(() => (anyPicked ? claimArrows("rows", (d, s, a) => arrowRef.current(d, s, a)) : undefined), [anyPicked, picked]);
  // An editor's contents find it by its element (the box in focus, or the first in view).
  const root = useRef<HTMLDivElement>(null);
  // Only the list box in focus has picked rows: losing the focus lets go of them.
  useEffect(
    () =>
      focusedBox.watch(() => {
        if (focusedBox.get() !== root.current) setPicked((p) => (p.length ? [] : p));
      }),
    [],
  );
  useEffect(() => {
    const el = root.current;
    if (!el) return;
    boxKeys.set(el, { arrow: (d, s, a) => arrowRef.current(d, s, a), remove: () => removeRef.current() });
    return () => void boxKeys.delete(el);
  }, []);
  const cols = `max-content ${props.columns.map(track).join(" ")}`;
  const edges = useEdges(grid, props.rows.length > 0);
  const more = edges.below ? `${edges.below} more below ⏷` : edges.above ? `${edges.above} more above ⏶` : "";
  return (
    <div className="listbox" ref={root} data-field={props.title}>
      <div className="lb-head">
        <span className="strong">
          <Named name={props.title} help={props.help} />
        </span>
        <span className="grow" />
        {props.header}
      </div>
      {props.rows.length > 0 && (
        <Beside aside={props.aside}>
        <div className="lb-rows">
        <div className={"lb-grid" + (edges.scrolls ? " lb-scrolls" : "")} ref={grid} style={{ gridTemplateColumns: cols }}>
          <span />
          {props.columns.map((c, j) => (
            <span key={c.heading} className={"lb-th" + (j === props.columns.length - 1 ? " last" : "")}>
              <Named name={c.heading} help={c.help} />
            </span>
          ))}
          {props.rows.map((cells, i) => (
            <div
              key={i}
              className={"lb-tr" + (i % 2 ? " odd" : "") + (at.includes(i) ? " picked" : i === props.marked ? " marked" : "")}
              onFocus={(e) => e.target !== e.currentTarget && !(e.target as Element).classList.contains("lb-n") && editing(i)}
            >
              <button className="lb-n" title={PICK_HOVER} onPointerDown={() => (down.current = i)} onClick={(e) => {
                  const ok = down.current === i;
                  down.current = null;
                  if (ok) pick(i, e);
                }}>
                {i + 1}
              </button>
              {cells.map((c, j) => (
                <span key={j} className={"lb-td" + (props.columns[j]?.fill ? " lb-fill" : "")} onPointerDown={press(i)} onClick={clicked(i)}>
                  {c}
                </span>
              ))}
            </div>
          ))}
        </div>
        {edges.above > 0 && <div className="lb-fade top" style={{ top: edges.head }} />}
        {edges.below > 0 && <div className="lb-fade bottom" />}
        </div>
        </Beside>
      )}
      {props.rows.length === 0 && <div className="weak lb-empty">{props.empty ?? "Nothing yet"}</div>}
      {props.note && <div className="lb-note">{props.note}</div>}
      {(props.onAdd || props.addMenu || props.onRemove || more) && (
        <div className="lb-foot">
          {more && <span className="weak lb-more">{more}</span>}
          {(props.onAdd || props.addMenu) && (
            <button
              ref={plus}
              disabled={!!props.addOff}
              title={props.addOff ?? props.addHover ?? "Add a row"}
              onClick={() => (props.addMenu ? setMenu((m) => !m) : props.onAdd?.())}
            >
              +
            </button>
          )}
          {menu && props.addMenu && (
            <Popover anchor={plus} onClose={() => setMenu(false)} className="menu">
              {props.addMenu(() => setMenu(false))}
            </Popover>
          )}
          {props.onRemove && (
            <button
              disabled={at.length === 0}
              title={at.length === 0 ? "Pick a row first (click it; Shift or ⌘/Ctrl for several)" : at.length === 1 ? "Remove the picked row" : `Remove the ${at.length} picked rows`}
              onClick={remove}
            >
              -
            </button>
          )}
        </div>
      )}
    </div>
  );
}

/** Scroll row `i` of `grid` into view: inside the box (clear of the headings, which stay on
 *  top) and in the window around it. A row is its cells (`display: contents`, no box of its
 *  own), so its number button stands for it. */
function showRow(grid: HTMLElement | null, i: number) {
  const n = grid?.querySelectorAll<HTMLElement>(":scope > .lb-tr > .lb-n")[i];
  if (!grid || !n) return;
  const cells = [...n.parentElement!.children].map((c) => c.getBoundingClientRect());
  const head = grid.querySelector<HTMLElement>(".lb-th")?.offsetHeight ?? 0;
  const box = grid.getBoundingClientRect();
  const [top, bottom] = [Math.min(...cells.map((c) => c.top)), Math.max(...cells.map((c) => c.bottom))];
  if (top < box.top + head) grid.scrollTop -= box.top + head - top;
  else if (bottom > box.top + grid.clientHeight) grid.scrollTop += bottom - (box.top + grid.clientHeight);
  n.scrollIntoView({ block: "nearest" });
}

/** The rows, and `aside` beside them when there is one. */
function Beside(p: { aside?: ReactNode; children: ReactNode }) {
  if (!p.aside) return <>{p.children}</>;
  return (
    <div className="lb-split">
      <div className="lb-in">
        {p.children}
        <div className="lb-aside">{p.aside}</div>
      </div>
    </div>
  );
}

const PICK_HOVER = "Pick this row (Shift: every row from the last picked; ⌘/Ctrl: add or drop this one)";

/** A click on row `i`: plain = just it (every other row let go; it stays picked), ⌘/Ctrl = add
 *  or drop it, Shift = every row from the last plain or ⌘/Ctrl click to it. */
function nextPick(at: number[], i: number, e: MouseEvent, anchor: { current: number }): number[] {
  if (e.shiftKey) {
    const [a, b] = [Math.min(anchor.current, i), Math.max(anchor.current, i)];
    return [...Array(b - a + 1).keys()].map((k) => a + k);
  }
  anchor.current = i;
  if (e.metaKey || e.ctrlKey) return at.includes(i) ? at.filter((x) => x !== i) : [...at, i];
  return [i];
}

/** Whether `grid`'s rows scroll, how many rows are out of sight above and below (cut ones
 *  count), and how tall its headings are (the top fade sits under them). Kept current as it
 *  scrolls, resizes or is drawn again; `shown`: the box has rows (and so a grid). */
function useEdges(grid: RefObject<HTMLDivElement | null>, shown: boolean) {
  const [edges, setEdges] = useState({ scrolls: false, above: 0, below: 0, head: 0 });
  const measure = useRef(() => {});
  measure.current = () => {
    const el = grid.current;
    let next = { scrolls: false, above: 0, below: 0, head: 0 };
    if (el && el.scrollHeight > el.clientHeight + 1) {
      const box = el.getBoundingClientRect();
      const head = el.querySelector<HTMLElement>(".lb-th")?.offsetHeight ?? 0;
      const [top, bottom] = [box.top + head, box.top + el.clientHeight];
      // A row is its cells (`display: contents`): its number button spans it.
      const rows = [...el.querySelectorAll<HTMLElement>(":scope > .lb-tr > .lb-n")].map((n) => n.getBoundingClientRect());
      next = {
        scrolls: true,
        above: rows.filter((r) => r.top < top - 1).length,
        below: rows.filter((r) => r.bottom > bottom + 1).length,
        head,
      };
    }
    setEdges((e) => (e.scrolls === next.scrolls && e.above === next.above && e.below === next.below && e.head === next.head ? e : next));
  };
  useLayoutEffect(() => measure.current());
  useEffect(() => {
    const el = grid.current;
    if (!el) return;
    const again = () => measure.current();
    el.addEventListener("scroll", again, { passive: true });
    const sized = new ResizeObserver(again);
    sized.observe(el);
    return () => {
      el.removeEventListener("scroll", again);
      sized.disconnect();
    };
  }, [shown]); // eslint-disable-line react-hooks/exhaustive-deps
  return edges;
}
