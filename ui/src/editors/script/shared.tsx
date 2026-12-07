// What every part of the Scripts editor uses: what forge sends (every script of every table,
// and with a script who runs it), and a script's key: forge packs its table and id into one
// number (src/records/scripts/mod.rs `Key`) so every table's scripts share one list.

import type { Ctx } from "../../editor/spec";
import { ListItem } from "../../kit/recordlist";

/** The tables (in forge's order: a key's table is its place in it) and every script:
 *  [key, table, id, steps, note, how many run it, the first]. */
export type Catalog = {
  tables: [string, string, string, boolean][];
  scripts: [number, string, number, number, string, number, string][];
};

export type Extra = {
  table: string;
  /** Who runs it: [what, id, a line naming it]. */
  users: [string, number, string][];
  elsewhere: [number, number][];
  next_broadcast: number;
};
export type C = Ctx<Extra>;

/** A key's own id (its table is in the record forge sends). */
export const ownId = (key: number) => key % 100_000_000;

export function names(cat: Catalog | undefined) {
  const tables = new Map((cat?.tables ?? []).map(([table, title, help, delays]) => [table, { title, help, delays }]));
  const titleOf = (table: string) => tables.get(table)?.title ?? table;
  const items: ListItem[] = (cat?.scripts ?? []).map(([key, table, id, steps, note, users, first]) => {
    const text = `${titleOf(table)} · ${note || first || "(no note)"}`;
    const more = [`${steps === 1 ? "1 step" : `${steps} steps`}`, users === 0 ? "nothing runs it" : users === 1 ? `run by ${first}` : `run by ${first} and ${users - 1} more`].join(" · ");
    return { id: key, shown: String(id), text, lc: `${text} ${first}`.toLowerCase(), more };
  });
  return { items, titleOf, help: (table: string) => tables.get(table)?.help };
}
export type Names = ReturnType<typeof names>;
