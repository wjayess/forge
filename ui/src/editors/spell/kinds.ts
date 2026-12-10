// What a spell effect's numbers mean, by its kind: the 25 kinds of effect and the 41 auras
// the game's own spells use most get plain names and named values (a `Shape`); any other
// kind is shown under the server's name for it with its numbers as stored (serverNames.ts).
// Read from VMaNGOS' SpellEffects.cpp and SpellAuras.cpp. Adding a kind is a line here.

import type { Option } from "../../kit/boxes";
import { options } from "../../kit/boxes";
import { AURA_NAMES, EFFECT_NAMES } from "./serverNames";

/** What a number names: a dropdown's options (`choice`), bits shown as tags (`bits`), an id
 *  box over one of the editor's lookups, or a plain number. */
export type What =
  | { as: "choice"; options: Option[] }
  | { as: "bits"; bits: [number, string][] }
  | { as: "creature" | "object" | "item" | "enchant" | "skill" | "spell" }
  | { as: "number"; unit?: string };

/** One named value of an effect. */
export type Named = { label: string; help: string };

/** A kind of effect (or of aura) with its values named. A value it leaves out isn't read
 *  by the server for this kind, and isn't shown. */
export type Shape = {
  id: number;
  label: string;
  help: string;
  /** Its amount (`effectBasePoints` and the die columns). `range`: the game's spells give
   *  it as a least and a most. */
  amount?: Named & { unit?: string; range?: boolean };
  /** `effectMiscValue`. `must`: Save is held while it is 0. */
  misc?: Named & { what: What; must?: boolean };
  /** `effectTriggerSpell`: another spell. */
  spell?: Named;
  /** `effectItemType` as an item. */
  item?: Named;
  /** `effectAmplitude`: it acts every so many seconds. */
  every?: Named;
  /** It applies an aura: `effectApplyAuraName` says which, and the aura's own shape names
   *  the values. */
  aura?: boolean;
  /** It always acts on an area: `effectRadiusIndex` is shown with its common values. */
  area?: boolean;
};

// ── What the numbers name ────────────────────────────────────────────────────────

/** A school as one of a mask's bits. */
const SCHOOL_BITS: [number, string][] = [
  [1, "Physical"],
  [2, "Holy"],
  [4, "Fire"],
  [8, "Nature"],
  [16, "Frost"],
  [32, "Shadow"],
  [64, "Arcane"],
];
const schools: What = { as: "bits", bits: SCHOOL_BITS };

/** What a spell is paid in, and what an effect gives or drains. */
export const POWERS: Option[] = options([
  [0, "Mana"],
  [1, "Rage"],
  [2, "Focus"],
  [3, "Energy"],
  [4, "Happiness"],
]);
const power: What = { as: "choice", options: POWERS };

const stat: What = {
  as: "choice",
  options: options([
    [-1, "Every stat"],
    [0, "Strength"],
    [1, "Agility"],
    [2, "Stamina"],
    [3, "Intellect"],
    [4, "Spirit"],
  ]),
};

const mechanic: What = {
  as: "choice",
  options: options([
    [1, "Charm"], [2, "Disorient"], [3, "Disarm"], [4, "Distract"], [5, "Fear"], [6, "Fumble"], [7, "Root"], [8, "Pacify"],
    [9, "Silence"], [10, "Sleep"], [11, "Snare"], [12, "Stun"], [13, "Freeze"], [14, "Knock out"], [15, "Bleed"], [16, "Bandage"],
    [17, "Polymorph"], [18, "Banish"], [19, "Shield"], [20, "Shackle"], [21, "Mount"], [22, "Persuade"], [23, "Turn"], [24, "Horror"],
    [25, "Invulnerability"], [26, "Interrupt"], [27, "Daze"], [28, "Discovery"], [29, "Immune shield"], [30, "Sap"],
  ]),
};

