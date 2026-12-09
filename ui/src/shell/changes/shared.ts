// What every part of the Changes window uses: what forge sends (topic `changes`), a change
// as a line of text, and calling forge with any failure shown as a message.

import { call } from "../../bridge";
import { notify } from "../../kit/toasts";

/** One row a change wrote: which ("creature_template 448 / 1", only when it wrote several),
 *  "added" / "changed" / "deleted", and a changed row's columns ("level_min 55 → 60"). */
type ChangeRow = { head: string; how: string; cols: string[] };
/** A later change a restore takes something from: all of it (`whole`), or these columns. */
export type Affected = { label: string; time: number; whole: boolean; cols: string[] };
/** One change: what it was ("Edit creature Hogger (448)"), when (seconds since 1970; 0 = not
 *  known), each row it wrote, and what restoring it takes from later changes. */
export type Change = { id: string; label: string; time: number; rows: ChangeRow[]; affected: Affected[] };
/** One thing that was changed ("Creature Hogger (448)"), its changes newest first. */
export type Rec = { key: string; title: string; time: number; changes: Change[]; affected: Affected[] };
/** A row changed outside forge. `clash`: forge changed that column too (it is in the changes
 *  folder). `update`: a VMaNGOS update forge ran changed it, on a record you changed. */
export type Outside = { token: string; what: string; how: string; detail: string; clash: boolean; update: boolean };
/** The VMaNGOS updates the server's databases haven't had: each `[id, database, what it says it does]`. */
export type Updates = { folder: string | null; error: string; running: string; pending: [string, string, string][] };
/** forge's copy of the world database's rows: when it was taken (seconds since 1970) and its size. */
export type Snapshot = { taken: number; rows: number; tables: number };
export type Changes = {
  folder: string | null;
  /** The thing changed last first. */
  records: Rec[];
  /** The first of them; `outside_total` counts them all. */
  outside: Outside[];
  outside_total: number;
  /** Tables that couldn't be compared, each with why. */
  notes: string[];
  /** What forge is reading the database for ("Checking…"); empty when it isn't. */
  scan: string;
  snapshot: Snapshot | null;
  busy: boolean;
  updates: Updates;
};
export type Conflict = { redo: boolean; id: number; label: string; message: string; blockers: [number, string][] };

export const run = (fn: string, args: object = {}) => void call(fn, args).catch((e) => notify((e as Error).message));

export const ROW_H = 26;
/** A change is one line under its thing (2026-12-06: no "Edit …" line, just what it
 *  changed). */
export const changeHeight = (_c: Change) => ROW_H;

/** A row's part of the line: "level_min 55 → 60, level_max 56 → 61", with the row named
 *  ("creature_loot_template 448 · 1234: …") when the change wrote several. */
export function rowLine(r: ChangeRow): string {
  if (r.how === "changed") return r.head ? `${r.head}: ${r.cols.join(", ")}` : r.cols.join(", ");
  const what = r.how === "added" ? "added" : "deleted";
  return r.head ? `${r.head}: ${what}` : what === "added" ? "Added" : "Deleted";
}

/** What a change did, on one line (cut with "…"; in full on hover, a row a line). */
export const changeLine = (c: Change) => (c.rows.length ? c.rows.map(rowLine).join("; ") : c.label);

/** "Dec 6, 2026, 03:47" in the computer's own way of writing dates. */
export function when(time: number): string {
  if (!time) return "";
  return new Date(time * 1000).toLocaleString(undefined, { year: "numeric", month: "short", day: "numeric", hour: "2-digit", minute: "2-digit" });
}

export const plural = (n: number, one: string) => `${n.toLocaleString()} ${one}${n === 1 ? "" : "s"}`;
