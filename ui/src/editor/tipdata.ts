// What only the client's files know of a tooltip, asked from forge once and kept: the
// game's own lines of text (GlobalStrings.lua, by key), each kind of item's name on the type
// line, what each spell does and what each set is (asked again when forge changes a set or
// a spell). forge's side is src/web/tooltip.rs. The item editor's tooltip, the item set
// editor's and the spell editor's are written from it.
//
//   const tip = useTipData(spells, set);     asks for what it lacks, draws again when it's in
//   tip.say("ITEM_MIN_LEVEL", 40)            "Requires Level 40" (null: the client lacks the key)
//   setLines(tip, set, itemName, skillName)  a set's block of the tooltip

import { useEffect } from "react";
import { call, on } from "../bridge";
import { TIP, TipLine } from "../kit/gametip";
import { Signal, useSignal } from "../kit/signal";
import { useReading } from "./settle";

/** An item set as its tooltip block shows it. */
export type ItemSet = { name: string; items: number[]; bonuses: [pieces: number, text: string][]; skill: number; skill_rank: number };
type Words = { strings: Record<string, string>; kinds: [cls: number, subclass: number, name: string, hidden: boolean][] };

/** Every key the tooltip can say (forge sends only these). */
const KEYS = [
  "ITEM_CONJURED", "ITEM_BIND_ON_PICKUP", "ITEM_BIND_ON_EQUIP", "ITEM_BIND_ON_USE", "ITEM_BIND_QUEST", "ITEM_UNIQUE",
  "ITEM_UNIQUE_MULTIPLE", "ITEM_STARTS_QUEST", "LOCKED", "LOCKED_WITH_ITEM", "LOCKED_WITH_SPELL_KNOWN", "CONTAINER_SLOTS",
  "INVTYPE_HEAD", "INVTYPE_NECK", "INVTYPE_SHOULDER", "INVTYPE_BODY", "INVTYPE_CHEST", "INVTYPE_WAIST", "INVTYPE_LEGS",
  "INVTYPE_FEET", "INVTYPE_WRIST", "INVTYPE_HAND", "INVTYPE_FINGER", "INVTYPE_TRINKET", "INVTYPE_WEAPON", "INVTYPE_SHIELD",
  "INVTYPE_RANGED", "INVTYPE_CLOAK", "INVTYPE_2HWEAPON", "INVTYPE_TABARD", "INVTYPE_ROBE", "INVTYPE_WEAPONMAINHAND",
  "INVTYPE_WEAPONOFFHAND", "INVTYPE_HOLDABLE", "INVTYPE_AMMO", "INVTYPE_THROWN", "INVTYPE_RANGEDRIGHT", "INVTYPE_RELIC",
  "DAMAGE_TEMPLATE", "SINGLE_DAMAGE_TEMPLATE", "DAMAGE_TEMPLATE_WITH_SCHOOL", "AMMO_DAMAGE_TEMPLATE", "AMMO_SCHOOL_DAMAGE_TEMPLATE",
  "PLUS_DAMAGE_TEMPLATE", "PLUS_SINGLE_DAMAGE_TEMPLATE", "PLUS_DAMAGE_TEMPLATE_WITH_SCHOOL", "PLUS_AMMO_DAMAGE_TEMPLATE",
  "PLUS_AMMO_SCHOOL_DAMAGE_TEMPLATE", "SPEED", "DPS_TEMPLATE", "ARMOR_TEMPLATE", "SHIELD_BLOCK_TEMPLATE",
  "ITEM_MOD_STRENGTH", "ITEM_MOD_AGILITY", "ITEM_MOD_STAMINA", "ITEM_MOD_INTELLECT", "ITEM_MOD_SPIRIT", "ITEM_MOD_HEALTH", "ITEM_MOD_MANA",
  "ITEM_RESIST_ALL", "ITEM_RESIST_SINGLE", "SPELL_SCHOOL0_CAP", "SPELL_SCHOOL1_CAP", "SPELL_SCHOOL2_CAP", "SPELL_SCHOOL3_CAP",
  "SPELL_SCHOOL4_CAP", "SPELL_SCHOOL5_CAP", "SPELL_SCHOOL6_CAP", "ITEM_RANDOM_ENCHANT", "DURABILITY_TEMPLATE",
  "ITEM_DURATION_DAYS", "ITEM_DURATION_HOURS", "ITEM_DURATION_MIN", "ITEM_DURATION_SEC", "ITEM_RACES_ALLOWED", "ITEM_CLASSES_ALLOWED",
  "RACE_CLASS_ONLY", "ITEM_MIN_LEVEL", "ITEM_MIN_SKILL", "ITEM_REQ_SKILL", "ITEM_REQ_REPUTATION",
  ...[1, 2, 3, 4, 5, 6, 7, 8].map((n) => `FACTION_STANDING_LABEL${n}`),
  ...[5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18].flatMap((n) => [`PVP_RANK_${n}_0`, `PVP_RANK_${n}_1`]),
  "ITEM_SPELL_TRIGGER_ONUSE", "ITEM_SPELL_TRIGGER_ONEQUIP", "ITEM_SPELL_TRIGGER_ONPROC", "ITEM_SPELL_CHARGES", "ITEM_SPELL_CHARGES_P1",
  "ITEM_SET_NAME", "ITEM_SET_BONUS_GRAY", "ITEM_OPENABLE", "ITEM_READABLE",
  // A spell's own tooltip.
  "MANA_COST", "RAGE_COST", "FOCUS_COST", "ENERGY_COST", "HAPPINESS_COST", "HEALTH_COST", "SPELL_RANGE", "SPELL_PASSIVE",
  "SPELL_CAST_TIME_SEC", "SPELL_CAST_TIME_MIN", "SPELL_CAST_TIME_INSTANT", "SPELL_CAST_TIME_INSTANT_NO_MANA", "SPELL_CAST_CHANNELED",
  "SPELL_ON_NEXT_SWING", "SPELL_RECAST_TIME_SEC", "SPELL_RECAST_TIME_MIN",
];

