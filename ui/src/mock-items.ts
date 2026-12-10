// The item editor's part of the stand-in for forge (mock.ts): two made-up items, a disenchant
// table they share, a lock, and the names the editor looks up. Only reached outside forge.

import { enchantNames, GLOWS } from "./mock-enchants";
import { SPELL_LISTS, spellNames } from "./mock-spells";
import { suffixNames } from "./mock-suffixes";

type Cell = null | { i: number } | { u: number } | { f: number } | { s: string };
type WRow = [string, Cell][];

const INTS = [
  "class", "subclass", "display_id", "quality", "flags", "buy_count", "buy_price", "sell_price", "inventory_type",
  "allowable_class", "allowable_race", "item_level", "required_level", "required_skill", "required_skill_rank",
  "required_spell", "required_honor_rank", "required_reputation_faction", "required_reputation_rank", "area_bound",
  "map_bound", "max_count", "stackable", "container_slots",
  ...Array.from({ length: 10 }, (_, i) => [`stat_type${i + 1}`, `stat_value${i + 1}`]).flat(),
  "delay", "ammo_type", "bonding", "page_text", "page_language", "page_material", "start_quest", "lock_id", "material",
  "sheath", "random_property", "block", "set_id", "max_durability", "bag_family", "food_type", "min_money_loot",
  "max_money_loot", "extra_flags", "duration", "disenchant_id", "armor", "holy_res", "fire_res", "nature_res",
  "frost_res", "shadow_res", "arcane_res",
];
const SPELL = ["spellid_", "spelltrigger_", "spellcharges_", "spellcooldown_", "spellcategory_", "spellcategorycooldown_"];

function item(entry: number, name: string, set: Record<string, number>): WRow {
  const r: WRow = [["entry", { u: entry }], ["patch", { u: 0 }], ["name", { s: name }], ["description", { s: "" }]];
  for (const c of INTS) r.push([c, { i: set[c] ?? (c.startsWith("allowable") ? -1 : c === "stackable" ? 1 : 0) }]);
  for (let k = 1; k <= 5; k++) {
    r.push([`dmg_min${k}`, { f: set[`dmg_min${k}`] ?? 0 }], [`dmg_max${k}`, { f: set[`dmg_max${k}`] ?? 0 }], [`dmg_type${k}`, { i: 0 }]);
    for (const s of SPELL) r.push([`${s}${k}`, { i: set[`${s}${k}`] ?? (s.includes("cooldown") ? -1 : 0) }]);
    r.push([`spellppmrate_${k}`, { f: 0 }]);
  }
  r.push(["range_mod", { f: 0 }]);
  return r;
}