const dispel: What = {
  as: "choice",
  options: options([
    [1, "Magic"],
    [2, "Curse"],
    [3, "Disease"],
    [4, "Poison"],
    [5, "Stealth"],
    [6, "Invisibility"],
    [7, "Magic, curses, diseases and poisons"],
    [9, "Enrage"],
  ]),
};

/** What of a spell an aura changes (the server's `SpellModOp`). */
const modifies: What = {
  as: "choice",
  options: options([
    [0, "Damage or healing"], [1, "Duration"], [2, "Threat"], [3, "Attack power bonus"], [4, "Charges"], [5, "Range"],
    [6, "Radius"], [7, "Critical chance"], [8, "Every effect's amount"], [9, "Cast time lost when hit"], [10, "Cast time"],
    [11, "Cooldown"], [12, "Speed"], [14, "Cost"], [15, "Critical damage bonus"], [16, "Chance to be resisted"],
    [17, "Targets it jumps to"], [18, "Chance of success"], [19, "Time between ticks"], [20, "Effects after the first"],
    [21, "Global cooldown"], [22, "Damage over time"], [23, "Haste"], [24, "Bonus from spell power"], [27, "Its multiplier"],
    [28, "Chance to resist a dispel"],
  ]),
};

const points = (label: string, help: string, unit?: string): Shape["amount"] => ({ label, help, unit });
const percent = (help: string): Shape["amount"] => ({ label: "By", help, unit: "%" });
const creature = (label: string, help: string): Shape["misc"] => ({ label, help, what: { as: "creature" }, must: true });
const EVERY: Named = { label: "Every", help: "How often it acts while the aura lasts. The spell's Duration says for how long." };
const MASK = "The schools it counts for; several can be picked.";

// ── Effects ──────────────────────────────────────────────────────────────────────

export const EFFECT = { damage: 2, aura: 6, areaAura: 27, partyAura: 35 } as const;

