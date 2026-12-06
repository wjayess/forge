// How an editor's content is laid out: sections of labelled rows, rarely used rows under a
// collapsed Other, tabs with "Find a field", list boxes, and the record list on the left.

import { MouseEvent, ReactNode, useLayoutEffect, useMemo, useRef, useState } from "react";
import { Cut, Help, Popover } from "./basics";
import { SearchBox } from "./boxes";

// ── Rows ────────────────────────────────────────────────────────────────────────────────

/** A field's name: exactly the label column's width (a long name wraps, never widens it),
 *  with its ? right after. */
export function Label({ name, help }: { name: string; help?: string }) {
  return (
    <div className="label">
      <span>{name}</span>
      {help && <Help text={help} />}
    </div>
  );
}

/** One labelled row: name + ? on the left, the value (and anything that acts on it, right
 *  after it) on the right. `under` is a second line below the value. */
export function FieldRow(props: { name: string; help?: string; children: ReactNode; under?: ReactNode }) {
  return (
    <div className="grid-row" data-field={props.name}>
      <Label name={props.name} help={props.help} />
      <div className="value-col">
        <div className="value">{props.children}</div>
        {props.under && <div className="value under">{props.under}</div>}
      </div>
    </div>
  );
}

/** A section's title with its ?. */
export function Heading({ title, help }: { title: string; help?: string }) {
  return (
    <h3 className="heading">
      {title}
      {help && <Help text={help} />}
    </h3>
  );
}

/** A smaller title inside a section ("Worn items"). */
export function SubHeading({ title, help }: { title: string; help?: string }) {
  return (
    <div className="subheading" data-field={title}>
      <span className="strong">{title}</span>
      {help && <Help text={help} />}
    </div>
  );
}

export function Section(props: { title: string; help?: string; children: ReactNode }) {
  return (
    <section className="section">
      <Heading title={props.title} help={props.help} />
      {props.children}
    </section>
  );
}

/** The rarely used rows of a section, collapsed until opened. */
export function Other(props: { open: boolean; onToggle: () => void; children: ReactNode }) {
  return (
    <>
      <button className="other" onClick={props.onToggle}>
        {props.open ? "⏷" : "⏵"} Other
      </button>
      {props.open && <div className="grid">{props.children}</div>}
    </>
  );
}

// ── Tabs and "Find a field" ─────────────────────────────────────────────────────────────

export type Findable = { label: string; tab: string; rare: boolean; section: string };

export function Tabs(props: {
  tabs: string[];
  tab: string;
  onTab: (t: string) => void;
  /** Every field of the editor, for "Find a field"; picking one calls `onFind`. */
  fields?: Findable[];
  onFind?: (f: Findable) => void;
}) {
  const [q, setQ] = useState("");
  const [open, setOpen] = useState(false);
  const ref = useRef<HTMLInputElement>(null);
  const frame = useRef<HTMLLabelElement>(null);
  const found = useMemo(() => {
    const t = q.trim().toLowerCase();
    return t ? (props.fields ?? []).filter((f) => f.label.toLowerCase().includes(t)).slice(0, 30) : [];
  }, [q, props.fields]);
  const go = (f: Findable) => {
    props.onFind?.(f);
    setOpen(false);
    setQ("");
    ref.current?.blur();
  };
  return (
    <div className="tabs">
      {props.tabs.map((t) => (
        <button key={t} className={"tab" + (t === props.tab ? " on" : "")} onClick={() => props.onTab(t)}>
          {t}
        </button>
      ))}
      <span className="grow" />
      {props.fields && (
        <>
          <span className="find">
            <SearchBox
              frame={frame}
              input={ref}
              value={q}
              onChange={(v) => {
                setQ(v);
                setOpen(true);
              }}
              onFocus={() => setOpen(true)}
              // Enter goes to the first match.
              onKeyDown={(e) => {
                if (e.key === "Enter" && found[0]) go(found[0]);
              }}
            />
          </span>
          {open && q.trim() !== "" && (
            <Popover anchor={frame} onClose={() => setOpen(false)} className="menu" width={280}>
              <div className="menu-list scroll">
                {found.map((f) => (
                  <div
                    key={f.tab + f.section + f.label}
                    className="menu-item"
                    onClick={() => go(f)}
                  >
                    {f.label} <span className="weak">· {f.tab}</span>
                  </div>
                ))}
                {found.length === 0 && <div className="weak menu-note">No field called that</div>}
              </div>
            </Popover>
          )}
        </>
      )}
    </div>
  );
}

