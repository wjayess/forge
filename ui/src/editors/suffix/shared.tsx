// What every part of the random suffix editor uses: what forge sends, the names ids are
// looked up in, and how a suffix's row holds its enchantments.

import { int, Row } from "../../data/record";
import type { DbcNames } from "../../data/names";
import type { Slots } from "../../editor/slots";
import type { Ctx, RowCtx } from "../../editor/spec";
import { mainRow } from "../../editor/fields";
import type { Lookup } from "../../kit/boxes";
import type { ListItem } from "../../kit/recordlist";

/** The client's suffix table: a row per suffix (`Name0` its name, `Enchantment1` … what it
 *  gives). */
export const SUFFIXES = "dbc:ItemRandomProperties";

// ── What forge sends ────────────────────────────────────────────────────────────────────────────

export type Catalog = {
  /** id, name */
  suffixes: [number, string][];
  /** How many enchantments a suffix holds. */
  enchants: number;
};
export type Extra = {
  /** The items whose list rolls it: kind, entry, line. The first of `users_total`. */
  users: [string, number, string][];
  users_total: number;
  /** One of them, to show the suffix on: its name and its quality's colour. */
  sample: [string, string | null] | null;
};
export type C = Ctx<Extra>;
export type RC = RowCtx<Extra>;

export function names(cat: Catalog | undefined) {
  const suffixes = cat?.suffixes ?? [];
  return {
    /** The list. 85 suffixes are called "of the Owl", so each is said with what it gives
     *  (`said`: the suffixes as names.dbc names them). */
    list: (said: Lookup): ListItem[] =>
      suffixes.map(([id, name]) => {
        const text = said.name(id) ?? (name || "(unnamed)");
        return { id, text, lc: text.toLowerCase() };
      }),
    enchants: enchantSlots(cat?.enchants ?? 3),
  };
}
export type Names = ReturnType<typeof names>;

/** The names the editor shows besides its own catalog. */
export type State = { dbc: DbcNames };

// ── The suffix's row ────────────────────────────────────────────────────────────────────────────

export const { row, setRow, rowCtx } = mainRow<Extra>(SUFFIXES);

function enchantSlots(n: number): Slots {
  return {
    title: "Enchantments",
    help: 'What an item that rolls this suffix gets: each enchantment is a line on its tooltip ("+3 Intellect") and the effect behind it. ✏ opens one in the enchantment editor.',
    n,
    cols: ["Enchantment"],
    used: 1,
    full: `The server gives an item at most ${n} of a suffix's enchantments`,
    columns: [{ heading: "Enchantment", help: "One thing the suffix gives, named by its tooltip line.", fill: true }],
  };
}

/** Its enchantments, in order (slots with nothing picked left out). */
export const enchantsOf = (r: Row, n: Names): number[] =>
  [...Array(n.enchants.n).keys()].map((i) => int(r, `Enchantment${i + 1}`)).filter((id) => id !== 0);

/** Each enchantment's tooltip line, in order ("+3 Intellect"). */
export const givesLines = (r: Row, n: Names, st: State): string[] =>
  enchantsOf(r, n).map((id) => st.dbc.enchants.name(id) ?? `Enchantment ${id}`);
