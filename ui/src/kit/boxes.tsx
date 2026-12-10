// The boxes values are typed or picked in. Each takes a value and tells you the new one;
// none of them knows about records (editor/fields.tsx connects them to columns).

import { CSSProperties, FocusEvent, KeyboardEvent, MouseEvent, RefObject, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { Copy, Cut, EditMark, Popover } from "./basics";
import { choiceKeys, lineAfter, PLAIN } from "./keyboard";
import { openProps, Target, useOpener } from "./opener";

// ── Names for ids ───────────────────────────────────────────────────────────────────────

/** id → name, with a search (an exact id first, then names containing the text), for the
 *  things `target` says (data/targets.ts): an IdBox using it offers ✏ and ✚ New when they have
 *  an editor, and a greyed ✏ when they don't (kit/opener.tsx). */
/** The most lines an id box's list shows at once. */
const SHOWN = 200;

export class Lookup {
  private names = new Map<number, string>();
  private lower: [number, string, string][] | null = null;

  constructor(
    private pairs: [number, string][],
    readonly target: Target,
  ) {
    for (const [id, n] of pairs) this.names.set(id, n);
  }

  get size() {
    return this.pairs.length;
  }

  /** Every [id, name], by id (a plain dropdown's options). */
  get all(): readonly [number, string][] {
    return this.pairs;
  }

  name(id: number): string | undefined {
    return this.names.get(id);
  }

  /** The lines a list shows: those matching `q`, or with nothing typed the ones around
   *  `around` (the current choice, so its list opens on it), `limit` at most. */
  search(q: string, around = 0, limit = SHOWN): [number, string][] {
    q = q.trim().toLowerCase();
    if (!q) {
      const at = this.names.has(around) ? this.pairs.findIndex(([id]) => id === around) : 0;
      const from = Math.max(0, Math.min(at - limit / 2, this.pairs.length - limit));
      return this.pairs.slice(from, from + limit);
    }
    this.lower ??= this.pairs.map(([id, n]) => [id, n, n.toLowerCase()]);
    const out: [number, string][] = [];
    const exact = Number(q);
    if (Number.isInteger(exact) && this.names.has(exact)) out.push([exact, this.names.get(exact)!]);
    for (const [id, n, lc] of this.lower) {
      if (out.length >= limit) break;
      if (id !== exact && lc.includes(q)) out.push([id, n]);
    }
    return out;
  }
}

// ── Numbers and text ────────────────────────────────────────────────────────────────────

/** A number box. Whole numbers unless `decimal`; kept within `min`…`max`. What's typed stays
 *  as typed until the box is left. */
export function NumberBox(props: {
  value: number;
  onChange: (v: number) => void;
  decimal?: boolean;
  min?: number;
  max?: number;
  disabled?: boolean;
  bad?: boolean;
  /** The box was left after typing in it: its last value (a least–most pair follows then, not
   *  on each key, so a half-typed number never moves the other). */
  onDone?: (v: number) => void;
}) {
  const [typing, setTyping] = useState<string | null>(null);
  const typed = useRef<number | null>(null);
  const shown = typing ?? String(props.value);
  return (
    <input
      {...PLAIN}
      {...CARET}
      className={"box num" + (props.bad ? " bad" : "")}
      style={grows(shown)}
      disabled={props.disabled}
      value={shown}
      onChange={(e) => {
        setTyping(e.target.value);
        const t = e.target.value.trim().replace(",", ".");
        if (t === "" || t === "-") return;
        let v = Number(t);
        if (Number.isNaN(v)) return;
        if (!props.decimal) v = Math.trunc(v);
        if (props.min !== undefined) v = Math.max(props.min, v);
        if (props.max !== undefined) v = Math.min(props.max, v);
        typed.current = v;
        props.onChange(v);
      }}
      onBlur={() => {
        setTyping(null);
        if (typed.current !== null) props.onDone?.(typed.current);
        typed.current = null;
      }}
      onKeyDown={leaveOnEnter}
    />
  );
}

/** A one-line text box, as wide as the value column. */
export function TextBox(props: { value: string; onChange: (v: string) => void; placeholder?: string; disabled?: boolean; password?: boolean }) {
  return (
    <input
      {...PLAIN}
      type={props.password ? "password" : "text"}
      {...CARET}
      className="box text"
      style={grows(props.value)}
      value={props.value}
      placeholder={props.placeholder}
      disabled={props.disabled}
      onChange={(e) => props.onChange(e.target.value)}
      onKeyDown={leaveOnEnter}
    />
  );
}

/** A box's length for the style sheet, which sizes every box of a kind by one rule (`--len`
 *  in kit.css): from its least, growing with what's in it, up to its most. */
const grows = (text: string) => ({ "--len": text.length }) as CSSProperties;

/** Where the typing cursor goes when a box gets the focus: a click puts it where clicked (the
 *  browser's own), anything else (Tab, a box focused for you) at the end. */
const CARET = {
  onMouseDown: (e: MouseEvent<HTMLElement>) => {
    if (document.activeElement !== e.currentTarget) clicked = true;
  },
  onFocus: (e: FocusEvent<HTMLInputElement | HTMLTextAreaElement>) => {
    const t = e.currentTarget;
    if (!clicked) t.setSelectionRange(t.value.length, t.value.length);
    clicked = false;
  },
};
/** The focus being given comes from a press on the box (`CARET`). */
let clicked = false;

/** Enter in a one-line box: done with it (as Tab, but staying where it is). */
function leaveOnEnter(e: KeyboardEvent<HTMLInputElement>) {
  if (e.key === "Enter" && !e.nativeEvent.isComposing) {
    e.preventDefault();
    e.currentTarget.blur();
  }
}

/** Text of several lines (greetings, quest texts, what a creature says), the section's full
 *  width, as tall as what's in it as it wraps at that width (at least `rows`). */
export function TextArea(props: { value: string; onChange: (v: string) => void; rows?: number; placeholder?: string }) {
  const ref = useRef<HTMLTextAreaElement>(null);
  // Grow to the text: again whenever it changes or the box gets wider or narrower.
  useLayoutEffect(() => {
    const t = ref.current;
    if (!t) return;
    let width = -1;
    const fit = () => {
      width = t.clientWidth;
      t.style.height = "auto";
      t.style.height = `${t.scrollHeight + t.offsetHeight - t.clientHeight}px`;
    };
    fit();
    const watch = new ResizeObserver(() => t.clientWidth !== width && fit());
    watch.observe(t);
    return () => watch.disconnect();
  }, [props.value]);
  return (
    <textarea
      {...PLAIN}
      {...CARET}
      ref={ref}
      className="box area"
      rows={props.rows ?? 2}
      value={props.value}
      placeholder={props.placeholder}
      onChange={(e) => props.onChange(e.target.value)}
    />
  );
}

/** A slider over min…max (whole numbers; min 0 unless given), with "of max" beside it, or
 *  the value's `unit` ("yd", "%"). */
export function Slider(props: { value: number; max: number; onChange: (v: number) => void; min?: number; unit?: string }) {
  const min = props.min ?? 0;
  const value = Math.min(Math.max(props.value, min), props.max);
  return (
    <span className="row">
      <input type="range" className="slider" min={min} max={props.max} step={1} disabled={props.max <= min} value={value} onChange={(e) => props.onChange(Number(e.target.value))} />
      <span className="mono">{value}</span>
      <span className="weak">{props.unit ?? `of ${props.max}`}</span>
    </span>
  );
}

// ── Picking one of several ──────────────────────────────────────────────────────────────

/** One line of a dropdown. Options sharing a `group` sit under its heading (in the order given). */
export type Option = { value: number; label: string; hover?: string; color?: string; off?: string; group?: string };

/** A dropdown's options from (value, label) pairs, as forge sends its lists. */
export const options = (pairs: readonly (readonly [number, string])[]): Option[] => pairs.map(([value, label]) => ({ value, label }));

/** A few choices all in sight, as buttons of which one is on (a preview's race, Male │
 *  Female), `per` to a row. For what is looked at, not stored: a field is a `Choice`. */
export function OneOf(props: { value: number; options: { value: number; label: string }[]; per: number; onChange: (v: number) => void }) {
  return (
    <div className="oneof" style={{ gridTemplateColumns: `repeat(${props.per}, 1fr)` }}>
      {props.options.map((o) => (
        <button key={o.value} className={o.value === props.value ? "small on" : "small"} onClick={() => o.value !== props.value && props.onChange(o.value)}>
          {o.label}
        </button>
      ))}
    </div>
  );
}

/** Every search in forge looks the same: the 🔍 inside the box on the left, a divider, then
 *  what's typed, with just "Search…" until then (where the box sits says what it searches).
 *  A click anywhere on it types; Enter leaves it. `frame` is the whole box (for a popover to
 *  open under). */
export function SearchBox(props: {
  value: string;
  onChange: (v: string) => void;
  autoFocus?: boolean;
  width?: number | string;
  frame?: RefObject<HTMLLabelElement | null>;
  input?: RefObject<HTMLInputElement | null>;
  onFocus?: () => void;
  onKeyDown?: (e: KeyboardEvent<HTMLInputElement>) => void;
}) {
  return (
    <label className="searchbox" ref={props.frame} style={{ width: props.width }}>
      <span className="search-glass">🔍</span>
      <input
        {...PLAIN}
        ref={props.input}
        className="search-input"
        autoFocus={props.autoFocus}
        placeholder="Search…"
        value={props.value}
        onChange={(e) => props.onChange(e.target.value)}
        onFocus={props.onFocus}
        // Enter does the box's own thing (if any: take the top line), then leaves the box.
        onKeyDown={(e) => {
          props.onKeyDown?.(e);
          if (e.key === "Enter" && !e.nativeEvent.isComposing) e.currentTarget.blur();
        }}
      />
    </label>
  );
}

/** A dropdown (or id box) with more lines than this gets a search; a shorter one is a plain
 *  list. */
const SEARCH_PAST = 10;

/** A dropdown. A stored value that isn't one of the options shows as "Unusual: N" (amber) and
 *  is kept until another is picked. Long lists get a search. Outlined while focused or open;
 *  the focus comes back to it when its list closes (so Tab goes on from it). */
export function Choice(props: { value: number; options: Option[]; onChange: (v: number) => void; disabled?: boolean }) {
  const [open, setOpen] = useState(false);
  const [q, setQ] = useState("");
  const ref = useRef<HTMLButtonElement>(null);
  const now = props.options.find((o) => o.value === props.value);
  const shown = useMemo(() => {
    const t = q.trim().toLowerCase();
    return t ? props.options.filter((o) => o.label.toLowerCase().includes(t) || !!o.group?.toLowerCase().includes(t)) : props.options;
  }, [q, props.options]);
  // ↑ / ↓ with the focus on it and its list closed: the option before / after (the kit's keys).
  const step = useRef<(down: boolean) => void>(() => {});
  step.current = (down) => {
    const ok = props.options.filter((o) => !o.off || o.value === props.value);
    const at = ok.findIndex((o) => o.value === props.value);
    const next = at < 0 ? (down ? 0 : ok.length - 1) : lineAfter(ok.length, at, down);
    if (next >= 0 && next < ok.length && ok[next].value !== props.value && !ok[next].off) props.onChange(ok[next].value);
  };
  useEffect(() => {
    const el = ref.current;
    if (!el || props.disabled) return;
    choiceKeys.set(el, (d) => step.current(d));
    return () => void choiceKeys.delete(el);
  }, [props.disabled]);
  return (
    <>
      <button
        ref={ref}
        className={"choice" + (now ? "" : " amber") + (open ? " open" : "")}
        disabled={props.disabled}
        onClick={() => {
          setQ("");
          setOpen((o) => !o);
        }}
      >
        <Cut style={{ color: now?.color }}>{now ? now.label : `Unusual: ${props.value}`}</Cut>
        <span className="weak">⏷</span>
      </button>
      {open && (
        <Popover anchor={ref} onClose={(why) => (why ? setOpen(false) : closeTo(ref, setOpen))} className="menu">
          {props.options.length > SEARCH_PAST && (
            <SearchBox autoFocus value={q} onChange={setQ} />
          )}
          <div className="menu-list scroll">
            {shown.slice(0, 400).map((o, i, all) => [
              o.group && o.group !== all[i - 1]?.group && (
                <div key={`group ${o.group}`} className="menu-group">
                  {o.group}
                </div>
              ),
              <div
                key={o.value}
                className={"menu-item" + (o.value === props.value ? " on" : "") + (o.off ? " off" : "")}
                title={o.off ?? o.hover}
                style={{ color: o.color }}
                onClick={() => {
                  if (o.off) return;
                  props.onChange(o.value);
                  closeTo(ref, setOpen);
                }}
              >
                {o.label}
              </div>,
            ])}
            {shown.length === 0 && <div className="weak menu-note">Nothing found</div>}
            {shown.length > 400 && <div className="weak menu-note">and {shown.length - 400} more: search to narrow it</div>}
          </div>
        </Popover>
      )}
    </>
  );
}

/** A button that opens a list of things to do (a "pick one to fill these in" menu). */
export function PickMenu(props: { label: string; items: { label: string; pick: () => void }[]; hover?: string }) {
  const [open, setOpen] = useState(false);
  const ref = useRef<HTMLButtonElement>(null);
  return (
    <>
      <button ref={ref} className="choice" title={props.hover} onClick={() => setOpen((o) => !o)}>
        <Cut>{props.label}</Cut>
        <span className="weak">⏷</span>
      </button>
      {open && (
        <Popover anchor={ref} onClose={() => setOpen(false)} className="menu">
          <div className="menu-list scroll">
            {props.items.map((it, i) => (
              <div
                key={i}
                className="menu-item"
                onClick={() => {
                  it.pick();
                  setOpen(false);
                }}
              >
                {it.label}
              </div>
            ))}
          </div>
        </Popover>
      )}
    </>
  );
}

// ── Ids ─────────────────────────────────────────────────────────────────────────────────

/** A dropdown's or id box's list closed: the focus goes back to its button. */
function closeTo(ref: RefObject<HTMLButtonElement | null>, setOpen: (o: boolean) => void) {
  setOpen(false);
  setTimeout(() => ref.current?.focus({ preventScroll: true }), 0);
}

/** An id box: a dropdown showing the name of the thing the id names ("None" for 0, or
 *  `zero`; red "Not found: N" for an id nothing has), then 📋 (copies the id) and ✏ (opens it
 *  in its editor; greyed when it has none: the lookup's Target says; none at all for a thing
 *  edited right under the box, `makeHere`). Its list shows each
 *  name with its id; past 10 lines it has a search, by name or id, where a number nothing has
 *  can still be typed and used. ✏ and ✚ New are left out where the Opener is off (wizards). */
export function IdBox(props: {
  value: number;
  onChange: (v: number) => void;
  lookup: Lookup;
  min?: number;
  max?: number;
  /** What 0 is called (default "None"): "The model's own". */
  zero?: string;
  /** Given to the editor ✏ opens, besides the id (the display editor's `from`). */
  openWith?: object;
  /** Given to the editor "✚ New …" opens, for its wizard to start from (an item set's first
   *  piece). */
  newWith?: object;
  /** What it names is edited right here, under the box (a text): no ✏, and "✚ New …" makes
   *  one in place with this. */
  makeHere?: () => void;
}) {
  const [open, setOpen] = useState(false);
  const opener = useOpener();
  const target = props.lookup.target;
  const editor = opener && target.window && !props.makeHere ? target.window : null;
  const make = props.makeHere ?? (editor ? () => opener!(editor, { create: true, ...props.newWith }) : null);
  const [q, setQ] = useState("");
  const ref = useRef<HTMLButtonElement>(null);
  const zero = props.zero ?? "None";
  const name = props.value === 0 ? zero : props.lookup.name(props.value);
  const searched = props.lookup.size > SEARCH_PAST;
  const lines = useMemo((): [number, string][] => {
    if (!open) return [];
    const found = props.lookup.search(searched ? q : "", props.value);
    const n = Number(q.trim());
    const fits = q.trim() !== "" && Number.isInteger(n) && n >= (props.min ?? 0) && (props.max === undefined || n <= props.max);
    // A number typed that nothing is called: it can still be used as it is.
    if (fits && !found.some(([id]) => id === n)) found.unshift([n, n === 0 ? zero : "(nothing has this id)"]);
    if (q.trim() === "" && (props.min ?? 0) <= 0 && !found.some(([id]) => id === 0)) found.unshift([0, zero]);
    return found;
  }, [open, q, searched, props.lookup, props.value, props.min, props.max, zero]);
  useEffect(() => {
    if (!open) setQ("");
  }, [open]);
  const take = (id: number) => {
    props.onChange(id);
    closeTo(ref, setOpen);
  };
  return (
    <span className="row idbox">
      <button ref={ref} className={"choice" + (name === undefined ? " bad" : "") + (open ? " open" : "")} onClick={() => setOpen((o) => !o)}>
        {name === undefined ? (
          <span className="red cut">{`Not found: ${props.value}`}</span>
        ) : (
          <Cut className={props.value === 0 ? "weak" : ""}>{name || `${target.thing} ${props.value}`}</Cut>
        )}
        <span className="weak">⏷</span>
      </button>
      <Copy text={String(props.value)} hover={`Copy its id: ${props.value}`} />
      {opener && !props.makeHere && (
        <EditMark
          disabled={!editor || props.value === 0}
          hover={
            !editor
              ? `There's no ${target.thing} editor yet`
              : props.value === 0
                ? `Pick a ${target.thing} first`
                : `Open ${name || "it"} in the ${target.thing} editor`
          }
          onClick={() => editor && opener(editor, openProps(target, props.value, props.openWith))}
        />
      )}
      {open && (
        <Popover anchor={ref} onClose={(why) => (why ? setOpen(false) : closeTo(ref, setOpen))} className="menu" width={340}>
          {searched && <SearchBox autoFocus value={q} onChange={setQ} />}
          {/* First and pinned above the matches, which scroll under it (Enter in the search
              still lights the first match: `pinned`). */}
          {make && (
            <div
              className="menu-item pinned"
              title={props.makeHere ? `Make a new ${target.thing} here` : `Make a new ${target.thing} in the ${target.thing} editor`}
              onClick={() => {
                setOpen(false);
                make();
              }}
            >
              ✚ New {target.thing}…
            </div>
          )}
          <div className="menu-list scroll">
            {lines.map(([id, n]) => (
              <div key={id} className={"menu-item" + (id === props.value ? " on" : "")} onClick={() => take(id)}>
                {n || `${target.thing} ${id}`} {id !== 0 && <span className="weak mono">{id}</span>}
              </div>
            ))}
            {lines.length === 0 && <div className="weak menu-note">Nothing found</div>}
            {lines.length >= SHOWN && <div className="weak menu-note">{`Showing ${SHOWN} of ${props.lookup.size}: type to find another`}</div>}
          </div>
        </Popover>
      )}
    </span>
  );
}

// ── Money ───────────────────────────────────────────────────────────────────────────────

/** Money as gold, silver and copper boxes (never one copper box), kept within 0…`max`. */
export function MoneyBox(props: { value: number; onChange: (v: number) => void; max?: number }) {
  const max = Math.max(0, props.max ?? Number.MAX_SAFE_INTEGER);
  const c = Math.min(Math.max(props.value, 0), max);
  const [g, s, cu] = [Math.floor(c / 10000), Math.floor(c / 100) % 100, c % 100];
  const set = (gg: number, ss: number, cc: number) => props.onChange(Math.min(Math.max(gg * 10000 + ss * 100 + cc, 0), max));
  return (
    <span className="row money">
      <NumberBox value={g} min={0} max={Math.floor(max / 10000)} onChange={(v) => set(v, s, cu)} />
      <span className="coin gold">g</span>
      <NumberBox value={s} min={0} max={99} onChange={(v) => set(g, v, cu)} />
      <span className="coin silver">s</span>
      <NumberBox value={cu} min={0} max={99} onChange={(v) => set(g, s, v)} />
      <span className="coin copper">c</span>
    </span>
  );
}

/** Copper as "1g 23s 4c" (read-only text). */
export function moneyText(copper: number): string {
  const c = Math.abs(copper);
  const parts: string[] = [];
  const [g, s, cu] = [Math.floor(c / 10000), Math.floor(c / 100) % 100, c % 100];
  if (g) parts.push(`${g}g`);
  if (s) parts.push(`${s}s`);
  if (cu || !parts.length) parts.push(`${cu}c`);
  return (copper < 0 ? "−" : "") + parts.join(" ");
}

// ── Flags ───────────────────────────────────────────────────────────────────────────────

/** Bits of a mask as tags: each set bit a chip with ×, + adds one from a menu (`presets` add
 *  several at once: "Alliance"). A bit no name knows shows as its number. */
export function Tags(props: {
  value: number;
  bits: [number, string][];
  onChange: (v: number) => void;
  presets?: [string, number][];
}) {
  const [open, setOpen] = useState(false);
  const ref = useRef<HTMLButtonElement>(null);
  const v = props.value;
  const known = props.bits.reduce((m, [b]) => m | b, 0);
  const unknown: number[] = [];
  for (let b = 1; b > 0 && b <= 0x40000000; b *= 2) if (v & b && !(known & b)) unknown.push(b);
  const free = props.bits.filter(([b]) => !(v & b));
  return (
    <span className="tags">
      {props.bits
        .filter(([b]) => v & b)
        .map(([b, name]) => (
          <span key={b} className="tag">
            {name}
            <button className="icon" title="Take it off" onClick={() => props.onChange(v & ~b)}>
              ×
            </button>
          </span>
        ))}
      {unknown.map((b) => (
        <span key={b} className="tag amber" title="A flag forge has no name for">
          0x{b.toString(16)}
          <button className="icon" title="Take it off" onClick={() => props.onChange(v & ~b)}>
            ×
          </button>
        </span>
      ))}
      <button ref={ref} className="small" disabled={free.length === 0 && !props.presets} title="Add one" onClick={() => setOpen((o) => !o)}>
        +
      </button>
      {open && (
        <Popover anchor={ref} onClose={() => setOpen(false)} className="menu">
          <div className="menu-list scroll">
            {props.presets?.map(([name, mask]) => (
              <div
                key={name}
                className="menu-item"
                onClick={() => {
                  props.onChange(v | mask);
                  setOpen(false);
                }}
              >
                {name}
              </div>
            ))}
            {free.map(([b, name]) => (
              <div
                key={b}
                className="menu-item"
                onClick={() => {
                  props.onChange(v | b);
                  setOpen(false);
                }}
              >
                {name}
              </div>
            ))}
          </div>
        </Popover>
      )}
    </span>
  );
}

/** A yes/no box. */
export function Check(props: { value: boolean; onChange: (v: boolean) => void; label?: string; title?: string; disabled?: boolean }) {
  return (
    <label className="row check" title={props.title}>
      <input type="checkbox" checked={props.value} disabled={props.disabled} onChange={(e) => props.onChange(e.target.checked)} />
      {props.label}
    </label>
  );
}