// ── List boxes ──────────────────────────────────────────────────────────────────────────

export type Col = { heading: string; help?: string; fill?: boolean };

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
}) {
  const [picked, setPicked] = useState<number[]>([]);
  const anchor = useRef(0);
  const [menu, setMenu] = useState(false);
  const plus = useRef<HTMLButtonElement>(null);
  const at = picked.filter((i) => i < props.rows.length);
  const pick = (i: number, e: MouseEvent) => setPicked(nextPick(at, i, e, anchor));
  const cols = `max-content ${props.columns.map((c) => (c.fill ? "minmax(60px, 1fr)" : "max-content")).join(" ")}`;
  return (
    <div className="listbox" data-field={props.title}>
      <div className="lb-head">
        <span className="strong">{props.title}</span>
        {props.help && <Help text={props.help} />}
        <span className="grow" />
        {props.header}
      </div>
      {props.rows.length > 0 && (
        <div className="lb-grid" style={{ gridTemplateColumns: cols }}>
          <span />
          {props.columns.map((c, j) => (
            <span key={c.heading} className={"lb-th" + (j === props.columns.length - 1 ? " last" : "")}>
              {c.heading}
              {c.help && <Help text={c.help} />}
            </span>
          ))}
          {props.rows.map((cells, i) => (
            <div key={i} className={"lb-tr" + (i % 2 ? " odd" : "") + (at.includes(i) ? " picked" : "")}>
              <button className="lb-n" title={PICK_HOVER} onClick={(e) => pick(i, e)}>
                {i + 1}
              </button>
              {cells.map((c, j) => (
                <span key={j} className="lb-td" onClick={(e) => !onAField(e.target, e.currentTarget) && pick(i, e)}>
                  {c}
                </span>
              ))}
            </div>
          ))}
        </div>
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
              onClick={() => {
                if (at.length) props.onRemove!([...at].sort((x, y) => y - x));
                setPicked([]);
              }}
            >
              -
            </button>
          )}
        </div>
      )}
    </div>
  );
}

const PICK_HOVER = "Pick this row (Shift: every row from the last picked; ⌘/Ctrl: add or drop this one)";

/** A click on row `i`: plain = just it (again = none), ⌘/Ctrl = add or drop it, Shift = every row
 *  from the last plain or ⌘/Ctrl click to it. */
function nextPick(at: number[], i: number, e: MouseEvent, anchor: { current: number }): number[] {
  if (e.shiftKey) {
    const [a, b] = [Math.min(anchor.current, i), Math.max(anchor.current, i)];
    return [...Array(b - a + 1).keys()].map((k) => a + k);
  }
  anchor.current = i;
  if (e.metaKey || e.ctrlKey) return at.includes(i) ? at.filter((x) => x !== i) : [...at, i];
  return at.length === 1 && at[0] === i ? [] : [i];
}

// ── The record list ─────────────────────────────────────────────────────────────────────

export type ListItem = {
  id: number;
  text: string;
  /** Lowercased text the search looks in. */
  lc: string;
  /** More about it, on hover. */
  more?: string;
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
}) {
  const [query, setQuery] = useState("");
  const [top, setTop] = useState(0);
  const [height, setHeight] = useState(400);
  const scroller = useRef<HTMLDivElement>(null);
  const shown = useMemo(() => {
    const q = query.trim().toLowerCase();
    if (!q) return props.items;
    const exact = props.items.filter((it) => String(it.id) === q);
    return exact.concat(props.items.filter((it) => String(it.id) !== q && it.lc.includes(q)));
  }, [props.items, query]);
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
  const first = Math.max(0, Math.floor(top / ROW_H) - 5);
  const last = Math.min(shown.length, Math.ceil((top + height) / ROW_H) + 5);
  return (
    <div className="reclist">
      <SearchBox value={query} onChange={setQuery} />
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
              className={"rec" + (it.id === props.selected ? " on" : "")}
              style={{ top: (first + k) * ROW_H, color: it.id === props.selected ? undefined : it.color }}
              onClick={() => props.onPick(it.id)}
            >
              <span className="rec-id">{it.id}</span>
              <Cut more={it.more}>{it.text}</Cut>
            </div>
          ))}
        </div>
      </div>
    </div>
  );
}
