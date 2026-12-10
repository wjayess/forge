// The spell editor's part of the stand-in for forge (mock.ts): a few made-up spells, the
// small lists a spell names (cast times, durations, ranges, radii, icons), and how spells
// are read, saved and made. Only reached outside forge.

type Cell = null | { i: number } | { u: number } | { f: number } | { s: string };
type WRow = [string, Cell][];

const TABLE = "spell_template";

/** Every whole-number column of a spell outside its effects, texts and decimals. */
const NUMBERS = [
  "school", "category", "castUI", "dispel", "mechanic", "attributes", "attributesEx", "attributesEx2", "attributesEx3", "attributesEx4",
  "castingTimeIndex", "recoveryTime", "categoryRecoveryTime", "procFlags", "procChance", "procCharges", "maxLevel", "baseLevel",
  "spellLevel", "durationIndex", "powerType", "manaCost", "manCostPerLevel", "manaPerSecond", "rangeIndex", "stackAmount",
  "spellVisual1", "spellIconId", "manaCostPercentage", "startRecoveryCategory", "startRecoveryTime", "spellFamilyName", "customFlags",
];
/** An effect's whole-number columns, and its decimal ones, by their name before its number. */
const EFFECT_NUMBERS = [
  "effect", "effectDieSides", "effectBaseDice", "effectBasePoints", "effectMechanic", "effectImplicitTargetA", "effectImplicitTargetB",
  "effectRadiusIndex", "effectApplyAuraName", "effectAmplitude", "effectChainTarget", "effectItemType", "effectMiscValue", "effectTriggerSpell",
];
const EFFECT_DECIMALS = ["effectDicePerLevel", "effectRealPointsPerLevel", "effectBonusCoefficient", "effectMultipleValue", "effectPointsPerComboPoint", "dmgMultiplier"];
const TEXTS = ["name", "nameSubtext", "description", "auraDescription", "script_name"];

/** A spell's row: every column at nothing, then `set` (an effect's column as "effect1"). */
function spellRow(id: number, set: Record<string, number | string>): WRow {
  const r: WRow = [["entry", { u: id }], ["build", { u: 5875 }]];
  for (const c of NUMBERS) r.push([c, { u: 0 }]);
  for (let k = 1; k <= 3; k++) {
    for (const c of EFFECT_NUMBERS) r.push([`${c}${k}`, { i: 0 }]);
    for (const c of EFFECT_DECIMALS) r.push([`${c}${k}`, { f: 0 }]);
  }
  for (const c of TEXTS) r.push([c, { s: "" }]);
  for (const cell of r) {
    const v = set[cell[0]];
    if (typeof v === "string") cell[1] = { s: v };
    else if (v !== undefined) cell[1] = cell[1] && "u" in cell[1] ? { u: v } : cell[1] && "f" in cell[1] ? { f: v } : { i: v };
  }
  return r;
}

const spells = new Map<number, WRow>([
  [133, spellRow(133, {
    name: "Fireball", nameSubtext: "Rank 1", description: "Hurls a fiery ball that causes $s1 Fire damage and an additional $o2 Fire damage over $d.",
    school: 2, castingTimeIndex: 4, rangeIndex: 4, durationIndex: 1, manaCost: 30, spellLevel: 1, spellIconId: 185, startRecoveryTime: 1500,
    effect1: 2, effectBasePoints1: 13, effectBaseDice1: 1, effectDieSides1: 9, effectImplicitTargetA1: 6,
    effect2: 6, effectApplyAuraName2: 3, effectBasePoints2: 0, effectBaseDice2: 1, effectDieSides2: 1, effectAmplitude2: 2000, effectImplicitTargetA2: 6,
  })],
  [1126, spellRow(1126, {
    name: "Mark of the Wild", nameSubtext: "Rank 1", description: "Increases the friendly target's armor by $s1 for $d.", auraDescription: "Increases armor by $s1.",
    school: 3, castingTimeIndex: 1, rangeIndex: 4, durationIndex: 3, manaCost: 20, spellLevel: 1, spellIconId: 1, startRecoveryTime: 1500,
    effect1: 6, effectApplyAuraName1: 22, effectMiscValue1: 1, effectBasePoints1: 24, effectBaseDice1: 1, effectDieSides1: 1, effectImplicitTargetA1: 21,
  })],
  [2687, spellRow(2687, {
    name: "Bloodrage", description: "Generates $s1 rage at the cost of health.", attributes: 0, powerType: 1, castingTimeIndex: 1, rangeIndex: 1,
    recoveryTime: 60000, spellLevel: 10, spellIconId: 1,
    effect1: 30, effectMiscValue1: 1, effectBasePoints1: 99, effectBaseDice1: 1, effectDieSides1: 1, effectImplicitTargetA1: 1,
    effect2: 33, effectBasePoints2: 4, effectMiscValue2: 2, effectImplicitTargetA2: 1,
  })],
  [20000, spellRow(20000, { name: "Server Side Knock", castingTimeIndex: 1, rangeIndex: 2, effect1: 98, effectMiscValue1: 150, effectBasePoints1: 79, effectBaseDice1: 1, effectImplicitTargetA1: 6 })],
]);