export const EFFECTS: Shape[] = [
  { id: 2, label: "Damage", help: "Damage of the spell's School to each target.", amount: { label: "Damage", help: "The damage before the caster's bonuses: a number between the least and the most, picked each time.", range: true } },
  { id: 10, label: "Heal", help: "Heals each target.", amount: { label: "Heals", help: "The health given before the caster's bonuses: a number between the least and the most, picked each time.", range: true } },
  { id: 6, label: "Apply an aura", help: "Puts an aura on each target for the spell's Duration: a buff, a debuff, damage over time. The aura says what it does.", aura: true },
  { id: 35, label: "Aura on the party nearby", help: "An aura on the caster that its party members have too while they are within the radius.", aura: true, area: true },
  { id: 27, label: "Aura on an area", help: "Leaves an area on the ground for the spell's Duration: whoever stands in it has the aura (Blizzard, Consecration).", aura: true, area: true },
  { id: 64, label: "Trigger a spell", help: "Casts another spell on each target at once.", spell: { label: "Casts", help: "The spell cast." } },
  { id: 36, label: "Teach a spell", help: "The target learns another spell: what a trainer's or a recipe's spell does.", spell: { label: "Teaches", help: "The spell learned." } },
  { id: 24, label: "Create an item", help: "Makes an item in the target's bags: what a profession's recipe does.", item: { label: "Item", help: "The item made." }, amount: points("Count", "How many are made.") },
  { id: 53, label: "Enchant an item", help: "Puts an enchantment on the item the spell is cast on, for good.", misc: { label: "Enchantment", help: "The enchantment put on the item.", what: { as: "enchant" }, must: true } },
  { id: 54, label: "Enchant an item for a time", help: "Puts an enchantment on the item the spell is cast on until it wears off: a sharpening stone, a poison, a shaman's weapon spell.", misc: { label: "Enchantment", help: "The enchantment put on the item.", what: { as: "enchant" }, must: true }, amount: points("Value", "A number the enchantment's own spell can read. The time it lasts is the spell's Duration.") },
  { id: 41, label: "Summon creatures", help: "Summons creatures of their own faction at the target spot for the spell's Duration (no duration: until they die).", misc: creature("Creature", "The creature summoned."), amount: points("Count", "How many are summoned (0 = one).") },
  { id: 42, label: "Summon guardians", help: "Summons creatures that fight for the caster for the spell's Duration.", misc: creature("Creature", "The creature summoned."), amount: points("Count", "How many are summoned (0 = one).") },
  { id: 97, label: "Summon a companion", help: "Summons a small pet that follows the caster and doesn't fight; casting it again sends it away.", misc: creature("Creature", "The companion summoned.") },
  { id: 76, label: "Summon an object", help: "Puts a gameobject at the target spot for the spell's Duration.", misc: { label: "Object", help: "The gameobject summoned.", what: { as: "object" }, must: true } },
  { id: 5, label: "Teleport", help: "Moves each target to the spot the effect's Area target names. A spot from the database is the spell's row in spell_target_position." },
  { id: 30, label: "Give power", help: "Gives each target mana, rage, energy, focus or happiness.", misc: { label: "Power", help: "Which power is given.", what: power }, amount: { label: "Amount", help: "How much is given (rage in tenths: 100 = 10 rage).", range: true } },
  { id: 58, label: "Weapon damage plus", help: "A hit with the caster's weapon, with points of damage added.", amount: points("Added damage", "Points added to the weapon's own damage.") },
  { id: 98, label: "Knock back", help: "Throws each target away from the caster.", misc: { label: "Speed away", help: "How fast it is thrown away, in tenths of a yard a second.", what: { as: "number" } }, amount: points("Speed up", "How fast it is thrown upwards, in tenths of a yard a second.") },
  { id: 63, label: "Add threat", help: "Each target hates the caster more, as if it had been hit for that much.", amount: points("Threat", "The threat added.") },
  { id: 38, label: "Dispel", help: "Takes auras of one kind off each target: harmful ones off a friend, helpful ones off an enemy.", misc: { label: "Removes", help: "The kind of aura it takes off (each spell's Dispel type says which it is).", what: dispel, must: true }, amount: points("Count", "How many auras it takes off.") },
  { id: 44, label: "Raise a skill's limit", help: "Raises how far the target can train a skill: Apprentice 1 (to 75), Journeyman 2 (150), Expert 3 (225), Artisan 4 (300).", misc: { label: "Skill", help: "The skill.", what: { as: "skill" }, must: true }, amount: points("Step", "1 = up to 75 points, 2 = 150, 3 = 225, 4 = 300.") },
  { id: 61, label: "Send an event", help: "Starts an event script (event_scripts) when the spell lands.", misc: { label: "Event", help: "The event script's id.", what: { as: "number" }, must: true } },
  { id: 86, label: "Activate an object", help: "Uses the gameobject the spell is cast on, as a player's click would.", misc: { label: "Action", help: "A number the object's own script may read; the game's spells leave it 0.", what: { as: "number" } } },
  { id: 3, label: "Scripted (dummy)", help: "Does nothing by itself: the server's own code for this spell decides what happens (or nothing does). Its numbers are that code's to read.", amount: points("Value", "A number the spell's code and its description ($s1) can read."), misc: { label: "Extra value", help: "A second number the spell's code can read.", what: { as: "number" } } },
  { id: 77, label: "Scripted (script effect)", help: "Does nothing by itself: the server's own code for this spell decides what happens. Its numbers are that code's to read.", amount: points("Value", "A number the spell's code and its description ($s1) can read."), misc: { label: "Extra value", help: "A second number the spell's code can read.", what: { as: "number" } } },
];

// ── Auras ────────────────────────────────────────────────────────────────────────

