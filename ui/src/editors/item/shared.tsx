// What every part of the item editor uses: what forge sends, the names ids are looked up in,
// and the rules item_template's numbers follow.

import { float, int, text } from "../../data/record";
import { TARGETS } from "../../data/targets";
import { DbcNames, LockNames } from "../../data/names";
import type { Ctx, RowCtx } from "../../editor/spec";
import { mainRow } from "../../editor/fields";
import { Lookup, Option, options } from "../../kit/boxes";
import { ListItem } from "../../kit/recordlist";
import type { Host } from "../../lists/attached";

export const T = "item_template";
export const LOCALES = "locales_item";

// ── What forge sends ────────────────────────────────────────────────────────────────────────────

type Pairs = [number, string][];
type Bits = [number, string][];
type Types = {
  classes: [number, string, Pairs][];
  slots: Pairs;
  qualities: [number, string, string][];
  bonding: Pairs;
  stats: Pairs;
  triggers: Pairs;
  schools: Pairs;
  flags: Bits;
  flag_help: string;
  extra_flags: Bits;
  bag_families: Pairs;
  materials: Pairs;
  sheaths: Pairs;
  foods: Pairs;
  ammo: Pairs;
  page_materials: Pairs;
  rep_ranks: Pairs;
  honor_ranks: Pairs;
  /** The "Worn in" values forge can show on a body (the worn preview). */
  shown_worn: number[];
};
export type Catalog = {
  /** entry, name, quality, class, subclass, slot, display, cooldown groups */
  items: [number, string, number, number, number, number, number, number[]][];
  /** item look id, icon */
  displays: Pairs;
  types: Types;
};

type Sources = {
  creatures: [number, string, string][];
  objects: Pairs;
  containers: Pairs;
  shared_lists: number[];
  vendors: Pairs;
  quests: [number, string, string][];
  more: string[];
};
export type Extra = { patch: number; effective: number | null; sources: Sources; objective_of: [number, string, string][] };
export type C = Ctx<Extra>;
export type RC = RowCtx<Extra>;

const NO_TYPES: Types = {
  classes: [], slots: [], qualities: [], bonding: [], stats: [], triggers: [], schools: [], flags: [], flag_help: "",
  extra_flags: [], bag_families: [], materials: [], sheaths: [], foods: [], ammo: [], page_materials: [], rep_ranks: [],
  honor_ranks: [], shown_worn: [],
};


export function names(cat: Catalog | undefined) {
  const t = cat?.types ?? NO_TYPES;
  const items = cat?.items ?? [];
  const quality = new Map(t.qualities.map(([q, n, color]) => [q, { name: n, color }]));
  const classes = new Map(t.classes.map(([c, n, subs]) => [c, { name: n, subs }]));
  const className = (c: number) => classes.get(c)?.name ?? `class ${c}`;
  const subName = (c: number, s: number) => classes.get(c)?.subs.find((x) => x[0] === s)?.[1];
  const slotName = (s: number) => t.slots.find((x) => x[0] === s)?.[1] ?? `slot ${s}`;
  /** "Weapon › Dagger" (the class alone when it has one subclass). */
  const kindName = (c: number, s: number) => {
    const subs = classes.get(c)?.subs ?? [];
    const sub = subName(c, s);
    return sub === undefined ? `${className(c)} › subclass ${s}` : subs.length > 1 ? `${className(c)} › ${sub}` : className(c);
  };
  /** "Plate", "Sword (two-hand)": the subclass when the class has several, else the class. */
  const kindShort = (c: number, s: number) => {
    const subs = classes.get(c)?.subs ?? [];
    const sub = subName(c, s);
    return sub !== undefined && subs.length > 1 ? sub : className(c);
  };
  const list: ListItem[] = items.map(([id, n, q, c, s, slot]) => {
    const kind = kindName(c, s);
    return { id, text: n || "(unnamed)", lc: n.toLowerCase(), color: quality.get(q)?.color, more: slot === 0 ? kind : `${kind} · ${slotName(slot)}` };
  });
  // A look reads as its icon and the first item using it.
  const user = new Map<number, string>();
  for (const [, n, , , , , d] of items) if (!user.has(d) && n) user.set(d, n);
  const icons = new Map(cat?.displays ?? []);
  const groups = new Map<number, [number, string][]>();
  for (const [e, n, , , , , , cats] of items) {
    for (const g of cats) {
      const l = groups.get(g) ?? [];
      if (l[l.length - 1]?.[0] !== e) l.push([e, n]);
      groups.set(g, l);
    }
  }
  return {
    t,
    list,
    items: new Lookup(items.map(([id, n]) => [id, n]), TARGETS.item),
    displays: new Lookup((cat?.displays ?? []).map(([id, icon]) => [id, user.has(id) ? `${icon} · ${user.get(id)}` : icon]), TARGETS.itemModel),
    groups: [...groups].sort((a, b) => a[0] - b[0]),
    quality,
    qualities: t.qualities.map(([value, label, color]) => ({ value, label, color })) as Option[],
    classOptions: t.classes.map(([value, label]) => ({ value, label })) as Option[],
    subs: (c: number) => options(classes.get(c)?.subs ?? []),
    className,
    kindShort,
    slotName,
    /** A look's icon (a file in the game's Interface\Icons). */
    icon: (display: number) => icons.get(display),
  };
}
export type Names = ReturnType<typeof names>;

/** The names the item editor shows besides its own catalog. */
export type State = { dbc: DbcNames; quests: Lookup; locks: LockNames; listNames: Map<string, string> };

// ── Rules ───────────────────────────────────────────────────────────────────────────────────────

export const { row, setRow } = mainRow<Extra>(T);

/** The item as the owner of its lists (contents, disenchant table, random suffixes). */
export function host(c: C, n: Names, st: State): Host {
  return {
    c,
    me: { kind: "item", id: c.loaded.id },
    name: text(row(c) ?? {}, "name") || `item ${c.loaded.id}`,
    noun: "item",
    items: n.items,
    listNames: st.listNames,
  };
}

export const DAMAGE_N = 5;

/** It's a weapon (or ammo), or has damage: Stats shows the Weapon section. */
export function isWeapon(c: C): boolean {
  const r = row(c);
  if (!r) return false;
  if ([2, 6].includes(int(r, "class"))) return true;
  for (let k = 1; k <= DAMAGE_N; k++) if (float(r, `dmg_min${k}`) !== 0 || float(r, `dmg_max${k}`) !== 0) return true;
  return false;
}
