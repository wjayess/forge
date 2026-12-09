// What every part of the creature editor uses: what forge sends, what creature_template's
// numbers mean (VMaNGOS), the names ids are looked up in, and what its lists are told of it.

import { int, text } from "../../data/record";
import { TARGETS } from "../../data/targets";
import type { CreatureStats } from "../../data/creatureStats";
import { CreatureDisplayNames, DbcNames, FactionNames } from "../../data/names";
import type { Ctx, RowCtx } from "../../editor/spec";
import { mainRow } from "../../editor/fields";
import { Lookup } from "../../kit/boxes";
import { ListItem } from "../../kit/recordlist";
import { Host } from "../../lists/attached";

export const T = "creature_template";
export const LOCALES = "locales_creature";
export const REP = "creature_onkill_reputation";

// ── What forge sends ────────────────────────────────────────────────────────────────────────────

/** entry, name, subname, level_min, level_max, rank, type */
type Summary = [number, string, string, number, number, number, number];
export type Catalog = { creatures: Summary[] };
export type Extra = { patch: number; effective: number | null; starts: number[]; ends: number[]; objective_of: [number, string, string][] };
export type C = Ctx<Extra>;
export type RC = RowCtx<Extra>;

// ── What its numbers mean (VMaNGOS) ─────────────────────────────────────────────────────────────

export const RANKS: [number, string][] = [[0, "Normal"], [1, "Elite"], [2, "Rare elite"], [3, "Boss"], [4, "Rare"]];
export const TYPES: [number, string][] = [
  [0, "None"], [1, "Beast"], [2, "Dragonkin"], [3, "Demon"], [4, "Elemental"], [5, "Giant"], [6, "Undead"],
  [7, "Humanoid"], [8, "Critter"], [9, "Mechanical"], [10, "Not specified"], [11, "Totem"],
];
export const FAMILIES: [number, string][] = [
  [0, "None"], [1, "Wolf"], [2, "Cat"], [3, "Spider"], [4, "Bear"], [5, "Boar"], [6, "Crocolisk"], [7, "Carrion bird"],
  [8, "Crab"], [9, "Gorilla"], [11, "Raptor"], [12, "Tallstrider"], [15, "Felhunter"], [16, "Voidwalker"],
  [17, "Succubus"], [19, "Doomguard"], [20, "Scorpid"], [21, "Turtle"], [23, "Imp"], [24, "Bat"], [25, "Hyena"],
  [26, "Owl"], [27, "Wind serpent"],
];
/** The classes creature_classlevelstats has: mangosd won't start with a creature of any other
 *  (0 included). */
export const CLASSES: [number, string][] = [[1, "Warrior"], [2, "Paladin"], [4, "Rogue"], [8, "Mage"]];
export const CLASS_HELP =
  "Sets its base health, damage, armor and mana at each level (creature_classlevelstats): Paladins and Mages have mana, Warriors and Rogues don't. Only these four exist for creatures: the server won't start with any other.";
