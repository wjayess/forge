// The random suffix editor's part of the stand-in for forge (mock.ts): a few made-up
// suffixes over mock-enchants.ts's enchantments, and how they're read, saved, made and
// deleted. Only reached outside forge.

import { enchantNames } from "./mock-enchants";

type Cell = null | { u: number } | { s: string };
type WRow = [string, Cell][];

const STORED = 5;
const TABLE = "dbc:ItemRandomProperties";

/** A suffix's row: its id and name, then `Enchantment1`…. */
function suffixRow(id: number, name: string, enchants: number[]): WRow {
  const r: WRow = [["ID", { u: id }], ["InternalName", { s: name }]];
  for (let k = 1; k <= STORED; k++) r.push([`Enchantment${k}`, { u: enchants[k - 1] ?? 0 }]);
  r.push(["Name0", { s: name }]);
  for (let k = 1; k <= 7; k++) r.push([`Name${k}`, { s: "" }]);
  r.push(["NameFlags", { u: 4128894 }]);
  return r;
}

const suffixes = new Map<number, WRow>([
  [5, suffixRow(5, "of the Owl", [95, 96])],
  [6, suffixRow(6, "of the Bear", [98, 97])],
  [7, suffixRow(7, "of Strength", [68])],
]);
const cell = (r: WRow, col: string) => r.find((c) => c[0] === col)?.[1];
const nameOf = (r: WRow) => (cell(r, "Name0") as { s: string }).s;
const enchantsOf = (r: WRow) => r.filter(([c, v]) => /^Enchantment\d$/.test(c) && (v as { u: number }).u !== 0).map(([, v]) => (v as { u: number }).u);

/** `names.dbc`'s suffixes, each said by what it gives. */
export const suffixNames = (): [number, string][] =>
  [...suffixes].map(([id, r]) => {
    const said = enchantNames();
    const gives = enchantsOf(r).map((e) => said.find(([x]) => x === e)?.[1] ?? `enchantment ${e}`);
    return [id, gives.length ? `${nameOf(r)} · ${gives.join(", ")}` : nameOf(r)];
  });

function load(id: number) {
  const r = suffixes.get(id);
  if (!r) throw new Error(`there is no random suffix ${id}`);
  const used = id === 7 ? [] : [["item", 2209, "Kris (item 2209)"]];
  return {
    id,
    record: { parts: [{ table: TABLE, rows: [r] }], defaults: [[TABLE, suffixRow(0, "", [])]], limits: [] },
    users: used,
    users_total: used.length,
    sample: used.length ? ["Kris", "#1eff00"] : null,
  };
}

const catalog = () => ({ suffixes: [...suffixes].map(([id, r]) => [id, nameOf(r)]), enchants: 3 });

export const SUFFIX_TOPICS: Record<string, () => unknown> = { "suffix.catalog": catalog };

/** The calls the random suffix editor makes; `changed` says the list changed. */
export function suffixCall(fn: string, args: any, changed: () => void): { value: unknown } | null {
  switch (fn) {
    case "suffix.load":
      return { value: load(args.id) };
    case "suffix.save":
      suffixes.set(args.id, args.record.parts.find((p: any) => p.table === TABLE).rows[0]);
      console.info("forge (mock) history:", args.label);
      changed();
      return { value: { saved: true, record: load(args.id) } };
    case "suffix.next_id":
      return { value: Math.max(...suffixes.keys()) + 1 };
    case "suffix.add": {
      const id = Math.max(...suffixes.keys()) + 1;
      const like = suffixes.get(args.like);
      suffixes.set(id, suffixRow(id, String(args.name).trim(), like ? enchantsOf(like) : []));
      console.info("forge (mock) history:", `Add random suffix ${args.name} (${id})`);
      changed();
      return { value: id };
    }
    case "suffix.plan_delete": {
      const r = suffixes.get(args.id)!;
      return {
        value: {
          entry: args.id,
          name: nameOf(r),
          spawns: 0,
          blockers: [],
          fixable: args.id === 7 ? [] : ["Random suffixes of Kris (item 2209): this suffix will be removed."],
          always: ["its row of the client's suffix table, which the server reads too (1 row)"],
          notes: [],
          lists: [],
          quests: [],
        },
      };
    }
    case "suffix.delete":
      suffixes.delete(args.id);
      changed();
      return { value: true };
  }
  return null;
}