export const AURAS: Shape[] = [
  { id: 3, label: "Damage over time", help: "Damage of the spell's School each time it acts.", amount: points("Damage", "The damage each time, before the caster's bonuses."), every: EVERY },
  { id: 8, label: "Heal over time", help: "Health each time it acts.", amount: points("Heals", "The health given each time, before the caster's bonuses."), every: EVERY },
  { id: 24, label: "Power over time", help: "Mana, rage, energy, focus or happiness each time it acts.", misc: { label: "Power", help: "Which power is given.", what: power }, amount: points("Amount", "How much is given each time."), every: EVERY },
  { id: 23, label: "Cast a spell over time", help: "Casts another spell each time it acts.", spell: { label: "Casts", help: "The spell cast each time." }, every: EVERY },
  { id: 42, label: "Chance to cast a spell", help: "While it lasts, what its bearer does or suffers can cast another spell. The spell's proc chance and proc flags (Advanced) say how often and on what.", spell: { label: "Casts", help: "The spell cast." } },
  { id: 29, label: "Change a stat", help: "Points of a stat, more or fewer.", misc: { label: "Stat", help: "The stat changed.", what: stat }, amount: points("By", "The points added (negative: taken).") },
  { id: 137, label: "Change a stat by a percent", help: "A percent of a stat, more or less.", misc: { label: "Stat", help: "The stat changed.", what: stat }, amount: percent("The percent added (negative: taken).") },
  { id: 22, label: "Change armor or resistance", help: "Points of armor (Physical) or of resistance to a school.", misc: { label: "Schools", help: MASK, what: schools }, amount: points("By", "The points added (negative: taken).") },
  { id: 13, label: "Change damage done", help: "Points of damage added to the bearer's spells and hits of some schools.", misc: { label: "Schools", help: MASK, what: schools }, amount: points("By", "The points added (negative: taken).") },
  { id: 79, label: "Change damage done by a percent", help: "The bearer's damage of some schools, a percent more or less.", misc: { label: "Schools", help: MASK, what: schools }, amount: percent("The percent added (negative: taken).") },
  { id: 14, label: "Change damage taken", help: "Points added to each hit of some schools the bearer takes.", misc: { label: "Schools", help: MASK, what: schools }, amount: points("By", "The points added (negative: less damage taken).") },
  { id: 87, label: "Change damage taken by a percent", help: "Damage of some schools the bearer takes, a percent more or less.", misc: { label: "Schools", help: MASK, what: schools }, amount: percent("The percent added (negative: less damage taken).") },
  { id: 135, label: "Change healing done", help: "Points added to the bearer's healing spells.", amount: points("By", "The points added.") },
  { id: 99, label: "Change attack power", help: "Points of melee attack power.", amount: points("By", "The points added (negative: taken).") },
  { id: 124, label: "Change ranged attack power", help: "Points of ranged attack power.", amount: points("By", "The points added (negative: taken).") },
  { id: 138, label: "Change attack speed", help: "The bearer's melee attacks, a percent faster or slower.", amount: percent("The percent faster (negative: slower).") },
  { id: 52, label: "Change critical chance", help: "The bearer's chance to hit critically with weapons.", amount: percent("The percent added.") },
  { id: 54, label: "Change hit chance", help: "The bearer's chance to hit with weapons.", amount: percent("The percent added.") },
  { id: 47, label: "Change parry chance", help: "The bearer's chance to parry.", amount: percent("The percent added.") },
  { id: 51, label: "Change block chance", help: "The bearer's chance to block.", amount: percent("The percent added.") },
  { id: 30, label: "Change a skill", help: "Points of a skill for as long as it lasts.", misc: { label: "Skill", help: "The skill changed.", what: { as: "skill" }, must: true }, amount: points("By", "The points added.") },
  { id: 98, label: "Change a skill (talent)", help: "Points of a skill that count as learned: what a talent or a race's bonus gives.", misc: { label: "Skill", help: "The skill changed.", what: { as: "skill" }, must: true }, amount: points("By", "The points added.") },
  { id: 85, label: "Change power regeneration", help: "Power given back every 5 seconds.", misc: { label: "Power", help: "Which power.", what: power }, amount: points("By", "The points every 5 seconds.") },
  { id: 31, label: "Faster on foot", help: "The bearer runs faster.", amount: percent("The percent faster.") },
  { id: 32, label: "Faster mounted", help: "The bearer rides faster.", amount: percent("The percent faster.") },
  { id: 33, label: "Slower", help: "The bearer moves slower.", amount: percent("The percent slower, as a negative number (-50 = half speed).") },
  { id: 12, label: "Stun", help: "The bearer can't move, attack or cast." },
  { id: 26, label: "Root", help: "The bearer can't move, but can attack and cast." },
  { id: 7, label: "Fear", help: "The bearer runs about and can't act." },
  { id: 77, label: "Immune to a mechanic", help: "Spells of one mechanic do nothing to the bearer.", misc: { label: "Mechanic", help: "The mechanic it is immune to (each spell's Mechanic says which it is).", what: mechanic, must: true } },
  { id: 117, label: "Resist a mechanic", help: "A chance that spells of one mechanic do nothing to the bearer.", misc: { label: "Mechanic", help: "The mechanic resisted.", what: mechanic, must: true }, amount: percent("The chance added.") },
  { id: 39, label: "Immune to schools", help: "Spells and hits of some schools do nothing to the bearer.", misc: { label: "Schools", help: MASK, what: schools } },
  { id: 69, label: "Absorb damage", help: "Takes damage of some schools in the bearer's place until that much is used up.", misc: { label: "Schools", help: MASK, what: schools }, amount: points("Absorbs", "How much damage it takes before it ends.") },
  { id: 15, label: "Damage shield", help: "Whoever hits the bearer in melee takes damage of the spell's School.", amount: points("Damage", "The damage to each attacker.") },
  { id: 56, label: "Look like a creature", help: "The bearer takes a creature's look.", misc: creature("Creature", "The creature it looks like.") },
  { id: 78, label: "Mount", help: "The bearer rides a creature's model. How fast is another effect (Faster mounted).", misc: creature("Creature", "The creature ridden.") },
  { id: 61, label: "Change size", help: "The bearer is larger or smaller.", amount: percent("The percent larger (negative: smaller).") },
  { id: 108, label: "Change the bearer's spells by a percent", help: "Some of the bearer's spells have something of theirs a percent more or less: how most talents work. Which spells is the effect's Item type on Advanced (a mask of spell families).", misc: { label: "Changes", help: "What of those spells is changed.", what: modifies }, amount: percent("The percent added (negative: taken).") },
  { id: 107, label: "Change the bearer's spells by an amount", help: "Some of the bearer's spells have something of theirs a fixed amount more or less. Which spells is the effect's Item type on Advanced (a mask of spell families).", misc: { label: "Changes", help: "What of those spells is changed.", what: modifies }, amount: points("By", "The amount added (negative: taken; times in ms).") },
  { id: 4, label: "Scripted (dummy)", help: "Does nothing by itself: the server's own code for this spell decides what the aura does (or nothing does).", amount: points("Value", "A number the spell's code and its description ($s1) can read."), misc: { label: "Extra value", help: "A second number the spell's code can read.", what: { as: "number" } } },
  { id: 112, label: "Scripted (class script)", help: "One of the server's built-in class scripts runs while it lasts.", misc: { label: "Script", help: "The class script's number.", what: { as: "number" } }, amount: points("Value", "A number the script can read.") },
];