/** npc_flags (UNIT_NPC_FLAG_*, 1.12): bit, name, what it does. */
export const NPC_FLAGS: [number, string, string][] = [
  [0x1, "Gossip", "It talks: right-clicking it shows its gossip menu (Interactions › Gossip)."],
  [0x2, "Quest giver", "It gives or takes quests: the ! and ? over its head (Interactions › Quests; who starts and ends a quest is set in the quest editor)."],
  [0x4, "Vendor", "It sells items (Interactions › Sells)."],
  [0x8, "Flight master", "Flies players between the flight points they know."],
  [0x10, "Trainer", "It trains players: spells, professions, riding or pet skills (Interactions › Teaches)."],
  [0x20, "Spirit healer", "Resurrects dead players' ghosts at a graveyard (with resurrection sickness)."],
  [0x40, "Spirit guide", "A battleground spirit guide: dead players gather by it and are resurrected in waves."],
  [0x80, "Innkeeper", "An innkeeper: players can make the inn their home (hearthstone) and rest there."],
  [0x100, "Banker", "Opens the player's bank."],
  [0x200, "Petitioner", "Sells guild charters and takes them back once signed."],
  [0x400, "Tabard designer", "Lets a guild design its tabard."],
  [0x800, "Battlemaster", "Queues players for a battleground."],
  [0x1000, "Auctioneer", "Opens the auction house."],
  [0x2000, "Stable master", "Stables hunters' pets."],
  [0x4000, "Repairs", "Repairs players' gear (only with Vendor as well)."],
];
export const SCHOOLS: [number, string][] = [[0, "Physical"], [1, "Holy"], [2, "Fire"], [3, "Nature"], [4, "Frost"], [5, "Shadow"], [6, "Arcane"]];
export const SCHOOL_BITS: [number, string][] = SCHOOLS.map(([k, n]) => [1 << k, n]);
const MECHANICS = [
  "Charm", "Disorient", "Disarm", "Distract", "Fear", "Fumble", "Root", "Pacify", "Silence", "Sleep", "Snare", "Stun",
  "Freeze", "Knockout", "Bleed", "Bandage", "Polymorph", "Banish", "Shield", "Shackle", "Mount", "Persuade", "Turn",
  "Horror", "Invulnerability", "Interrupt", "Daze", "Discovery", "Immune shield", "Sap",
];
export const MECHANIC_BITS: [number, string][] = MECHANICS.map((n, k) => [2 ** k, n]);
export const INHABIT: [number, string][] = [[0x1, "Ground"], [0x2, "Water"], [0x4, "Air"]];
export const MOVEMENT: [number, string][] = [[0, "Stays put"], [1, "Wanders"], [2, "Follows waypoints"]];
export const STANDINGS: [number, string][] = [[0, "Hated"], [1, "Hostile"], [2, "Unfriendly"], [3, "Neutral"], [4, "Friendly"], [5, "Honored"], [6, "Revered"], [7, "Exalted"]];
/** The AIs VMaNGOS knows by name (ai_name). */
export const AIS: [string, string][] = [
  ["", "Default (by its type and flags)"],
  ["EventAI", "EventAI (runs its AI events)"],
  ["GuardAI", "GuardAI (a city guard)"],
  ["BasicAI", "BasicAI (melee only)"],
  ["NullAI", "NullAI (does nothing)"],
  ["TotemAI", "TotemAI (a totem)"],
];

export const levels = (lo: number, hi: number) => (hi > lo ? `${lo}–${hi}` : `${lo}`);
export const isElite = (rank: number) => rank !== 0 && rank !== 4;
/** The XP a kill gives a player of the creature's own level (VMaNGOS MaNGOS::XP::Gain at rate
 *  1; `dungeon`: elites give 2.5× in a 5-man dungeon instead of 2×). */
export const killXp = (level: number, rank: number, mult: number, dungeon: boolean) =>
  Math.floor((level * 5 + 45) * (!isElite(rank) ? 1 : dungeon ? 2.5 : 2) * mult);
export const trimNum = (x: number) => String(Math.round(x * 100) / 100);
export const classProblem = (k: number) =>
  CLASSES.some(([c]) => c === k) ? null : k === 0 ? "None: the server won't start" : `Class ${k}: the server won't start`;

// ── Names ───────────────────────────────────────────────────────────────────────────────────────

export function names(cat: Catalog | undefined) {
  const all = cat?.creatures ?? [];
  const list: ListItem[] = all.map(([id, n, sub, lo, hi, rank]) => {
    const r = rank !== 0 ? ` ${RANKS.find((x) => x[0] === rank)?.[1] ?? ""}` : "";
    return {
      id,
      text: `${n || "(unnamed)"}  [${levels(lo, hi)}]`,
      lc: `${n} ${sub}`.toLowerCase(),
      more: sub || rank !== 0 ? `${sub ? `<${sub}>\n` : ""}Level ${levels(lo, hi)}${r}` : undefined,
    };
  });
  return { list, creatures: new Lookup(all.map(([id, n]) => [id, n]), TARGETS.creature) };
}
export type Names = ReturnType<typeof names>;

export type State = {
  dbc: DbcNames;
  quests: Lookup;
  items: Lookup;
  factions: FactionNames;
  displays: CreatureDisplayNames;
  listNames: Map<string, string>;
  /** What its stats are worked out from; null until read. */
  stats: CreatureStats | null;
};

// ── Shared bits ─────────────────────────────────────────────────────────────────────────────────

export const { row, setRow, rowCtx } = mainRow<Extra>(T);

/** What a display's ✏ opens the display editor with (`openWith`): it can then save a copy
 *  just for this creature, in `column`. */
export const displayFrom = (c: C, column: string) => ({ from: { entry: c.loaded.id, name: text(row(c) ?? {}, "name"), column } });

/** What the in-place lists need from this editor. */
export function host(c: C, st: State): Host {
  const r = row(c) ?? {};
  return {
    c,
    me: { kind: "creature", id: c.loaded.id },
    name: text(r, "name") || `creature ${c.loaded.id}`,
    noun: "creature",
    items: st.items,
    listNames: st.listNames,
    rank: int(r, "rank"),
  };
}