const items = new Map<number, WRow>([
  [2209, item(2209, "Kris", { class: 2, subclass: 15, display_id: 6448, quality: 2, inventory_type: 13, item_level: 23, required_level: 18, delay: 1800, dmg_min1: 13, dmg_max1: 25, sell_price: 1024, buy_price: 5120, disenchant_id: 6, random_property: 454, material: 1, sheath: 3, max_durability: 55, bonding: 2, stat_type1: 7, stat_value1: 4, stat_type2: 3, stat_value2: 3, spellid_1: 9417, spelltrigger_1: 1, set_id: 1 })],
  [5523, item(5523, "Small Barnacled Clam", { class: 15, display_id: 7177, quality: 1, flags: 4, max_money_loot: 0, stackable: 1, page_text: 15 })],
]);
const added: number[] = [];
export function addItem(name: string): number {
  const id = Math.max(...items.keys()) + 1;
  items.set(id, item(id, name || "New item", { display_id: 6448, quality: 1 }));
  added.push(id);
  return id;
}
/** Undo, as far as the mock goes: takes back the last item added. */
export function undoAdd(): boolean {
  const id = added.pop();
  return id !== undefined && items.delete(id);
}
/** A random suffix list's row. */
function suffix_row(entry: number, ench: number, chance: number, patches: [number, number] = [0, 10]): WRow {
  return [["entry", { u: entry }], ["ench", { u: ench }], ["chance", { f: chance }], ["patch_min", { u: patches[0] }], ["patch_max", { u: patches[1] }]];
}
const loot = new Map<string, WRow[]>([
  ["item_loot/5523", [loot_row(5523, 5498, 50)]],
  ["disenchant/6", [loot_row(6, 10940, 75), loot_row(6, 10938, 25)]],
  ["suffixes/454", [suffix_row(454, 5, 30), suffix_row(454, 6, 10), suffix_row(454, 7, 12.5, [0, 1])]],
]);
/** A new row of each kind of list. */
const BLANK: Record<string, WRow> = { suffixes: suffix_row(0, 0, 0) };
function loot_row(entry: number, item: number, chance: number): WRow {
  return [["entry", { u: entry }], ["item", { u: item }], ["ChanceOrQuestChance", { f: chance }], ["groupid", { u: 0 }], ["mincountOrRef", { i: 1 }], ["maxcount", { u: 1 }], ["condition_id", { u: 0 }], ["patch_min", { u: 0 }], ["patch_max", { u: 10 }]];
}
const TABLES: Record<string, string> = { item_loot: "item_loot_template", disenchant: "disenchant_loot_template", reference: "reference_loot_template", suffixes: "item_enchantment_template" };

export function itemCatalog() {
  return {
    items: [...items].map(([e, r]) => {
      const g = (c: string) => (r.find((x) => x[0] === c)![1] as { i: number }).i;
      return [e, (r[2][1] as { s: string }).s, g("quality"), g("class"), g("subclass"), g("inventory_type"), g("display_id"), []];
    }).concat([[5498, "Small Lustrous Pearl", 2, 7, 0, 0, 7111, []], [10940, "Strange Dust", 1, 7, 0, 0, 6096, []], [10938, "Lesser Magic Essence", 2, 7, 0, 0, 6097, []]]),
    displays: [[6448, "INV_Weapon_ShortBlade_05"], [7177, "INV_Misc_Shell_01"], [7111, "INV_Misc_Gem_Pearl_03"]],
    types: {
      classes: [[0, "Consumable", [[0, "Consumable"]]], [2, "Weapon", [[0, "Axe"], [7, "Sword"], [15, "Dagger"]]], [4, "Armor", [[0, "Miscellaneous"], [4, "Plate"]]], [7, "Trade Goods", [[0, "Trade Goods"]]], [15, "Miscellaneous", [[0, "Junk"]]]],
      slots: [[0, "Not equipped"], [5, "Chest"], [13, "One-hand"], [17, "Two-hand"]],
      qualities: [[0, "Poor", "#9d9d9d"], [1, "Common", "#ffffff"], [2, "Uncommon", "#1eff00"], [3, "Rare", "#0070dd"], [4, "Epic", "#a335ee"]],
      bonding: [[0, "Never"], [1, "When picked up"], [2, "When equipped"]],
      stats: [[7, "Stamina"], [4, "Strength"], [3, "Agility"]],
      triggers: [[0, "Use"], [1, "Equip"], [2, "Chance on hit"]],
      schools: [[0, "Physical"], [2, "Fire"]],
      flags: [[4, "Can be opened"], [8, "Heroic"]],
      flag_help: "Flags that change how it works (Can be opened: right-clicking it opens it).",
      extra_flags: [[1, "Mail stationery"]],
      bag_families: [[0, "Any item"], [1, "Arrows"]],
      materials: [[-1, "Consumable"], [0, "None"], [1, "Metal"], [2, "Wood"]],
      sheaths: [[0, "None"], [3, "At the hip"]],
      foods: [[0, "None"], [1, "Meat"]],
      ammo: [[0, "None"], [2, "Arrows"]],
      page_materials: [[0, "None"], [1, "Parchment"]],
      rep_ranks: [[0, "Hated"], [4, "Friendly"], [5, "Honored"]],
      honor_ranks: [[0, "None"], [5, "Private"], [6, "Corporal"]],
      shown_worn: [1, 3, 4, 5, 20, 6, 7, 8, 9, 10, 19, 16, 13, 21, 17, 22, 14, 23, 15, 25, 26],
    },
  };
}

