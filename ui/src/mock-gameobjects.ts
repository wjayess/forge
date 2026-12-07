// The gameobject editor's part of the stand-in for forge (mock.ts): three made-up objects (a
// chest with loot and a lock, a quest giver with a gossip menu, a lever whose use starts an
// event), their type data and the names the editor looks up. Only reached outside forge.

type Cell = null | { i: number } | { u: number } | { f: number } | { s: string };
type WRow = [string, Cell][];

function go(entry: number, name: string, type: number, display: number, set: Record<string, number>): WRow {
  const r: WRow = [["entry", { u: entry }], ["patch", { u: 0 }], ["type", { u: type }], ["displayId", { u: display }], ["name", { s: name }], ["icon", { s: "" }], ["faction", { u: set.faction ?? 0 }], ["flags", { u: set.flags ?? 0 }], ["size", { f: 1 }]];
  for (let k = 0; k < 24; k++) r.push([`data${k}`, { i: set[`data${k}`] ?? 0 }]);
  r.push(["mingold", { u: set.mingold ?? 0 }], ["maxgold", { u: set.maxgold ?? 0 }], ["script_name", { s: "" }]);
  return r;
}
const objects = new Map<number, WRow>([
  [2843, go(2843, "Battered Chest", 3, 10, { data0: 57, data1: 2843, flags: 4, mingold: 50, maxgold: 200 })],
  [31, go(31, "Old Lion Statue", 2, 23, { data3: 1290 })],
  [300, go(300, "Rusty Lever", 10, 21, { data2: 77 })],
]);
const TYPES = {
  types: [
    { type: 0, name: "Door", about: "Opens and closes.", fields: [[0, "Starts open", "bool", "Whether it starts open", false], [1, "Lock", "lock", "What opens it", false], [2, "Closes after", "autoclose", "Seconds before it closes again", false]], loot: null, gossip: null },
    { type: 2, name: "Quest giver", about: "Gives and takes quests.", fields: [[0, "Lock", "lock", "What opens it", false], [3, "Gossip menu", "gossip", "Its gossip menu", false], [1, "Quest list", "num", "Not read by the server", true]], loot: null, gossip: "data3" },
    { type: 3, name: "Chest", about: "Looted for items.", fields: [[0, "Lock", "lock", "What opens it", false], [1, "Loot", "loot", "Its loot table", false], [2, "Refills after", "secs", "Seconds before it fills again", false], [8, "Needs quest", "quest", "Only usable on this quest", false], [4, "Min opens", "num", "Fewest times it can be opened", true]], loot: "data1", gossip: null },
    { type: 5, name: "Generic", about: "Just there.", fields: [], loot: null, gossip: null },
    { type: 10, name: "Goober", about: "Casts a spell or starts an event when used.", fields: [[0, "Lock", "lock", "What opens it", false], [10, "Spell", "spell", "Cast when used", false], [2, "Event", "event", "Event started", false], [19, "Gossip menu", "gossip", "Its gossip menu", true]], loot: null, gossip: "data19" },
  ],
  flags: [[1, "In use"], [2, "Locked"], [4, "Quest only"], [16, "Not selectable"]],
  flag_help: "Flags that change how it works.",
};

export const goCatalog = () => ({
  objects: [...objects].map(([e, r]) => [e, (r[4][1] as { s: string }).s, (r[2][1] as { u: number }).u, (r[3][1] as { u: number }).u]),
  types: TYPES,
});

const menuRows: WRow[] = [[["entry", { u: 1290 }], ["text_id", { u: 820 }], ["condition_id", { u: 0 }], ["script_id", { u: 0 }]]];
const optRows: WRow[] = [[["menu_id", { u: 1290 }], ["id", { u: 0 }], ["option_icon", { u: 0 }], ["option_text", { s: "Tell me about the lion." }], ["option_broadcast_text", { u: 0 }], ["box_broadcast_text", { u: 0 }], ["option_id", { u: 1 }], ["npc_option_npcflag", { u: 1 }], ["action_menu_id", { i: -1 }], ["action_poi_id", { u: 0 }], ["action_script_id", { u: 0 }], ["condition_id", { u: 0 }]]];
const npcText = (id: number, bt: number): WRow => [["ID", { u: id }], ...[0, 1, 2, 3, 4, 5, 6, 7].flatMap((k): [string, Cell][] => [[`BroadcastTextID${k}`, { u: k === 0 ? bt : 0 }], [`Probability${k}`, { f: k === 0 ? 1 : 0 }]])];
const bt = (e: number, m: string): WRow => [["entry", { u: e }], ["male_text", { s: m }], ["female_text", { s: m }]];
const btLoc = (e: number): WRow => [["entry", { u: e }], ...[1, 2, 3, 4, 5, 6, 7, 8].flatMap((n): [string, Cell][] => [[`male_text_loc${n}`, { s: "" }], [`female_text_loc${n}`, { s: "" }]])];
const optLoc: WRow = [["menu_id", { u: 0 }], ["id", { u: 0 }], ...[1, 2, 3, 4, 5, 6, 7, 8].flatMap((n): [string, Cell][] => [[`option_text_loc${n}`, { s: "" }], [`box_text_loc${n}`, { s: "" }]])];
const goLoot: WRow[] = [[["entry", { u: 2843 }], ["item", { u: 2209 }], ["ChanceOrQuestChance", { f: 12 }], ["groupid", { u: 0 }], ["mincountOrRef", { i: 1 }], ["maxcount", { u: 1 }], ["condition_id", { u: 0 }], ["patch_min", { u: 0 }], ["patch_max", { u: 10 }]]];

