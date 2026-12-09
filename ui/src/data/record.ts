// Records: one thing (a display, a quest, an item) as its rows in several tables, exactly as
// forge read them. Every value keeps its database type (a "cell"), so a row nobody touched
// goes back unchanged and Save writes only what differs. Mirrors forge's record.rs.
//
// Read with int / float / text, write with setInt / setFloat / setText: they keep the
// column's type. Never build cells by hand.

export type Cell = null | { i: number } | { u: number } | { f: number } | { d: number } | { s: string } | { raw: unknown };

/** A row: column → cell, in the table's column order. */
export type Row = Record<string, Cell>;

export type RecordData = {
  parts: { table: string; rows: Row[] }[];
  /** A new row for each table, as the database would fill it. */
  defaults: Record<string, Row>;
  /** "table.column" → the whole numbers its type allows. */
  limits: Record<string, [number, number]>;
};

export type WireRow = [string, Cell][];
export type WireRecord = {
  parts: { table: string; rows: WireRow[] }[];
  defaults?: [string, WireRow][];
  limits?: [string, string, number, number][];
};

const rowIn = (r: WireRow): Row => Object.fromEntries(r);
/** A row as forge reads one (`[column, cell]` pairs, in order). */
export const rowToWire = (r: Row): WireRow => Object.entries(r);

export function fromWire(w: WireRecord): RecordData {
  return {
    parts: w.parts.map((p) => ({ table: p.table, rows: p.rows.map(rowIn) })),
    defaults: Object.fromEntries((w.defaults ?? []).map(([t, r]) => [t, rowIn(r)])),
    limits: Object.fromEntries((w.limits ?? []).map(([t, c, lo, hi]) => [`${t}.${c}`, [lo, hi]])),
  };
}

/** The record's rows for forge (it keeps the defaults and limits itself). */
export function toWire(r: RecordData): WireRecord {
  return { parts: r.parts.map((p) => ({ table: p.table, rows: p.rows.map(rowToWire) })) };
}

export function rows(rec: RecordData, table: string): Row[] {
  return rec.parts.find((p) => p.table === table)?.rows ?? [];
}

/** A table's rows to change (in a draft: see `change`). */
export function rowsMut(rec: RecordData, table: string): Row[] {
  let part = rec.parts.find((p) => p.table === table);
  if (!part) rec.parts.push((part = { table, rows: [] }));
  return part.rows;
}

/** A changed copy of the record: `fn` edits the copy; the original is never touched. */
export function change(rec: RecordData, fn: (draft: RecordData) => void): RecordData {
  const draft: RecordData = { ...rec, parts: structuredClone(rec.parts) };
  fn(draft);
  return draft;
}

export function sameRow(a: Row | undefined, b: Row | undefined): boolean {
  return JSON.stringify(a) === JSON.stringify(b);
}

/** Whether two records hold the same rows. */
export function same(a: RecordData, b: RecordData): boolean {
  const norm = (r: RecordData) => JSON.stringify(r.parts.filter((p) => p.rows.length > 0));
  return norm(a) === norm(b);
}

// ── Reading ─────────────────────────────────────────────────────────────────────────────

export function int(row: Row, col: string): number {
  const c = row[col];
  if (!c) return 0;
  if ("i" in c) return c.i;
  if ("u" in c) return c.u;
  if ("f" in c) return Math.trunc(c.f);
  if ("d" in c) return Math.trunc(c.d);
  if ("s" in c) return Number.parseInt(c.s.trim(), 10) || 0;
  return 0;
}

export function float(row: Row, col: string): number {
  const c = row[col];
  if (c && "f" in c) return c.f;
  if (c && "d" in c) return c.d;
  return int(row, col);
}

export function text(row: Row, col: string): string {
  const c = row[col];
  if (!c) return "";
  if ("s" in c) return c.s;
  if ("i" in c) return String(c.i);
  if ("u" in c) return String(c.u);
  return "";
}

/** How a column is edited: by its stored type. */
export function kindOf(c: Cell): "int" | "decimal" | "text" | "other" {
  if (c === null) return "text";
  if ("s" in c) return "text";
  if ("f" in c || "d" in c) return "decimal";
  if ("i" in c || "u" in c) return "int";
  return "other";
}

// ── Writing (each keeps the column's type; a column the row doesn't have is left alone) ──

export function setInt(row: Row, col: string, x: number) {
  if (!(col in row)) return;
  const c = row[col];
  x = Math.trunc(x);
  if (c && "u" in c) row[col] = { u: Math.max(0, x) };
  else if (c && "f" in c) row[col] = { f: x };
  else if (c && "d" in c) row[col] = { d: x };
  else if (c && "s" in c) row[col] = { s: String(x) };
  else row[col] = { i: x };
}

export function setFloat(row: Row, col: string, x: number) {
  if (!(col in row)) return;
  const c = row[col];
  if (c && "d" in c) row[col] = { d: x };
  else if (c && ("i" in c || "u" in c)) setInt(row, col, Math.round(x));
  else row[col] = { f: x };
}

/** A least–most pair (rule: the box edited wins): `col` is set to `x`, and the other
 *  of `lo` / `hi` moves with it so the least is never above the most. */
export function setPair(row: Row, col: string, x: number, lo: string, hi: string, decimal = false) {
  const [get, set] = decimal ? [float, setFloat] : [int, setInt];
  set(row, col, x);
  if (col === lo && get(row, hi) < get(row, lo)) set(row, hi, get(row, lo));
  if (col === hi && get(row, lo) > get(row, hi)) set(row, lo, get(row, hi));
}

/** [`setPair`] after an edit made elsewhere (Advanced): the one that changed wins. */
export function followPair(before: Row | undefined, after: Row, lo: string, hi: string, decimal = false) {
  const get = decimal ? float : int;
  if (get(after, lo) <= get(after, hi)) return;
  const hiMoved = !!before && get(before, hi) !== get(after, hi) && get(before, lo) === get(after, lo);
  setPair(after, hiMoved ? hi : lo, get(after, hiMoved ? hi : lo), lo, hi, decimal);
}

/** An empty text on an empty (NULL) column stays empty. */
export function setText(row: Row, col: string, s: string) {
  if (!(col in row)) return;
  if (s === "" && row[col] === null) return;
  row[col] = { s };
}

/** A new row for `table` (the database's defaults) with these whole numbers set. */
export function newRow(rec: RecordData, table: string, set: Record<string, number> = {}): Row | null {
  const d = rec.defaults[table];
  if (!d) return null;
  const row = structuredClone(d);
  for (const [c, v] of Object.entries(set)) setInt(row, c, v);
  return row;
}

/** The whole numbers a column's type allows. */
export function limit(rec: RecordData, table: string, col: string): [number, number] {
  return rec.limits[`${table}.${col}`] ?? [-Number.MAX_SAFE_INTEGER, Number.MAX_SAFE_INTEGER];
}

/** 1.25 → "1.25", 1 → "1". */
export function trim(x: number): string {
  return String(Number(x.toFixed(2)));
}