/** GlobalStrings.lua's lines the stand-in tooltip can say, and a few kinds of item. */
const TIP_WORDS: Record<string, string> = {
  MANA_COST: "%d Mana", RAGE_COST: "%d Rage", ENERGY_COST: "%d Energy", HEALTH_COST: "%d Health", SPELL_RANGE: "%s yd range", SPELL_PASSIVE: "Passive",
  SPELL_CAST_TIME_SEC: "%.3g sec cast", SPELL_CAST_TIME_MIN: "%.3g min cast", SPELL_CAST_TIME_INSTANT: "Instant cast", SPELL_CAST_TIME_INSTANT_NO_MANA: "Instant",
  SPELL_CAST_CHANNELED: "Channeled", SPELL_ON_NEXT_SWING: "Next melee", SPELL_RECAST_TIME_SEC: "%.3g sec cooldown", SPELL_RECAST_TIME_MIN: "%.3g min cooldown",
  ITEM_BIND_ON_PICKUP: "Binds when picked up", ITEM_BIND_ON_EQUIP: "Binds when equipped", ITEM_BIND_ON_USE: "Binds when used",
  ITEM_BIND_QUEST: "Quest Item", ITEM_UNIQUE: "Unique", ITEM_UNIQUE_MULTIPLE: "Unique (%d)", ITEM_STARTS_QUEST: "This Item Begins a Quest",
  LOCKED: "Locked", LOCKED_WITH_ITEM: "Requires %s", LOCKED_WITH_SPELL_KNOWN: "Requires %s", CONTAINER_SLOTS: "%d Slot %s",
  INVTYPE_HEAD: "Head", INVTYPE_CHEST: "Chest", INVTYPE_WEAPON: "One-Hand", INVTYPE_WEAPONMAINHAND: "Main Hand", INVTYPE_2HWEAPON: "Two-Hand",
  INVTYPE_SHIELD: "Off Hand", INVTYPE_CLOAK: "Back", INVTYPE_FINGER: "Finger", INVTYPE_TRINKET: "Trinket",
  DAMAGE_TEMPLATE: "%d - %d Damage", SINGLE_DAMAGE_TEMPLATE: "%d Damage", DAMAGE_TEMPLATE_WITH_SCHOOL: "%d - %d %s Damage",
  PLUS_DAMAGE_TEMPLATE: "+ %d - %d Damage", PLUS_DAMAGE_TEMPLATE_WITH_SCHOOL: "+ %d - %d %s Damage", SPEED: "Speed",
  DPS_TEMPLATE: "(%.1f damage per second)", ARMOR_TEMPLATE: "%d Armor", SHIELD_BLOCK_TEMPLATE: "%d Block",
  ITEM_MOD_STRENGTH: "%c%d Strength", ITEM_MOD_AGILITY: "%c%d Agility", ITEM_MOD_STAMINA: "%c%d Stamina", ITEM_MOD_INTELLECT: "%c%d Intellect",
  ITEM_MOD_SPIRIT: "%c%d Spirit", ITEM_RESIST_ALL: "%c%d to All Resistances", ITEM_RESIST_SINGLE: "%c%d %s Resistance",
  SPELL_SCHOOL2_CAP: "Fire", SPELL_SCHOOL3_CAP: "Nature", SPELL_SCHOOL4_CAP: "Frost", SPELL_SCHOOL5_CAP: "Shadow", SPELL_SCHOOL6_CAP: "Arcane",
  ITEM_RANDOM_ENCHANT: "<Random enchantment>", DURABILITY_TEMPLATE: "Durability %d / %d", ITEM_DURATION_MIN: "Duration: %d min",
  ITEM_RACES_ALLOWED: "Races: %s", ITEM_CLASSES_ALLOWED: "Classes: %s", RACE_CLASS_ONLY: "%s Only.", ITEM_MIN_LEVEL: "Requires Level %d",
  ITEM_MIN_SKILL: "Requires %s (%d)", ITEM_REQ_SKILL: "Requires %s", ITEM_REQ_REPUTATION: "Requires %s - %s", FACTION_STANDING_LABEL6: "Honored",
  ITEM_SPELL_TRIGGER_ONUSE: "Use:", ITEM_SPELL_TRIGGER_ONEQUIP: "Equip:", ITEM_SPELL_TRIGGER_ONPROC: "Chance on hit:",
  ITEM_SPELL_CHARGES: "%d Charge", ITEM_SPELL_CHARGES_P1: "%d Charges", ITEM_SET_NAME: "%s (%d/%d)", ITEM_SET_BONUS_GRAY: "(%d) Set: %s",
  ITEM_OPENABLE: "<Right Click to Open>", ITEM_READABLE: "<Right Click to Read>",
};
const TIP_KINDS = [[2, 7, "Sword", false], [2, 15, "Dagger", false], [4, 1, "Cloth", false], [4, 2, "Leather", false], [4, 4, "Plate", false], [4, 0, "Miscellaneous", true]];

