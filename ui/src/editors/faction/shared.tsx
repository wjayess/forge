// What every part of the faction editor uses: what forge sends, the names ids are looked up
// in, which rows it edits (the ones the server uses), and what the numbers mean.

import { int, RecordData, Row, rows, rowsMut } from "../../data/record";
import { TARGETS } from "../../data/targets";
import type { FactionNames } from "../../data/names";
import type { Ctx, RowRef } from "../../editor/spec";
import { Lookup } from "../../kit/boxes";
import { ListItem } from "../../kit/recordlist";

export const FACTIONS = "faction";
export const LOCALES = "locales_faction";
export const TEMPLATES = "faction_template";
/** The client build VMaNGOS serves (1.12.1): a new row is for it. */
export const BUILD = 5875;

// ── What forge sends ────────────────────────────────────────────────────────────────────────────

/** Every faction: id, name, parent (0 = none), reputation list place (−1 = none), its templates. */
export type Catalog = [number, string, number, number, number[]][];

export type Extra = {
  /** The row of `faction` the server uses. */
  row: number;
  /** Its templates: [id, the row of `faction_template` the server uses, creatures, objects]. */
  templates: [number, number, number, number][];
  /** How many places the reputation list has. */
  slots: number;
};
export type C = Ctx<Extra>;

/** The names the editor shows besides its own catalog: how the world shows each template. */
export type State = { reactions: FactionNames };

export function names(cat: Catalog | undefined) {
  const all = cat ?? [];
  const byId = new Map(all.map(([id, name, parent, place, templates]) => [id, { name, parent, place, templates }]));
  const nameOf = (id: number) => byId.get(id)?.name || `Faction ${id}`;
  const items: ListItem[] = all.map(([id, name, parent, place]) => {
    const text = name || `Faction ${id}`;
    const more = [parent ? `Part of ${nameOf(parent)}` : "", place >= 0 ? "In the reputation list" : ""].filter((x) => x).join(" · ");
    return { id, text, lc: text.toLowerCase(), more: more || undefined };
  });
  /** Who has each reputation list place. */
  const places = new Map(all.filter(([, , , place]) => place >= 0).map(([id, , , place]) => [place, id]));
  return {
    items,
    byId,
    nameOf,
    factions: new Lookup(all.map(([id, name]) => [id, name]), TARGETS.faction),
    places,
  };
}
export type Names = ReturnType<typeof names>;

// ── The rows it edits ───────────────────────────────────────────────────────────────────────────

/** A row of `table` by its index in the record (rows are never taken out from under it). */
export function rowAt(rec: RecordData, table: string, at: number): RowRef | null {
  const row = rows(rec, table)[at];
  return row ? { table, row, write: (d, r) => void (rowsMut(d, table)[at] = r) } : null;
}

/** The faction's row the server uses. */
export const factionRef = (c: C) => rowAt(c.rec, FACTIONS, c.loaded.row);
export const factionRow = (c: C): Row | null => factionRef(c)?.row ?? null;

/** One template as the editor lists it: where its row is, and who names it (a new one: none). */
export type TemplateLine = { at: number; id: number; creatures: number; objects: number };

/** Its templates: the saved ones (each by the row the server uses), then new ones (id 0 until
 *  Save gives them one). */
export function templateLines(c: C): TemplateLine[] {
  const saved = c.loaded.templates.map(([id, at, creatures, objects]) => ({ at, id, creatures, objects }));
  const read = rows(c.loaded.record, TEMPLATES).length;
  const added = rows(c.rec, TEMPLATES)
    .map((r, at) => ({ at, id: int(r, "id"), creatures: 0, objects: 0 }))
    .filter((t) => t.at >= read);
  return [...saved, ...added];
}

/** The template shown on the Templates tab (`c.side.template`: its row), else the first. */
export function shownTemplate(c: C): TemplateLine | null {
  const lines = templateLines(c);
  return lines.find((t) => t.at === c.side.template) ?? lines[0] ?? null;
}

// ── What the numbers mean ───────────────────────────────────────────────────────────────────────

/** `faction_template`'s groups (`our_mask`, `friendly_mask`, `hostile_mask`). None = a creature
 *  that never starts a fight. */
export const GROUPS: [number, string][] = [
  [1, "Players"],
  [2, "Alliance"],
  [4, "Horde"],
  [8, "Monsters"],
];

/** `faction_flags` (VMaNGOS `FactionTemplateFlags`). */
export const TEMPLATE_FLAGS: [number, string][] = [
  [0x1, "Answers calls for help"],
  [0x2, "Warns enemies (low)"],
  [0x4, "Warns enemies (medium)"],
  [0x8, "Warns enemies (high)"],
  [0x10, "Looks for enemies (low)"],
  [0x20, "Looks for enemies (medium)"],
  [0x40, "Looks for enemies (high)"],
  [0x80, "Looks for friends (low)"],
  [0x100, "Looks for friends (medium)"],
  [0x200, "Looks for friends (high)"],
  [0x400, "Flees calls for help"],
  [0x800, "Helps players"],
  [0x1000, "Attacks PvP-flagged players"],
];

/** `reputation_flags` (VMaNGOS `FactionFlags`): how a starting standing shows in the list. */
export const REP_FLAGS: [number, string][] = [
  [0x1, "Shown"],
  [0x2, "At war"],
  [0x4, "Hidden"],
  [0x8, "Always hidden"],
  [0x10, "Never at war"],
  [0x20, "Inactive"],
];

/** The standing ranks, by the points each starts at. */
const RANKS: [number, string][] = [
  [-42000, "Hated"],
  [-6000, "Hostile"],
  [-3000, "Unfriendly"],
  [0, "Neutral"],
  [3000, "Friendly"],
  [9000, "Honored"],
  [21000, "Revered"],
  [42000, "Exalted"],
];

/** "Friendly (+1500)": the rank a standing is in, and how far into it. */
export function rankText(points: number): string {
  const [from, name] = [...RANKS].reverse().find(([at]) => points >= at) ?? RANKS[0];
  const past = points - from;
  return past === 0 ? name : `${name} (+${past})`;
}

/** The first reputation list place no other faction has (−1: the list is full). */
export function freePlace(c: C, n: Names): number {
  for (let p = 0; p < c.loaded.slots; p++) {
    const who = n.places.get(p);
    if (who === undefined || who === c.loaded.id) return p;
  }
  return -1;
}
