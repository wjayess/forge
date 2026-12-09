// The creature editor's part of the stand-in for forge (mock.ts): two made-up creatures (Hogger
// with kill loot, weapons, a spell list, AI events and a reputation row; a vendor and trainer
// with a gossip menu) and the names the editor looks up. Only reached outside forge.

type Cell = null | { i: number } | { u: number } | { f: number } | { s: string };
type WRow = [string, Cell][];

const INTS = [
  "level_min", "level_max", "faction", "npc_flags", "rank", "type", "pet_family", "unit_class", "civilian", "racial_leader",
  "display_id1", "display_id2", "display_id3", "display_id4", "display_probability1", "display_probability2", "display_probability3", "display_probability4",
  "display_total_probability", "mount_display_id", "equipment_id", "loot_id", "pickpocket_loot_id", "skinning_loot_id", "gossip_menu_id",
  "gold_min", "gold_max", "damage_school", "base_attack_time", "ranged_attack_time", "school_immune_mask", "mechanic_immune_mask",
  "pet_spell_list_id", "spawn_spell_id", "totem_spell_id", "movement_type", "inhabit_type",
  "holy_res", "fire_res", "nature_res", "frost_res", "shadow_res", "arcane_res",
  "vendor_id", "trainer_id", "trainer_type", "trainer_class", "trainer_race", "trainer_spell", "spell_list_id",
];
const FLOATS = [
  "display_scale1", "display_scale2", "display_scale3", "display_scale4", "health_multiplier", "mana_multiplier", "armor_multiplier",
  "damage_multiplier", "damage_variance", "xp_multiplier", "speed_walk", "speed_run", "detection_range", "call_for_help_range", "leash_range",
];

function creature(entry: number, name: string, subname: string, set: Record<string, number>): WRow {
  const r: WRow = [["entry", { u: entry }], ["patch", { u: 0 }], ["name", { s: name }], ["subname", { s: subname }]];
  for (const c of INTS) r.push([c, { i: set[c] ?? 0 }]);
  for (const c of FLOATS) r.push([c, { f: set[c] ?? (c.startsWith("display_scale") ? 0 : 1) }]);
  r.push(["auras", { s: "" }], ["ai_name", { s: "" }], ["script_name", { s: "" }]);
  return r;
}
const creatures = new Map<number, WRow>([
  [448, creature(448, "Hogger", "", { level_min: 11, level_max: 11, faction: 14, rank: 1, type: 7, unit_class: 1, health_multiplier: 3, damage_multiplier: 1.7, damage_variance: 0.14, display_id1: 384, display_probability1: 100, display_id2: 3346, display_probability2: 50, display_total_probability: 150, equipment_id: 448, loot_id: 448, spell_list_id: 4480, skinning_loot_id: 0, gold_min: 120, gold_max: 400, base_attack_time: 2000, ranged_attack_time: 2000, inhabit_type: 3, speed_walk: 1, speed_run: 1.14286 })],
  [1286, creature(1286, "Edna Mullby", "Trade Supplies", { level_min: 30, level_max: 30, faction: 12, type: 7, unit_class: 1, display_id1: 3346, display_probability1: 100, display_total_probability: 100, npc_flags: 1 | 4 | 16, trainer_type: 2, gossip_menu_id: 1290, civilian: 1, base_attack_time: 2000, ranged_attack_time: 2000, inhabit_type: 3 })],
]);
const rep: WRow = [["creature_id", { u: 448 }], ["RewOnKillRepFaction1", { i: 72 }], ["RewOnKillRepFaction2", { i: 0 }], ["MaxStanding1", { u: 4 }], ["MaxStanding2", { u: 0 }], ["IsTeamAward1", { u: 0 }], ["IsTeamAward2", { u: 0 }], ["RewOnKillRepValue1", { i: 25 }], ["RewOnKillRepValue2", { i: 0 }], ["patch", { u: 0 }]];
const locale: WRow = [["entry", { u: 0 }], ...[1, 2, 3, 4, 5, 6, 7, 8].flatMap((n): [string, Cell][] => [[`name_loc${n}`, { s: "" }], [`subname_loc${n}`, { s: "" }]])];