export function itemCall(fn: string, args: any): { value: unknown } | null {
  switch (fn) {
    case "item.load": {
      const r = items.get(args.id);
      if (!r) throw new Error(`there is no item ${args.id}`);
      return {
        value: {
          id: args.id,
          patch: 10,
          effective: 0,
          sources: { creatures: [[448, "Hogger", "drop"]], objects: [], containers: [], shared_lists: [24000], vendors: [], quests: [[176, "Wanted: \"Hogger\"", "reward"]], more: [] },
          objective_of: [],
          record: {
            parts: [{ table: "item_template", rows: [r] }, { table: "locales_item", rows: [] }],
            defaults: [["item_template", item(0, "", {})], ["locales_item", [["entry", { u: 0 }], ...[1, 2, 3].flatMap((n) => [[`name_loc${n}`, { s: "" }], [`description_loc${n}`, { s: "" }]])]]],
            limits: [["item_template", "item_level", 0, 255]],
          },
        },
      };
    }
    case "item.save": {
      const r = args.record.parts.find((p: any) => p.table === "item_template").rows[args.row];
      items.set(args.id, r);
      console.info("forge (mock) history:", args.label, args.lists, args.lock);
      return { value: { saved: true, record: itemCall("item.load", { id: args.id })!.value } };
    }
    case "item.next_id":
      return { value: Math.max(...items.keys()) + 1 };
    case "item.damage": {
      const sum = (args.ranges as [number, number][]).reduce((s, [a, b]) => s + (a + b) / 2, 0);
      const dps = args.delay > 0 && sum > 0 ? sum / (args.delay / 1000) : null;
      return { value: { dps, weapon: args.class === 2, usual: 10.9, why: "the median of 41 uncommon one-hand weapons of item level 23", unusual: dps !== null && Math.abs(dps - 10.9) > 1.09, suggest: [13, 26], speed: args.delay / 1000 } };
    }
    // The tooltip's words: a few of the game's lines, enough to draw one.
    case "item.words":
      return { value: { strings: Object.fromEntries((args.keys as string[]).flatMap((k) => (TIP_WORDS[k] ? [[k, TIP_WORDS[k]]] : []))), kinds: TIP_KINDS } };
    case "item.spell_lines":
      return { value: (args.spells as number[]).map((id) => [id, id % 2 ? "Increases damage and healing done by magical spells and effects by up to 12." : null]) };
    case "item.set":
      return { value: { name: "Defias Leather", items: [2224, 765], bonuses: [[2, "+50 Armor."], [3, "+5 Arcane Resistance."]], skill: 0, skill_rank: 0 } };
    case "sound.item":
      return { value: { when: args.material === 1 ? "when drawn" : null, read: true } };
    case "list.load": {
      const rows = loot.get(`${args.kind}/${args.id}`) ?? [];
      return {
        value: {
          kind: args.kind,
          id: args.id,
          patch: 10,
          record: { parts: [{ table: TABLES[args.kind], rows }], defaults: [[TABLES[args.kind], BLANK[args.kind] ?? loot_row(0, 0, 100)]], limits: [] },
          users: args.kind === "disenchant" || (args.kind === "suffixes" && args.id !== 0) ? [{ kind: "item", id: 2209, name: "Kris", text: "Kris (item 2209)" }, { kind: "item", id: 2207, name: "Jambiya", text: "Jambiya (item 2207)" }] : [],
          references: [],
        },
      };
    }
    case "list.index":
      return { value: args.kind === "reference" ? [[24000, 12, 40, "loot 448", "hogger"]] : [[6, 2, 2, "Kris", "kris jambiya"], [7, 3, 50, "Short Sword", "short sword"]] };
    case "loot.suggest":
      return { value: { chance: 3.2, why: "its median chance in 14 lists" } };
    case "lock.load":
      return {
        value: {
          missing: false,
          row: args.id ? [["ID", { u: args.id }], ...[0, 1, 2, 3, 4, 5, 6, 7].flatMap((k) => [[`Type${k}`, { u: k === 0 ? 2 : 0 }], [`Index${k}`, { u: k === 0 ? 1 : 0 }], [`Skill${k}`, { u: 0 }], [`Action${k}`, { u: 0 }]])] : null,
          blank: [["ID", { u: 0 }], ...[0, 1, 2, 3, 4, 5, 6, 7].flatMap((k) => [[`Type${k}`, { u: 0 }], [`Index${k}`, { u: 0 }], [`Skill${k}`, { u: 0 }], [`Action${k}`, { u: 0 }]])],
          users: [["object", 2843, "Battered Chest"]],
        },
      };
    case "pages.load": {
      const page = (id: number, text: string) => ({ id, text, locales: ["", "", "", "", "", "", "", ""] });
      return {
        value: {
          missing: false,
          pages: args.id ? [page(args.id, "Dear $N,$B$BThe gnolls grow bolder by the day."), page(args.id + 1, "Come quickly.$B$B- Marshal")] : [],
          users: [["object", 2843, "Battered Chest"]],
        },
      };
    }
    case "pages.index":
      return { value: [[15, "Dear $N, The gnolls grow bolder by the day.", 2], [40, "The History of Lordaeron", 6]] };
    case "item.plan_delete":
      return { value: { entry: args.id, name: "Kris", spawns: 0, blockers: [], fixable: [], always: ["its template rows (1 row)"], notes: [], lists: [], quests: [] } };
  }
  return null;
}

export const ITEM_TOPICS: Record<string, () => unknown> = {
  "item.catalog": itemCatalog,
  "names.dbc": () => ({ spells: spellNames(), ...SPELL_LISTS, factions: [[72, "Stormwind"]], skills: [[202, "Engineering"]], zones: [[12, "Elwynn Forest"]], item_sets: [[1, "Defias Leather"], [2, "Engineer's Kit"]], suffixes: suffixNames(), enchants: enchantNames(), glows: GLOWS, quest_sorts: [[24, "Herbalism"], [284, "Special"]], quest_types: [[1, "Elite"], [41, "PvP"], [81, "Dungeon"]], emotes: [[1, "Talk"], [2, "Bow"], [5, "Exclamation"]] }),
  "names.quests": () => [[176, 'Wanted: "Hogger"']],
  "lock.catalog": () => ({ types: [[1, "Lockpicking"], [2, "Herbalism"]], locks: [[57, "Lockpicking 1"]] }),
  "list.names": () => [["reference", 24000, "Elwynn world drops"]],
};
