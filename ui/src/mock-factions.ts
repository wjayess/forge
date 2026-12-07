// The faction editor's part of the stand-in for forge (mock.ts): two made-up factions (one in
// the reputation list with two templates, one without), and how they're read and saved. Only
// reached outside forge.

type Cell = null | { i: number } | { u: number } | { s: string };
type WRow = [string, Cell][];

function faction(id: number, build: number, name: string, place: number, parent: number, set: Record<string, number> = {}): WRow {
  const r: WRow = [["id", { u: id }], ["build", { u: build }], ["reputation_list_id", { i: place }]];
  for (const p of ["base_rep_race_mask", "base_rep_class_mask", "base_rep_value", "reputation_flags"]) {
    for (let k = 1; k <= 4; k++) r.push([`${p}${k}`, p === "base_rep_value" ? { i: set[`${p}${k}`] ?? 0 } : { u: set[`${p}${k}`] ?? 0 }]);
  }
  r.push(["team", { u: parent }], ["name", { s: name }], ["description", { s: "" }]);
  return r;
}
function template(id: number, of: number, set: Record<string, number> = {}): WRow {
  const r: WRow = [["id", { u: id }], ["build", { u: 4222 }], ["faction_id", { u: of }]];
  for (const c of ["faction_flags", "our_mask", "friendly_mask", "hostile_mask"]) r.push([c, { u: set[c] ?? 0 }]);
  for (const p of ["enemy_faction", "friend_faction"]) for (let k = 1; k <= 4; k++) r.push([`${p}${k}`, { u: set[`${p}${k}`] ?? 0 }]);
  return r;
}
const locales = (id: number): WRow => [["entry", { u: id }], ...[1, 2, 3, 4, 5, 6].flatMap((n): [string, Cell][] => [[`name_loc${n}`, { s: "" }], [`description_loc${n}`, { s: "" }]])];

const factions = new Map<number, { rows: WRow[]; templates: WRow[]; used: Record<number, [number, number]> }>([
  [
    72,
    {
      rows: [faction(72, 4222, "Stormwind", 19, 469, { base_rep_race_mask1: 76, base_rep_value1: 3100, reputation_flags1: 17, base_rep_race_mask2: 178, base_rep_value2: -42000, reputation_flags2: 6 })],
      templates: [template(11, 72, { our_mask: 3, friendly_mask: 2, hostile_mask: 12, faction_flags: 2081 }), template(12, 72, { our_mask: 2, friendly_mask: 2, hostile_mask: 4, friend_faction1: 72 })],
      used: { 11: [230, 4], 12: [12, 0] },
    },
  ],
  [469, { rows: [faction(469, 4222, "Alliance", -1, 0)], templates: [], used: {} }],
]);
const nameOf = (rows: WRow[]) => (rows[0].find((c) => c[0] === "name")![1] as { s: string }).s;
const placeOf = (rows: WRow[]) => (rows[0].find((c) => c[0] === "reputation_list_id")![1] as { i: number }).i;
const parentOf = (rows: WRow[]) => (rows[0].find((c) => c[0] === "team")![1] as { u: number }).u;
const idOf = (r: WRow) => (r[0][1] as { u: number }).u;

export const factionCatalog = () => [...factions].map(([id, f]) => [id, nameOf(f.rows), parentOf(f.rows), placeOf(f.rows), f.templates.map(idOf)]);

function load(id: number) {
  const f = factions.get(id);
  if (!f) throw new Error(`there is no faction ${id}`);
  return {
    id,
    row: 0,
    slots: 64,
    templates: f.templates.map((t, i) => [idOf(t), i, ...(f.used[idOf(t)] ?? [0, 0])]),
    record: {
      parts: [{ table: "faction", rows: f.rows }, { table: "locales_faction", rows: [] }, { table: "faction_template", rows: f.templates }],
      defaults: [["faction", faction(0, 5875, "", -1, 0)], ["locales_faction", locales(0)], ["faction_template", template(0, 0)]],
      limits: [["faction", "reputation_list_id", -8388608, 8388607]],
    },
  };
}

/** The calls the faction editor makes; `changed` says the list changed (a save or an add). */
export function factionCall(fn: string, args: any, changed: () => void): { value: unknown } | null {
  switch (fn) {
    case "faction.load":
      return { value: load(args.id) };
    case "faction.save": {
      const f = factions.get(args.id)!;
      const rows = (t: string): WRow[] => args.record.parts.find((p: any) => p.table === t)?.rows ?? [];
      let next = Math.max(...[...factions.values()].flatMap((x) => x.templates.map(idOf)), 0) + 1;
      f.rows = rows("faction");
      f.templates = rows("faction_template").map((t) => (idOf(t) === 0 ? t.map(([c, v]): [string, Cell] => [c, c === "id" ? { u: next++ } : v]) : t));
      console.info("forge (mock) history:", args.label);
      changed();
      return { value: { saved: true, record: load(args.id) } };
    }
    case "faction.next_id":
      return { value: Math.max(...factions.keys()) + 1 };
    case "faction.add": {
      const id = Math.max(...factions.keys()) + 1;
      factions.set(id, { rows: [faction(id, 5875, args.name, args.reputation ? 20 : -1, args.parent)], templates: [template(1700, id)], used: {} });
      changed();
      return { value: id };
    }
  }
  return null;
}

export const FACTION_TOPICS: Record<string, () => unknown> = {
  "faction.catalog": factionCatalog,
};