const cell = (r: WRow, col: string) => r.find((c) => c[0] === col)?.[1];
const str = (r: WRow, col: string) => (cell(r, col) as { s: string } | undefined)?.s ?? "";
const num = (r: WRow, col: string) => Object.values(cell(r, col) ?? { u: 0 })[0] as number;

/** `names.dbc`'s spells, and the small lists a spell names. */
export const spellNames = (): [number, string][] => [...spells].map(([id, r]) => [id, str(r, "name")]);
export const SPELL_LISTS = {
  cast_times: [[1, "Instant"], [4, "1.5 sec"], [5, "2 sec"]],
  durations: [[1, "10 sec"], [3, "1 min"], [21, "Until cancelled"]],
  ranges: [[1, "Self Only"], [2, "Combat Range (5 yd)"], [4, "Medium Range (30 yd)"]],
  radii: [[8, "5 yd"], [13, "10 yd"]],
  spell_icons: [[1, "Temp"], [185, "Spell_Fire_FlameBolt"]],
};
const CAST_MS: Record<number, number> = { 4: 1500, 5: 2000 };
const RANGE_YD: Record<number, [number, number]> = { 1: [0, 0], 2: [0, 5], 4: [0, 30] };
const DURATION: Record<number, string> = { 1: "10 sec", 3: "1 min" };

/** What uses each (made up). */
const USERS: Record<number, [string, number, string][]> = {
  133: [["item", 2224, "Item Militia Dagger (2224)"], ["enchantment", 803, "Enchantment Fiery Weapon (803)"], ["creature", 448, "Creature Hogger (448): casts it"]],
};

function load(id: number) {
  const r = spells.get(id);
  if (!r) throw new Error(`there is no spell ${id}`);
  return {
    id,
    record: { parts: [{ table: TABLE, rows: [r] }], defaults: [[TABLE, spellRow(0, {})]], limits: [] },
    users: USERS[id] ?? [],
    in_client: id !== 20000,
    corrected: id === 2687 ? ["recoveryTime", "effectBasePoints1"] : [],
  };
}

/** A description with the few tokens the stand-in knows filled in from `r`. */
function describe(r: WRow): string | null {
  const amount = (k: string) => {
    const [base, dice, sides] = [num(r, `effectBasePoints${k}`), num(r, `effectBaseDice${k}`), num(r, `effectDieSides${k}`)];
    return sides > 1 ? `${base + dice} to ${base + sides}` : `${base + dice}`;
  };
  const text = str(r, "description")
    .replace(/\$[so]([123])/g, (_, k) => amount(k))
    .replace(/\$d/g, DURATION[num(r, "durationIndex")] ?? "0 sec");
  return text || null;
}

export const SPELL_TOPICS: Record<string, () => unknown> = {
  "spell.catalog": () => ({ spells: [...spells].map(([id, r]) => [id, str(r, "name"), str(r, "nameSubtext")]) }),
};

/** The calls the spell editor makes; `changed` says the list changed. */
export function spellCall(fn: string, args: any, changed: () => void): { value: unknown } | null {
  switch (fn) {
    case "spell.load":
      return { value: load(args.id) };
    case "spell.save":
      spells.set(args.id, args.record.parts.find((p: any) => p.table === TABLE).rows[0]);
      console.info("forge (mock) history:", args.label);
      changed();
      return { value: { saved: true, record: load(args.id) } };
    case "spell.next_id":
      return { value: Math.max(...spells.keys()) + 1 };
    case "spell.add": {
      const id = Math.max(...spells.keys()) + 1;
      const like = spells.get(args.like);
      const made = like ? (JSON.parse(JSON.stringify(like)) as WRow) : spellRow(id, {});
      for (const c of made) {
        if (c[0] === "entry") c[1] = { u: id };
        if (c[0] === "name") c[1] = { s: String(args.name).trim() };
      }
      spells.set(id, made);
      console.info("forge (mock) history:", `Add spell ${args.name} (${id})`);
      changed();
      return { value: id };
    }
    // The spell's tooltip, as the edited row would make it read.
    case "item.spell_as": {
      const r = args.row as WRow;
      const range = RANGE_YD[num(r, "rangeIndex")];
      return { value: { text: describe(r), range: range ?? null, melee: num(r, "rangeIndex") === 2, cast: CAST_MS[num(r, "castingTimeIndex")] ?? 0 } };
    }
  }
  return null;
}