const str = (r: WRow, c: string) => ((r.find(([k]) => k === c)?.[1] as { s: string }) ?? { s: "" }).s;
const num = (r: WRow, c: string) => {
  const v = r.find(([k]) => k === c)?.[1] as any;
  return v ? (v.i ?? v.u ?? v.f ?? 0) : 0;
};

/** creature.stats: each class's base by a rough curve (the real one is the server's table)
 *  and the usual multipliers by level. */
function stats() {
  const levels = Array.from({ length: 63 }, (_, i) => i + 1);
  const base = [1, 2, 4, 8].flatMap((cls) => levels.map((l) => [cls, l, Math.round(40 + l * l * 0.83), cls === 2 || cls === 8 ? 60 + l * 40 : 0, l * 58, 1.5 + l * 2, 1 + l * 1.8]));
  const per = (f: (level: number) => number) => levels.map(f);
  return {
    base,
    usual: {
      normal: { health: per((l) => (l <= 20 ? 1 : l <= 25 ? 1.02 : Math.min(1.35, 1.05 + Math.floor((l - 26) / 5) * 0.05))), damage: per(() => 1) },
      elite: { health: per(() => 3), damage: per((l) => (l < 38 ? 1.7 : Math.min(5, Math.round((1.7 + (l - 37) * 0.1) * 100) / 100))) },
      leader: [300, 15],
    },
  };
}

export const creatureCatalog = () => ({
  creatures: [...creatures].map(([e, r]) => [e, str(r, "name"), str(r, "subname"), num(r, "level_min"), num(r, "level_max"), num(r, "rank"), num(r, "type")]),
});

function load(id: number) {
  const r = creatures.get(id);
  if (!r) throw new Error(`there is no creature ${id}`);
  return {
    id,
    patch: 10,
    effective: 0,
    starts: id === 448 ? [] : [],
    ends: id === 448 ? [176] : [],
    objective_of: id === 448 ? [[176, "Wanted: Hogger", "Kill"]] : [],
    record: {
      parts: [
        { table: "creature_template", rows: [r] },
        { table: "locales_creature", rows: [] },
        { table: "creature_onkill_reputation", rows: id === 448 ? [rep] : [] },
      ],
      defaults: [["creature_template", creature(0, "", "", {})], ["locales_creature", locale], ["creature_onkill_reputation", rep.map(([k, v]): [string, Cell] => [k, k.startsWith("RewOnKill") || k === "creature_id" ? { i: 0 } : v])]],
      limits: [["creature_template", "level_min", 1, 255], ["creature_template", "level_max", 1, 255]],
    },
  };
}

