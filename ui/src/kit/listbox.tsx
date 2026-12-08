// The list box: anything holding several things is one framed box, with a title and header
// controls, striped rows and + / - in its footer. A row is picked by a click on it off any
// field (Shift+click picks every row from the last picked, Ctrl/⌘+click adds or drops one), or
// at once by typing in one of its fields; only the list box in focus has picked rows. ↑ / ↓
// move the pick and Delete / ⌫ removes the picked rows (kit/keyboard). A box may have a side
// panel beside its rows (`aside`: the script box's inspector of the step marked), inside the
// frame, so a click in it keeps the box's focus; it goes under the rows when the box is narrow.

import { MouseEvent, PointerEvent, ReactNode, useEffect, useRef, useState } from "react";
import { Help, Popover } from "./basics";
import { boxKeys, claimArrows, claimDelete, focusedBox } from "./keyboard";

/** A column: its heading and ?; `fill` takes the room left (one per box); `most` = the widest
 *  it grows (px) before its content wraps (tags that pile up), else as wide as its widest cell. */
export type Col = { heading: string; help?: string; fill?: boolean; most?: number };

const track = (c: Col) => (c.fill ? "minmax(60px, 1fr)" : c.most ? `fit-content(${c.most}px)` : "max-content");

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
  const remove = () => {
    if (at.length) props.onRemove?.([...at].sort((x, y) => y - x));
    setPicked([]);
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
    const next = at.length === 0 ? from : Math.max(0, Math.min(n - 1, from + (down ? 1 : -1)));
    cursor.current = next;
    if (shift) {
      const [a, b] = [Math.min(anchor.current, next), Math.max(anchor.current, next)];
      setPicked([...Array(b - a + 1).keys()].map((k) => a + k));
    } else {
      anchor.current = next;
      setPicked(add ? (at.includes(next) ? at : [...at, next]) : [next]);
    }
    setTimeout(() => grid.current?.querySelectorAll(".lb-tr")[next]?.scrollIntoView({ block: "nearest" }), 0);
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
  return (
    <div className="listbox" ref={root} data-field={props.title}>
      <div className="lb-head">
        <span className="strong">{props.title}</span>
        {props.help && <Help text={props.help} />}
        <span className="grow" />
        {props.header}
      </div>
      {props.rows.length > 0 && (
        <Beside aside={props.aside}>
        <div className="lb-grid" ref={grid} style={{ gridTemplateColumns: cols }}>
          <span />
          {props.columns.map((c, j) => (
            <span key={c.heading} className={"lb-th" + (j === props.columns.length - 1 ? " last" : "")}>
              {c.heading}
              {c.help && <Help text={c.help} />}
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
                <span key={j} className="lb-td" onPointerDown={press(i)} onClick={clicked(i)}>
                  {c}
                </span>
              ))}
            </div>
          ))}
        </div>
        </Beside>
      )}
      {props.rows.length === 0 && <div className="weak lb-empty">{props.empty ?? "Nothing yet"}</div>}
      {props.note && <div className="lb-note">{props.note}</div>}
      {(props.onAdd || props.addMenu || props.onRemove) && (
        <div className="lb-foot">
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
