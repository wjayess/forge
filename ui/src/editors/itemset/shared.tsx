// What every part of the item set editor uses: what forge sends, the names ids are looked up
// in, and how a set's row holds its pieces and bonuses.

import { int, Row } from "../../data/record";
import { TARGETS } from "../../data/targets";
import type { DbcNames } from "../../data/names";
import type { Slots } from "../../editor/slots";
import type { Ctx, RowCtx } from "../../editor/spec";
import { mainRow } from "../../editor/fields";
import { Lookup } from "../../kit/boxes";
import type { ListItem } from "../../kit/recordlist";

/** The client's set table: a row per set (`Item1` … its pieces, `Spell1` / `Threshold1` … its
 *  bonuses). */
export const SETS = "dbc:ItemSet";

// ── What forge sends ────────────────────────────────────────────────────────────────────────────

export type Catalog = {
  /** id, name, how many pieces */
  sets: [number, string, number][];
  /** entry, name, quality, worn in, the set it names */
  items: [number, string, number, number, number][];
  /** quality, name, colour */
  qualities: [number, string, string][];
  /** worn in, name */
  slots: [number, string][];
  /** The "worn in" values forge can show on a body. */
  shown_worn: number[];
  /** How many pieces and bonuses a set holds. */
  pieces: number;
  bonuses: number;
};
export type Extra = {};
export type C = Ctx<Extra>;
export type RC = RowCtx<Extra>;

/** An item as a piece needs it. */
export type Piece = { name: string; color: string | undefined; slot: number; set: number };

export function names(cat: Catalog | undefined) {
  const items = cat?.items ?? [];
  const colors = new Map((cat?.qualities ?? []).map(([q, , color]) => [q, color]));
  const slots = new Map(cat?.slots ?? []);
  const sets = new Map((cat?.sets ?? []).map(([id, name]) => [id, name]));
  const byEntry = new Map(items.map(([entry, name, quality, slot, set]): [number, Piece] => [entry, { name, color: colors.get(quality), slot, set }]));
  const shown = new Set(cat?.shown_worn ?? []);
  const list: ListItem[] = (cat?.sets ?? []).map(([id, name, pieces]) => ({
    id,
    text: name || "(unnamed)",
    lc: name.toLowerCase(),
    more: pieces === 1 ? "1 piece" : `${pieces} pieces`,
  }));
  return {
    list,
    items: new Lookup(items.map(([entry, name]) => [entry, name]), TARGETS.item),
    item: (entry: number) => byEntry.get(entry),
    setName: (id: number) => sets.get(id) || `Item set ${id}`,
    /** Where an item is worn ("Chest"); "Not equipped" for 0. */
    slotName: (slot: number) => slots.get(slot) ?? `slot ${slot}`,
    /** Whether something worn there shows on a body. */
    showsWorn: (slot: number) => shown.has(slot),
    pieces: pieceSlots(cat?.pieces ?? 17),
    bonuses: bonusSlots(cat?.bonuses ?? 8),
  };
}
export type Names = ReturnType<typeof names>;

/** The names the editor shows besides its own catalog, and the item the window was opened
 *  from to make a new set (0 = none). */
export type State = { dbc: DbcNames; piece: number };

// ── The set's row ───────────────────────────────────────────────────────────────────────────────

export const { row, setRow, rowCtx } = mainRow<Extra>(SETS);

function pieceSlots(n: number): Slots {
  return {
    title: "Pieces",
    help: "The items that make up the set, in the order the tooltip lists them. Saving also sets each piece's own Set (what the server counts when a character wears them), and clears it on an item taken out.",
    n,
    cols: ["Item"],
    used: 1,
    full: `A set has at most ${n} pieces`,
    columns: [
      { heading: "Item", help: "A piece of the set. An item is in one set at a time: one that is in another set leaves it on Save.", fill: true },
      { heading: "Worn in", help: "Where the item is worn (set in the item editor)." },
      { heading: "Order", help: "Its place among the pieces in the tooltip." },
    ],
  };
}

function bonusSlots(n: number): Slots {
  return {
    title: "Bonuses",
    help: "What wearing several pieces gives: a spell that is on while that many are worn. Listed by how many pieces each needs, as the tooltip lists them.",
    n,
    cols: ["Spell", "Threshold"],
    used: 1,
    full: `A set has at most ${n} bonuses`,
    columns: [
      { heading: "Pieces", help: "How many pieces must be worn for this bonus." },
      { heading: "Spell", help: "The spell that is on the wearer while that many pieces are worn (an aura such as +armor, or a chance on hit).", least: 180 },
      { heading: "Tooltip", help: "What the tooltip says the bonus does: the spell's own description.", fill: true },
    ],
  };
}

/** The set's pieces, in order (slots with nothing picked left out). */
export const piecesOf = (r: Row, n: Names): number[] =>
  [...Array(n.pieces.n).keys()].map((i) => int(r, `Item${i + 1}`)).filter((entry) => entry !== 0);

/** Its bonuses (those with a spell) as the tooltip lists them: by how many pieces each needs. */
export const bonusesOf = (r: Row, n: Names): { pieces: number; spell: number }[] =>
  [...Array(n.bonuses.n).keys()]
    .map((i) => ({ pieces: int(r, `Threshold${i + 1}`), spell: int(r, `Spell${i + 1}`) }))
    .filter((b) => b.spell !== 0)
    .sort((a, b) => a.pieces - b.pieces);

/** "8 pieces". */
export const countText = (count: number) => (count === 1 ? "1 piece" : `${count} pieces`);