const lootRow = (entry: number, item: number, chance: number, cond = 0): WRow => [["entry", { u: entry }], ["item", { u: item }], ["ChanceOrQuestChance", { f: chance }], ["groupid", { u: 0 }], ["mincountOrRef", { i: 1 }], ["maxcount", { u: 1 }], ["condition_id", { u: cond }], ["patch_min", { u: 0 }], ["patch_max", { u: 10 }]];
const LOOT_TABLE: Record<string, string> = { loot: "creature_loot_template", pickpocket: "pickpocketing_loot_template", skinning: "skinning_loot_template" };
const equip = (entry: number, a: number, b: number, c: number): WRow => [["entry", { u: entry }], ["probability", { u: 100 }], ["item1", { u: a }], ["item2", { u: b }], ["item3", { u: c }]];
const vendorRow = (entry: number, item: number, slot: number, stock = 0, restock = 0): WRow => [["entry", { u: entry }], ["item", { u: item }], ["maxcount", { u: stock }], ["incrtime", { u: restock }], ["slot", { u: slot }], ["condition_id", { u: 0 }], ["patch_min", { u: 0 }], ["patch_max", { u: 10 }]];
const trainerRow = (entry: number, spell: number, cost: number, level: number, skill = 0, value = 0): WRow => [["entry", { u: entry }], ["spell", { u: spell }], ["spellcost", { u: cost }], ["reqskill", { u: skill }], ["reqskillvalue", { u: value }], ["reqlevel", { u: level }], ["build_min", { u: 0 }], ["build_max", { u: 5875 }]];
const SLOT = ["spellId", "probability", "castTarget", "targetParam1", "targetParam2", "castFlags", "delayInitialMin", "delayInitialMax", "delayRepeatMin", "delayRepeatMax", "scriptId"];
/** A creature_spells row: `spells` = each slot's values in SLOT's order. */
const spellsRow = (entry: number, name: string, spells: number[][]): WRow => [
  ["entry", { u: entry }],
  ["name", { s: name }],
  ...[1, 2, 3, 4, 5, 6, 7, 8].flatMap((k) => SLOT.map((c, i): [string, Cell] => [`${c}_${k}`, { u: spells[k - 1]?.[i] ?? 0 }])),
];
const aiRow = (id: number, creature: number, type: number, params: number[], flags: number, script: number, comment: string, cond = 0): WRow => [
  ["id", { u: id }], ["creature_id", { u: creature }], ["condition_id", { u: cond }], ["event_type", { u: type }], ["event_inverse_phase_mask", { u: 0 }], ["event_chance", { u: 100 }], ["event_flags", { u: flags }],
  ...[1, 2, 3, 4].map((k): [string, Cell] => [`event_param${k}`, { i: params[k - 1] ?? 0 }]),
  ["action1_script", { u: script }], ["action2_script", { u: 0 }], ["action3_script", { u: 0 }], ["comment", { s: comment }],
];
/** The other lists a creature has: kind → its table, a blank row, and its rows by id. */
const OTHER: Record<string, { table: string; blank: WRow; rows(id: number): WRow[]; users?(id: number): unknown[] }> = {
  vendor: { table: "npc_vendor", blank: vendorRow(0, 0, 0), rows: (id) => (id === 1286 ? [vendorRow(1286, 2209, 0), vendorRow(1286, 1307, 1, 2, 3600)] : id === 99 ? [vendorRow(99, 2207, 0)] : []) },
  vendor_template: { table: "npc_vendor_template", blank: vendorRow(0, 0, 0), rows: (id) => (id === 70 ? [vendorRow(70, 2207, 0), vendorRow(70, 2209, 1)] : []), users: (id) => (id === 70 ? [morgaine, { kind: "creature", id: 100, name: "Gruff Swiftbite", text: "Gruff Swiftbite (creature 100)" }] : []) },
  trainer: { table: "npc_trainer", blank: trainerRow(0, 0, 0, 0), rows: (id) => (id === 1286 ? [trainerRow(1286, 2018, 100, 5), trainerRow(1286, 3100, 500, 10, 164, 50)] : []) },
  trainer_template: { table: "npc_trainer_template", blank: trainerRow(0, 0, 0, 0), rows: (id) => (id === 80 ? [trainerRow(80, 2018, 100, 5)] : []), users: (id) => (id === 80 ? [morgaine] : []) },
  spells: { table: "creature_spells", blank: spellsRow(0, "", []), rows: (id) => (id === 4480 ? [spellsRow(4480, "Hogger", [[6016, 100, 1, 0, 0, 0, 5, 10, 12, 18, 0], [8599, 100, 0, 0, 0, 0x2, 0, 0, 120, 120, 44801]])] : id === 990 ? [spellsRow(990, "Morgaine the Sly", [[2018, 80, 4, 0, 0, 0, 1, 3, 8, 12, 0]])] : []), users: (id) => (id === 4480 ? [hogger] : id === 990 ? [morgaine] : []) },
  ai_events: { table: "creature_ai_events", blank: aiRow(0, 0, 0, [], 0, 0, ""), rows: (id) => (id === 448 ? [aiRow(44801, 448, 2, [30, 0, 0, 0], 0, 44801, "Hogger - Enrage at 30% HP", 5), aiRow(44802, 448, 4, [], 0, 44802, "Hogger - Yell on Aggro")] : []) },
};
const INDEX: Record<string, unknown[]> = {
  vendor: [[99, 1, 1, "Morgaine the Sly", "morgaine the sly"]],
  vendor_template: [[70, 2, 2, "Morgaine the Sly", "morgaine the sly gruff swiftbite"]],
  trainer: [],
  trainer_template: [[80, 1, 1, "Morgaine the Sly", "morgaine the sly"]],
  spells: [[990, 1, 1, "Morgaine the Sly", "morgaine the sly"]],
};
const morgaine = { kind: "creature", id: 99, name: "Morgaine the Sly", text: "Morgaine the Sly (creature 99)" };
const hogger = { kind: "creature", id: 448, name: "Hogger", text: "Hogger (creature 448)" };

