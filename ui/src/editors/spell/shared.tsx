// What every part of the spell editor uses: what forge sends, the spell's row, an effect's
// columns, and an effect's amount as the server works it out.

import type { DbcNames } from "../../data/names";
import { int, Row, setInt } from "../../data/record";
import { mainRow } from "../../editor/fields";
import type { Slots } from "../../editor/slots";
import type { Ctx, RowCtx } from "../../editor/spec";
import { Lookup, Option, options } from "../../kit/boxes";
import type { ListItem } from "../../kit/recordlist";
import { auraName, effectName, effectShape, POWERS } from "./kinds";

/** The server's spell table: the row of a spell's the server uses is the one edited (with
 *  the server's corrections, `spell_mod` and `spell_effect_mod`, already in it). */
export const SPELLS = "spell_template";

// ── What forge sends ─────────────────────────────────────────────────────────�

export type Catalog = {
  /** id, name, rank */
  spells: [number, string, string][];
};
export type Extra = {
  /** What uses it: kind ("item", "enchantment", "creature", "spell"), id, line. */
  users: [string, number, string][];
  /** The game's own files have it too (false: only the server knows it). */
  in_client: boolean;
  /** The columns the server corrects for this spell. */
  corrected: string[];
};
export type C = Ctx<Extra>;
export type RC = RowCtx<Extra>;

/** A spell as lists name it: "Fireball (Rank 3)". */
const ranked = (name: string, rank: string) => (rank ? `${name || "(no name)"} (${rank})` : name || "(no name)");

export function names(cat: Catalog | undefined) {
  return {
    list: (cat?.spells ?? []).map(([id, name, rank]): ListItem => {
      const text = ranked(name, rank);
      return { id, text, lc: text.toLowerCase() };
    }),
  };
}
export type Names = ReturnType<typeof names>;

/** The names the editor shows besides its own catalog. */
export type State = { dbc: DbcNames; items: Lookup; creatures: Lookup; objects: Lookup };

// ── The spell's row ──────────────────────────────────────────────────────────────

export const { row, setRow, rowCtx } = mainRow<Extra>(SPELLS);

/** `school`. */
export const SCHOOLS: Option[] = options([
  [0, "Physical"],
  [1, "Holy"],
  [2, "Fire"],
  [3, "Nature"],
  [4, "Frost"],
  [5, "Shadow"],
  [6, "Arcane"],
]);

/** `powerType`'s value for a spell paid in health. */
export const HEALTH = 4294967294;
/** `powerType`'s value for rage, which the cost keeps in tenths. */
export const RAGE = 1;
export const COSTS: Option[] = [...POWERS, { value: HEALTH, label: "Health" }];

/** `list` with a line for `value` when none of its lines is it (a number nothing names). */
export const withValue = (list: Option[], value: number, thing: string): Option[] =>
  list.some((o) => o.value === value) ? list : [...list, { value, label: `${thing} ${value}` }];

/** Bits of `attributes` and `attributesEx` the tooltip reads. */
export const ATTRIBUTE = { nextSwing: 0x4 | 0x400, passive: 0x40 } as const;
export const ATTRIBUTE_EX = { channeled: 0x4 | 0x40 } as const;

// ── An effect ────────────────────────────────────────────────────────────────────

/** How many effects a spell holds. */
export const EFFECT_SLOTS = 3;

/** Every column an effect has, as its name before the effect's number. */
const EFFECT_COLUMNS = [
  "effect", "effectDieSides", "effectBaseDice", "effectDicePerLevel", "effectRealPointsPerLevel", "effectBasePoints",
  "effectBonusCoefficient", "effectMechanic", "effectImplicitTargetA", "effectImplicitTargetB", "effectRadiusIndex",
  "effectApplyAuraName", "effectAmplitude", "effectMultipleValue", "effectChainTarget", "effectItemType", "effectMiscValue",
  "effectTriggerSpell", "effectPointsPerComboPoint", "dmgMultiplier",
];

export const EFFECT_BOX: Slots = {
  title: "Effects",
  help: "What the spell does when it lands: up to three effects, each with its own targets. Click one to see and change all of it beside the list. A spell with no effect does nothing.",
  n: EFFECT_SLOTS,
  cols: EFFECT_COLUMNS,
  used: 1,
  full: "A spell has at most three effects",
  columns: [{ heading: "Effect", help: "What each effect does. Click one to see and change all of it beside the list.", fill: true, least: 60 }],
};

/** Effect `k`'s column `stem` ("effectMiscValue" → "effectMiscValue2"). */
export const column = (stem: string, k: number) => `${stem}${k}`;

/** Effect `k`'s amount, least and most, as the server works it out for a caster of the
 *  spell's own level (SpellCaster::CalculateSpellEffectValue): the base points plus a die
 *  rolled between the base dice and the die sides, or plus the base dice alone when the die
 *  has no more than one side. */
export function amount(r: Row, k: number): [least: number, most: number] {
  const [base, dice, sides] = [int(r, column("effectBasePoints", k)), int(r, column("effectBaseDice", k)), int(r, column("effectDieSides", k))];
  if (sides <= 1) return [base + dice, base + dice];
  return [base + Math.min(dice, sides), base + Math.max(dice, sides)];
}

/** Give effect `k` that amount, kept as the game's own spells keep theirs: a die from 1. */
export function setAmount(r: Row, k: number, least: number, most: number) {
  setInt(r, column("effectBasePoints", k), least - 1);
  setInt(r, column("effectBaseDice", k), 1);
  setInt(r, column("effectDieSides", k), Math.max(1, most - least + 1));
}

/** An effect in a few words, for the list: its kind, or the aura it applies. */
export function effectWords(r: Row, k: number): string {
  const kind = int(r, column("effect", k));
  return effectShape(kind)?.aura ? auraName(int(r, column("effectApplyAuraName", k))) : effectName(kind);
}