/** A template's holes filled as the game's printf does: `%d`, `%s`, `%c`, `%g`, `%.3g`,
 *  `%.1f`, a place given as `%2$s`; `%%` is a percent sign. A hole with nothing to fill it
 *  stays. */
export function fill(template: string, args: (string | number)[]): string {
  let next = 0;
  return template.replace(/%(?:(\d+)\$)?(?:\.(\d+))?([dsfgc%])/g, (hole, place, decimals, kind) => {
    if (kind === "%") return "%";
    const arg = args[place ? Number(place) - 1 : next++];
    if (arg === undefined) return hole;
    if (typeof arg === "string") return arg;
    if (kind === "f") return arg.toFixed(decimals === undefined ? 6 : Number(decimals));
    if (kind === "g") return String(Number(arg.toPrecision(decimals === undefined ? 6 : Math.max(1, Number(decimals)))));
    return String(Math.trunc(arg));
  });
}

class TipData {
  /** Something asked for came in. */
  readonly changed = new Signal();
  /** null = forge couldn't read them (the tooltip then shows the name alone). */
  private words: Words | null | undefined;
  private kinds = new Map<string, { name: string; hidden: boolean }>();
  /** By id; null = it has no description (or couldn't be read). Asked ones wait as undefined. */
  private readonly spells = new Map<number, string | null | undefined>();
  private readonly sets = new Map<number, ItemSet | null | undefined>();
  private asked = false;
  /** Goes up each time the sets kept here are dropped. */
  setsAsOf = 0;
  /** Goes up each time the spells kept here are dropped. */
  spellsAsOf = 0;

  /** forge changed a set: the ones kept are out of date (whoever shows one asks again). */
  forgetSets() {
    this.sets.clear();
    this.setsAsOf++;
    this.changed.tell();
  }

  /** forge changed a spell: what the kept ones do is out of date. */
  forgetSpells() {
    this.spells.clear();
    this.spellsAsOf++;
    this.changed.tell();
  }

