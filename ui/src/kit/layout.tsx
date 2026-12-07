// How an editor's content is laid out: sections of labelled rows, rarely used rows under a
// collapsed Other, and tabs with "Find a field". (List boxes are listbox.tsx, the record
// list on the left recordlist.tsx.)

import { ReactNode, useMemo, useRef, useState } from "react";
import { Cut, Help, Popover } from "./basics";
import { SearchBox } from "./boxes";

// ── Rows ────────────────────────────────────────────────────────────────────────────────────────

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

/** The rarely used rows of a section, collapsed until opened; `set` (what is set in them) shows
 *  beside it while it is shut. */
export function Other(props: { open: boolean; onToggle: () => void; children: ReactNode; set?: string }) {
  const button = (
    <button className="other" onClick={props.onToggle}>
      {props.open ? "⏷" : "⏵"} Other
    </button>
  );
  return (
    <>
      {props.set && !props.open ? (
        <span className="row nowrap">
          {button}
          <Cut className="weak">{props.set}</Cut>
        </span>
      ) : (
        button
      )}
      {props.open && <div className="grid">{props.children}</div>}
    </>
  );
}

// ── Tabs and "Find a field" ─────────────────────────────────────────────────────────────────────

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