// ── Looking a kind up ────────────────────────────────────────────────────────────

const byId = (shapes: Shape[]) => new Map(shapes.map((s) => [s.id, s]));
const EFFECT_BY_ID = byId(EFFECTS);
const AURA_BY_ID = byId(AURAS);

export const effectShape = (id: number) => EFFECT_BY_ID.get(id);
export const auraShape = (id: number) => AURA_BY_ID.get(id);

/** A dropdown of kinds: the named ones first, then every other one the server knows, under
 *  its own name for it. */
function kindOptions(shapes: Shape[], named: Map<number, Shape>, server: [number, string][]): Option[] {
  const rest = server.filter(([id]) => !named.has(id)).sort((a, b) => a[1].localeCompare(b[1]));
  return [
    ...shapes.map((s) => ({ value: s.id, label: s.label, hover: s.help, group: "Most used" })),
    ...rest.map(([id, name]) => ({ value: id, label: name, group: "Others, by the server's name" })),
  ];
}
export const EFFECT_OPTIONS = kindOptions(EFFECTS, EFFECT_BY_ID, EFFECT_NAMES);
export const AURA_OPTIONS = kindOptions(AURAS, AURA_BY_ID, AURA_NAMES);

const SERVER_EFFECT = new Map(EFFECT_NAMES);
const SERVER_AURA = new Map(AURA_NAMES);
export const effectName = (id: number) => effectShape(id)?.label ?? SERVER_EFFECT.get(id) ?? `Effect ${id}`;
export const auraName = (id: number) => auraShape(id)?.label ?? SERVER_AURA.get(id) ?? `Aura ${id}`;

