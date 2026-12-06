// Repeated column slots of one row as a list box (an item's 5 damage ranges, 10 stat bonuses,
// 5 spells; a quest's objectives next): the used slots in order, + fills the first free one,
// - clears the picked one and moves the later ones up. A slot is used when one of its first
// `used` columns differs from the table's default, or it was just added (kept in the editor's
// `side`, key "shown", until the record is read again). A slot can carry marks of the editor's
// own (`markSlot`: a quest's "Use object" with nothing picked yet); they move with the slot.

import type { ReactNode } from "react";
import { int, Row, setInt, sameRow } from "../data/record";
import { Col, ListBox } from "../kit/layout";
import type { RowCtx } from "./spec";

export type Slots = {
  title: string;
  help: string;
  /** How many there are (numbered 1…n). */
  n: number;
  /** Each slot's columns, as `prefix + k` ("dmg_min" → dmg_min1…). */
  cols: string[];
  /** How many of `cols` (from the first) say whether a slot is used. */
  used: number;
  /** + is off when every slot is used: why. */
  full: string;
  columns: Col[];
};

const shownOf = (c: RowCtx<any>): string[] => c.side.shown ?? [];

/** The slots (1-based) in use. */
export function usedSlots(s: Slots, c: RowCtx<any>): number[] {
  const d = c.rec.defaults[c.table] ?? {};
  const shown = shownOf(c);
  const out: number[] = [];
  for (let k = 1; k <= s.n; k++) {
    const set = s.cols.slice(0, s.used).some((p) => !sameRow({ x: c.row[p + k] ?? null }, { x: d[p + k] ?? null }));
    if (set || shown.includes(`${s.title}/${k}`)) out.push(k);
  }
  return out;
}

/** The list box. `cells(k)` draws slot k's cells; `fill(row, k)` sets a slot + just took. */
export function SlotsBox(p: { s: Slots; c: RowCtx<any>; cells: (k: number) => ReactNode[]; fill?: (row: Row, k: number) => void; header?: ReactNode }) {
  const { s, c } = p;
  const used = usedSlots(s, c);
  const free = [...Array(s.n).keys()].map((i) => i + 1).find((k) => !used.includes(k));
  const d = c.rec.defaults[c.table] ?? {};
  return (
    <ListBox
      title={s.title}
      help={s.help}
      header={p.header}
      columns={s.columns}
      rows={used.map((k) => p.cells(k))}
      addOff={free === undefined ? s.full : undefined}
      onAdd={() => {
        if (free === undefined) return;
        c.setSide("shown", (o: string[] | undefined) => [...(o ?? []), `${s.title}/${free}`]);
        if (p.fill) c.setRow((r) => p.fill!(r, free));
      }}
      onRemove={(is) =>
        // Highest first: later slots move up one each time; the last takes the defaults.
        is.map((i) => used[i]).forEach((k) => {
          c.setRow((r) => {
            for (let j = k; j <= s.n; j++) {
              for (const pre of s.cols) {
                if (!(pre + j in r)) continue;
                r[pre + j] = j < s.n ? r[pre + (j + 1)] : (d[pre + j] ?? r[pre + j]);
              }
            }
          });
          // Its marks go with it; the later slots' marks move up with them.
          c.setSide("shown", (o: string[] | undefined) =>
            (o ?? [])
              .filter((x) => {
                const [t, n] = x.split("/");
                return !(t === s.title && Number(n) === k);
              })
              .map((x) => {
                const [t, n, ...mark] = x.split("/");
                return t === s.title && Number(n) > k ? [t, Number(n) - 1, ...mark].join("/") : x;
              }),
          );
        })
      }
    />
  );
}

/** A mark on slot `k` (kept in `shown` as "title/k/mark"), and setting or clearing it. */
export const slotMarked = (s: Slots, c: RowCtx<any>, k: number, mark: string) => shownOf(c).includes(`${s.title}/${k}/${mark}`);
export function markSlot(s: Slots, c: RowCtx<any>, k: number, mark: string, on: boolean) {
  const key = `${s.title}/${k}/${mark}`;
  c.setSide("shown", (o: string[] | undefined) => (on ? [...(o ?? []).filter((x) => x !== key), key] : (o ?? []).filter((x) => x !== key)));
}

/** A slot column's whole number. */
export const slotInt = (r: Row, pre: string, k: number) => int(r, pre + k);
export const setSlotInt = (r: Row, pre: string, k: number, v: number) => setInt(r, pre + k, v);
