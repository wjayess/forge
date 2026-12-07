// "Who can …" as one list box (an item's "Who can use it", a quest's "Who can take it"): a row
// per class and per race its masks allow (none = every one), then a row per other need that's
// set or was just added (kept in `side.shown` as "who/<k>"). + adds a class, a race (or a
// side's every race) or a need; - takes the picked rows off.

import { ReactNode, useState } from "react";
import { ALL_CLASSES, ALL_RACES, ALLIANCE, CLASS_BITS, everyone, HORDE, RACE_BITS } from "../data/classes";
import { int, Row, setInt } from "../data/record";
import { Help } from "../kit/basics";
import { Choice } from "../kit/boxes";
import { Col, ListBox } from "../kit/listbox";
import { keepOrder } from "./order";
import type { RowCtx } from "./spec";

/** A need other than class and race: its columns (the first says whether it's set), its cell,
 *  and what to fill in when it's added. */
export type Need = { k: string; label: string; help: string; cols: string[]; cell: () => ReactNode; start?: (r: Row) => void };

type Kind = { col: string; bits: [number, string][]; all: number };

function Menu(p: { classes: Kind; races: Kind; needs: Need[]; has(k: string): boolean; close(): void; addBit(on: Kind, mask: number): void; addNeed(n: Need): void }) {
  const [page, setPage] = useState<"main" | "class" | "race">("main");
  const pick = (f: () => void) => () => {
    f();
    p.close();
  };
  if (page !== "main") {
    const on = page === "class" ? p.classes : p.races;
    return (
      <div className="menu-list scroll">
        {page === "race" &&
          ([["Alliance", ALLIANCE], ["Horde", HORDE]] as [string, number][]).map(([n, m]) => (
            <div key={n} className="menu-item" onClick={pick(() => p.addBit(on, m))}>
              {n} (every {n} race)
            </div>
          ))}
        {on.bits.map(([b, n]) => {
          const has = p.has(`${page}/${b}`);
          return (
            <div key={b} className={"menu-item" + (has ? " off" : "")} title={has ? "Already in the list" : undefined} onClick={has ? undefined : pick(() => p.addBit(on, b))}>
              {n}
            </div>
          );
        })}
      </div>
    );
  }
  return (
    <div className="menu-list">
      <div className="menu-item" onClick={() => setPage("class")}>
        Class ⏵
      </div>
      <div className="menu-item" onClick={() => setPage("race")}>
        Race ⏵
      </div>
      {p.needs.map((n) => (
        <div key={n.k} className={"menu-item" + (p.has(n.k) ? " off" : "")} title={p.has(n.k) ? "Already in the list" : undefined} onClick={p.has(n.k) ? undefined : pick(() => p.addNeed(n))}>
          {n.label}
        </div>
      ))}
    </div>
  );
}

export function WhoBox(p: {
  c: RowCtx<any>;
  title: string;
  help: string;
  empty: string;
  /** "take it", "use it": for the class and race rows' ?. */
  verb: string;
  classCol: string;
  raceCol: string;
  /** What a mask stores with its last bit taken off (items −1, quests 0: both = everyone). */
  none: number;
  columns: [Col, Col];
  needs: Need[];
}) {
  const { c } = p;
  const r = c.row;
  const shown: string[] = c.side.shown ?? [];
  const classes: Kind = { col: p.classCol, bits: CLASS_BITS, all: ALL_CLASSES };
  const races: Kind = { col: p.raceCol, bits: RACE_BITS, all: ALL_RACES };
  type Line = { kind: Kind; name: "Class" | "Race"; bit: number } | { need: Need };
  const made: Line[] = [];
  for (const [kind, name] of [[classes, "Class"], [races, "Race"]] as const) {
    const mask = int(r, kind.col);
    if (!everyone(mask, kind.all)) for (const [b] of kind.bits) if (mask & b) made.push({ kind, name, bit: b });
  }
  for (const n of p.needs) if (int(r, n.cols[0]) !== 0 || shown.includes(`who/${n.k}`)) made.push({ need: n });
  const keyOf = (l: Line) => ("need" in l ? l.need.k : `${l.name.toLowerCase()}/${l.bit}`);
  // A row whose class or race is changed stays where it is; a new one goes to the end.
  const order = keepOrder(c, `who/${p.title}`, made, keyOf);
  const lines = order.lines;
  const has = (k: string) => lines.some((l) => keyOf(l) === k);
  const rows = lines.map((l): ReactNode[] => {
    if ("need" in l)
      return [
        <span className="row" key="l">
          {l.need.label}
          <Help text={l.need.help} />
        </span>,
        <span className="row" key="v">
          {l.need.cell()}
        </span>,
      ];
    const { kind, name, bit } = l;
    const mask = int(r, kind.col);
    return [
      <span className="row" key="l">
        {name}
        <Help text={`A ${name.toLowerCase()} that can ${p.verb}. With ${name} rows, only those ${name === "Class" ? "classes" : "races"} can; with none, every ${name.toLowerCase()} can.`} />
      </span>,
      <Choice
        key="v"
        value={bit}
        options={kind.bits.map(([b, n]) => ({ value: b, label: n, off: b !== bit && (mask & b) !== 0 ? "Already in the list" : undefined }))}
        onChange={(o) => {
          const [from, to] = [keyOf(l), `${name.toLowerCase()}/${o}`];
          order.move((k) => (k === from ? to : k));
          c.setRow((x) => setInt(x, kind.col, (int(x, kind.col) & ~bit) | o));
        }}
      />,
    ];
  });
  return (
    <ListBox
      title={p.title}
      help={p.help}
      columns={p.columns}
      rows={rows}
      empty={p.empty}
      addMenu={(close) => (
        <Menu
          classes={classes}
          races={races}
          needs={p.needs}
          has={has}
          close={close}
          addBit={(on, b) => {
            const word = on === classes ? "class" : "race";
            order.move((k) => k, on.bits.filter(([bit]) => b & bit && !has(`${word}/${bit}`)).map(([bit]) => `${word}/${bit}`));
            c.setRow((x) => setInt(x, on.col, everyone(int(x, on.col), on.all) ? b : int(x, on.col) | b));
          }}
          addNeed={(n) => {
            order.move((k) => k, [n.k]);
            c.setSide("shown", (o: string[] | undefined) => [...(o ?? []), `who/${n.k}`]);
            if (n.start) c.setRow(n.start);
          }}
        />
      )}
      onRemove={(is) => {
        const gone = is.map((i) => keyOf(lines[i]));
        order.move((k) => (gone.includes(k) ? null : k));
        is.forEach((i) => {
          const l = lines[i];
          if ("need" in l) {
            c.setSide("shown", (o: string[] | undefined) => (o ?? []).filter((s) => s !== `who/${l.need.k}`));
            c.setRow((x) => l.need.cols.forEach((col) => setInt(x, col, 0)));
          } else
            c.setRow((x) => {
              const m = int(x, l.kind.col) & ~l.bit;
              setInt(x, l.kind.col, m === 0 ? p.none : m);
            });
        });
      }}
    />
  );
}
