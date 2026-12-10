// The enchantment editor's part of the stand-in for forge (mock.ts): a few made-up
// enchantments, and how they're read, saved, made and deleted. Only reached outside forge.

type Cell = null | { u: number } | { s: string };
type WRow = [string, Cell][];

const EFFECTS = 3;
const TABLE = "dbc:SpellItemEnchantment";

/** One effect: its kind, amount and what it acts on. */
type Effect = [kind: number, amount: number, arg: number];

/** An enchantment's row: its id, its effects, its tooltip line, its glow. */
function enchantRow(id: number, name: string, effects: Effect[], glow = 0): WRow {
  const r: WRow = [["ID", { u: id }]];
  const column = (prefix: string, at: number) => {
    for (let k = 1; k <= EFFECTS; k++) r.push([`${prefix}${k}`, { u: effects[k - 1]?.[at] ?? 0 }]);
  };
  column("Effect", 0);
  column("Amount", 1);
  column("AmountMax", 1);
  column("Arg", 2);
  r.push(["Name0", { s: name }]);
  for (let k = 1; k <= 7; k++) r.push([`Name${k}`, { s: "" }]);
  r.push(["NameFlags", { u: 4128894 }], ["ItemVisual", { u: glow }], ["Flags", { u: 0 }]);
  return r;
}

const enchants = new Map<number, WRow>([
  [13, enchantRow(13, "Sharpened +3", [[2, 3, 0]])],
  [15, enchantRow(15, "Reinforced Armor +8", [[4, 8, 0]])],
  [68, enchantRow(68, "+1 Strength", [[5, 1, 4]])],
  [95, enchantRow(95, "+3 Intellect", [[3, 0, 133]])],
  [96, enchantRow(96, "+3 Spirit", [[3, 0, 133]])],
  [97, enchantRow(97, "+3 Stamina", [[5, 3, 7]])],
  [98, enchantRow(98, "+3 Strength", [[5, 3, 4]])],
  [803, enchantRow(803, "Fiery Weapon", [[1, 0, 133]], 25)],
]);
const cell = (r: WRow, col: string) => r.find((c) => c[0] === col)?.[1];
const nameOf = (r: WRow) => (cell(r, "Name0") as { s: string }).s;

/** `names.dbc`'s enchantments: id, its tooltip line. */
export const enchantNames = (): [number, string][] => [...enchants].map(([id, r]) => [id, nameOf(r)]);
/** `names.dbc`'s glows. */
export const GLOWS: [number, string][] = [[25, "RedFlame_Low"], [26, "PoisonDrip"]];

/** What gives each (made up: the stand-in's suffixes and a spell). */
const GIVEN: Record<number, [string, number, string][]> = {
  95: [["random suffix", 5, "Random suffix of the Owl (5)"]],
  96: [["random suffix", 5, "Random suffix of the Owl (5)"]],
  803: [["spell", 133, "Spell Enchant Weapon - Fiery Weapon (133)"]],
};

function load(id: number) {
  const r = enchants.get(id);
  if (!r) throw new Error(`there is no enchantment ${id}`);
  return { id, record: { parts: [{ table: TABLE, rows: [r] }], defaults: [[TABLE, enchantRow(0, "", [])]], limits: [] }, users: GIVEN[id] ?? [] };
}

const catalog = () => ({ enchants: enchantNames(), effects: EFFECTS });

export const ENCHANT_TOPICS: Record<string, () => unknown> = { "enchant.catalog": catalog };

/** The calls the enchantment editor makes; `changed` says the list changed. */
export function enchantCall(fn: string, args: any, changed: () => void): { value: unknown } | null {
  switch (fn) {
    case "enchant.load":
      return { value: load(args.id) };
    case "enchant.save":
      enchants.set(args.id, args.record.parts.find((p: any) => p.table === TABLE).rows[0]);
      console.info("forge (mock) history:", args.label);
      changed();
      return { value: { saved: true, record: load(args.id) } };
    case "enchant.next_id":
      return { value: Math.max(...enchants.keys()) + 1 };
    case "enchant.add": {
      const id = Math.max(...enchants.keys()) + 1;
      const like = enchants.get(args.like);
      const row = like ? (JSON.parse(JSON.stringify(like)) as WRow) : enchantRow(id, "", []);
      for (const c of row) {
        if (c[0] === "ID") c[1] = { u: id };
        if (c[0] === "Name0") c[1] = { s: String(args.name).trim() };
      }
      enchants.set(id, row);
      console.info("forge (mock) history:", `Add enchantment ${args.name} (${id})`);
      changed();
      return { value: id };
    }
    case "enchant.plan_delete": {
      const given = GIVEN[args.id] ?? [];
      const lines = (kind: string, said: (line: string) => string) => given.filter(([k]) => k === kind).map(([, , line]) => said(line));
      return {
        value: {
          entry: args.id,
          name: nameOf(enchants.get(args.id)!),
          spawns: 0,
          blockers: lines("spell", (line) => `${line} puts it on an item (give the spell's effect another enchantment first).`),
          fixable: lines("random suffix", (line) => `${line}: this enchantment will be removed.`),
          always: ["its row of the client's enchantment table, which the server reads too (1 row)"],
          notes: [],
          lists: [],
          quests: [],
        },
      };
    }
    case "enchant.delete":
      enchants.delete(args.id);
      changed();
      return { value: true };
  }
  return null;
}