function load(id: number) {
  const r = objects.get(id);
  if (!r) throw new Error(`there is no gameobject ${id}`);
  return {
    id,
    patch: 10,
    effective: 0,
    starts: id === 31 ? [176] : [],
    ends: id === 31 ? [176] : [],
    quest_use: { loot: { 2843: [[5498, "Small Lustrous Pearl"]] }, objective_of: [] },
    objective_of: [],
    record: {
      parts: [{ table: "gameobject_template", rows: [r] }, { table: "locales_gameobject", rows: [] }],
      defaults: [["gameobject_template", go(0, "", 0, 0, {})], ["locales_gameobject", [["entry", { u: 0 }], ...[1, 2, 3, 4, 5, 6, 7, 8].map((n): [string, Cell] => [`name_loc${n}`, { s: "" }])]]],
      limits: [["gameobject_template", "mingold", 0, 4294967295], ["gameobject_template", "maxgold", 0, 4294967295]],
    },
  };
}

export function goCall(fn: string, args: any): { value: unknown } | null {
  switch (fn) {
    case "gameobject.load":
      return { value: load(args.id) };
    case "gameobject.save": {
      objects.set(args.id, args.record.parts.find((p: any) => p.table === "gameobject_template").rows[args.row]);
      console.info("forge (mock) history:", args.label, args.lists, args.lock);
      return { value: { saved: true, record: load(args.id) } };
    }
    case "gameobject.next_id":
      return { value: Math.max(...objects.keys()) + 1 };
    case "gameobject.plan_delete":
      return { value: { entry: args.id, name: "Battered Chest", spawns: 12, blockers: ["Condition 900 checks for it."], fixable: ["Use objective for Quest Use it (11): this objective will be removed."], always: ["its 12 spawns in the world, with their own rows (12 rows in all)", "its template rows (1 row)"], notes: [], lists: [], quests: [] } };
    case "spawn.count":
      return { value: args.entry === 2843 ? 12 : 0 };
    case "list.load":
      if (args.kind === "go_loot") {
        return { value: { kind: "go_loot", id: args.id, record: { parts: [{ table: "gameobject_loot_template", rows: args.id === 2843 ? goLoot : [] }], defaults: [["gameobject_loot_template", goLoot[0]]], limits: [] }, users: [{ kind: "object", id: 2843, name: "Battered Chest", text: "Battered Chest (object 2843)" }], references: [] } };
      }
      if (args.kind === "gossip") {
        const have = args.id === 1290;
        return {
          value: {
            kind: "gossip",
            id: args.id,
            record: {
              parts: [
                { table: "gossip_menu", rows: have ? menuRows : [] },
                { table: "gossip_menu_option", rows: have ? optRows : [] },
                { table: "locales_gossip_menu_option", rows: [] },
                { table: "npc_text", rows: have ? [npcText(820, 5000)] : [] },
                { table: "broadcast_text", rows: have ? [bt(5000, "The lion watches over Stormwind, $c.")] : [] },
                { table: "locales_broadcast_text", rows: [] },
              ],
              defaults: [["gossip_menu", menuRows[0]], ["gossip_menu_option", optRows[0]], ["locales_gossip_menu_option", optLoc], ["npc_text", npcText(0, 0)], ["broadcast_text", bt(0, "")], ["locales_broadcast_text", btLoc(0)]],
              limits: [],
            },
            users: [{ kind: "object", id: 31, name: "Old Lion Statue", text: "Old Lion Statue (object 31)" }],
            references: [],
            gossip: {
              conditions: {}, text_others: {}, broadcast_others: { 5000: 2 }, poi: {}, next_text: 900000, next_broadcast: 900000,
              icons: [[0, "Chat"], [1, "Vendor"], [2, "Taxi"]],
              actions: [[1, "Talk", 1, 0], [3, "Sell", 128, 1]],
              npc_flags: [[1, "Gossip"], [128, "Vendor"]],
            },
          },
        };
      }
      return null;
  }
  return null;
}

export const GO_TOPICS: Record<string, () => unknown> = {
  "gameobject.catalog": goCatalog,
  "names.items": () => [[2209, "Kris"], [5498, "Small Lustrous Pearl"], [1931, "Huge Gnoll Claw"], [2236, "Militia Hammer"], [2237, "Patrol Boots"], [1307, "Gold Pickup Schedule"]],
  "names.go_displays": () => [[10, "Chest02 · Battered Chest"], [23, "LionStatue · Old Lion Statue"]],
  "names.factions": () => [[0, "None", "Friendly", "#00ff00", 0], [11, "Stormwind", "Friendly", "#00ff00", 72], [12, "Stormwind", "Friendly", "#00ff00", 72], [14, "Monster", "Hostile", "#ff0000", 0]],
};