  /** Ask forge for what these need and isn't here or on its way. */
  want(spells: number[], set: number) {
    if (!this.asked) {
      this.asked = true;
      this.ask<Words>("item.words", { keys: KEYS }, (w) => {
        this.words = w;
        this.kinds = new Map((w?.kinds ?? []).map(([c, s, name, hidden]) => [`${c}/${s}`, { name, hidden }]));
      });
    }
    const lacking = spells.filter((id) => !this.spells.has(id));
    if (lacking.length) {
      for (const id of lacking) this.spells.set(id, undefined);
      const asOf = this.spellsAsOf;
      this.ask<[number, string | null][]>("item.spell_lines", { spells: lacking }, (lines) => {
        if (asOf !== this.spellsAsOf) return;
        const text = new Map(lines ?? []);
        for (const id of lacking) this.spells.set(id, text.get(id) ?? null);
      });
    }
    if (set !== 0 && !this.sets.has(set)) {
      this.sets.set(set, undefined);
      const asOf = this.setsAsOf;
      // An answer about the sets as they were before a change is dropped.
      this.ask<ItemSet | null>("item.set", { id: set }, (s) => asOf === this.setsAsOf && this.sets.set(set, s));
    }
  }

  /** Everything `want` asked of these is in. */
  ready(spells: number[], set: number): boolean {
    return this.words !== undefined && spells.every((id) => this.spells.get(id) !== undefined) && (set === 0 || this.sets.get(set) !== undefined);
  }

  /** The game's line under `key` with its holes filled; null when the client has no such line. */
  say(key: string, ...args: (string | number)[]): string | null {
    const template = this.words?.strings[key];
    return template === undefined ? null : fill(template, args);
  }

  /** A kind of item's name on the type line ("Sword"; `hidden`: the game leaves it out). */
  kind(cls: number, subclass: number): { name: string; hidden: boolean } | undefined {
    return this.kinds.get(`${cls}/${subclass}`);
  }

  /** "Requires Engineering (225)", or without the number when any skill in it will do. */
  needsSkill(name: string, rank: number): string | null {
    return rank > 0 ? this.say("ITEM_MIN_SKILL", name, rank) : this.say("ITEM_REQ_SKILL", name);
  }

  /** What the spell does, as a Use / Equip line says it. */
  spell(id: number): string | null {
    return this.spells.get(id) ?? null;
  }

  set(id: number): ItemSet | null {
    return this.sets.get(id) ?? null;
  }

  /** One question to forge: `land` takes its answer (null when forge couldn't answer). */
  private ask<T>(fn: string, args: Record<string, unknown>, land: (answer: T | null) => void) {
    const done = (answer: T | null) => {
      land(answer);
      this.changed.tell();
    };
    void call<T>(fn, args).then(done, () => done(null));
  }
}

const tipData = new TipData();
on("item.sets", () => tipData.forgetSets());
on("item.spells", () => tipData.forgetSpells());

/** The tooltip's data for an item with these spells and this set (0 = none): asked for as
 *  needed; the editor waits for it when a record opens, as for any part that reads its own. */
export function useTipData(spells: number[], set: number): TipData {
  const key = `${spells.join(",")}/${set}`;
  useSignal(tipData.changed);
  useEffect(() => tipData.want(spells, set), [key, tipData.setsAsOf, tipData.spellsAsOf]); // eslint-disable-line react-hooks/exhaustive-deps
  useReading(!tipData.ready(spells, set));
  return tipData;
}
export type { TipData };

/** A set's block of a tooltip, for an item fresh in a bag (no piece counts as worn): its
 *  name with how many pieces it has, the skill its bonuses need, each piece, then what
 *  wearing several gives, by how many. `itemName` and `skillName` name ids (undefined: no
 *  line, as in the game). */
export function setLines(
  tip: TipData,
  set: ItemSet,
  itemName: (entry: number) => string | undefined,
  skillName: (id: number) => string | undefined,
): TipLine[] {
  const lines: TipLine[] = [];
  const add = (text: string | null, color?: string) => {
    if (text !== null) lines.push({ text, color });
  };
  add(tip.say("ITEM_SET_NAME", set.name, 0, set.items.length), TIP.gold);
  const skill = skillName(set.skill);
  if (skill !== undefined) add(tip.needsSkill(skill, set.skill_rank));
  for (const piece of set.items) {
    const name = itemName(piece);
    if (name !== undefined) add(`  ${name}`, TIP.gray);
  }
  add("");
  for (const [pieces, does] of set.bonuses) add(tip.say("ITEM_SET_BONUS_GRAY", pieces, does), TIP.gray);
  return lines;
}