export function creatureCall(fn: string, args: any): { value: unknown } | null {
  switch (fn) {
    case "creature.load":
      return { value: load(args.id) };
    case "creature.save": {
      creatures.set(args.id, args.record.parts.find((p: any) => p.table === "creature_template").rows[args.row]);
      console.info("forge (mock) history:", args.label, args.lists);
      return { value: { saved: true, record: load(args.id) } };
    }
    case "creature.stats":
      return { value: stats() };
    case "creature.next_id":
      return { value: Math.max(...creatures.keys()) + 1 };
    case "creature.add": {
      const id = Math.max(...creatures.keys()) + 1;
      creatures.set(id, creature(id, args.name, args.subname ?? "", { level_min: args.level_min, level_max: args.level_max, faction: args.faction, display_id1: args.display, display_probability1: 100, display_total_probability: 100, unit_class: args.class, rank: args.rank, type: args.type, health_multiplier: args.health_multiplier, damage_multiplier: args.damage_multiplier, damage_variance: 0.14, base_attack_time: 2000 }));
      return { value: id };
    }
    case "creature.plan_delete":
      return { value: { entry: args.id, name: str(creatures.get(args.id) ?? [], "name"), spawns: args.id === 448 ? 1 : 0, blockers: [], fixable: args.id === 448 ? ["Kill objective for Quest The Collector (123): it's the quest's only objective, so the quest is deleted too."] : [], always: args.id === 448 ? ["its 1 spawn in the world, with their own rows (2 rows in all)", "its template rows (1 row)"] : ["its template rows (1 row)"], notes: [], lists: [], quests: args.id === 448 ? [{ entry: 123, name: "The Collector", always: ["its template rows (1 row)", "NPC Marshal Dughan (240) no longer starts this quest"], fixable: ["Quest The Collector II (124), Previous quest: this link will be cleared."], notes: [] }] : [] } };
    case "list.load":
      if (LOOT_TABLE[args.kind]) {
        const table = LOOT_TABLE[args.kind];
        const own = args.kind === "loot" && args.id === 448;
        const rows = own ? [lootRow(448, 1307, 100), lootRow(448, 2209, 4.2, 6)] : args.id > 0 ? [lootRow(args.id, 2209, 50)] : [];
        const users = own ? [hogger] : args.id > 0 ? [{ kind: "creature", id: 99, name: "Morgaine the Sly", text: "Morgaine the Sly (creature 99)" }] : [];
        return { value: { kind: args.kind, id: args.id, record: { parts: [{ table, rows }], defaults: [[table, lootRow(0, 0, 0)]], limits: [] }, users, references: [] } };
      }
      if (args.kind === "equipment") {
        const rows = args.id === 448 ? [equip(448, 2209, 0, 0)] : [];
        return { value: { kind: "equipment", id: args.id, record: { parts: [{ table: "creature_equip_template", rows }], defaults: [["creature_equip_template", equip(0, 0, 0, 0)]], limits: [] }, users: rows.length ? [hogger, { kind: "creature", id: 99, name: "Morgaine the Sly", text: "Morgaine the Sly (creature 99)" }] : [], references: [] } };
      }
      if (OTHER[args.kind]) {
        const o = OTHER[args.kind];
        const ai = args.kind === "ai_events" ? { free_ids: Array.from({ length: 20 }, (_, n) => args.id * 100 + n + 1) } : null;
        return { value: { kind: args.kind, id: args.id, record: { parts: [{ table: o.table, rows: o.rows(args.id) }], defaults: [[o.table, o.blank]], limits: [] }, users: o.users?.(args.id) ?? [], references: [], ai } };
      }
      return null;
    case "list.index":
      return INDEX[args.kind] ? { value: INDEX[args.kind] } : null;
  }
  return null;
}

export const CREATURE_TOPICS: Record<string, () => unknown> = {
  "creature.catalog": creatureCatalog,
  "names.creature_displays": () => [[384, "Gnoll · Hogger", 1.4], [3346, "HumanFemale · Edna Mullby", 1]],
};