// ── Whom an effect acts on ───────────────────────────────────────────────────────

/** `effectImplicitTargetA` / `B` (the server's `Targets`). */
export const TARGETS: Option[] = options([
  [0, "None"],
  [1, "The caster"],
  [6, "The enemy targeted"],
  [21, "The friend targeted"],
  [25, "Whoever is targeted"],
  [5, "The caster's pet"],
  [27, "The caster's master"],
  [35, "The party member targeted"],
  [57, "The raid member targeted"],
  [37, "The friend targeted and its party"],
  [61, "The raid members of the target's class"],
  [20, "The caster's party within the radius"],
  [56, "The caster's raid within the radius"],
  [22, "Where the caster stands"],
  [18, "The spot targeted on the ground"],
  [53, "Where the target stands"],
  [63, "Where the unit targeted stands"],
  [15, "Enemies around where the caster stands"],
  [16, "Enemies around the spot targeted"],
  [30, "Friends around where the caster stands"],
  [31, "Friends around the spot targeted"],
  [33, "Party around where the caster stands"],
  [34, "Party around the spot targeted"],
  [36, "Enemies within range of the caster"],
  [24, "Enemies in a cone in front"],
  [54, "Enemies in a wide cone in front"],
  [59, "Friends in a cone in front"],
  [28, "Enemies in the area the spell leaves"],
  [29, "Friends in the area the spell leaves"],
  [2, "The nearest enemy"],
  [3, "The nearest friend"],
  [4, "The nearest unit"],
  [58, "A raid member near the caster"],
  [45, "The next friend a chain heal jumps to"],
  [23, "The gameobject targeted"],
  [26, "The locked object or item targeted"],
  [47, "In front of the caster"],
  [48, "Behind the caster"],
  [49, "Left of the caster"],
  [50, "Right of the caster"],
  [44, "Front left of the caster"],
  [41, "Front right of the caster"],
  [43, "Back left of the caster"],
  [42, "Back right of the caster"],
  [55, "A leap in front of the caster"],
  [32, "Beside the caster (where a summon appears)"],
  [39, "The caster's fishing spot"],
  [9, "The caster's home (hearthstone)"],
  [17, "A spot from the database (spell_target_position)"],
  [38, "A creature from the database, nearby (spell_script_target)"],
  [40, "A gameobject from the database, nearby (spell_script_target)"],
  [46, "A spot from the database, nearby (spell_script_target)"],
  [7, "Units from the database around where the caster stands"],
  [8, "Units from the database around the spot targeted"],
  [60, "Units from the database in a cone in front"],
  [51, "Gameobjects from the database around where the caster stands"],
  [52, "Gameobjects from the database around the spot targeted"],
]);

/** Targets that are an area: the effect's radius says how large. */
const AREAS = new Set([7, 8, 15, 16, 20, 24, 28, 29, 30, 31, 33, 34, 36, 51, 52, 54, 56, 59, 60]);
export const isArea = (target: number) => AREAS.has(target);
