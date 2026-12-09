// Conditions (the `conditions` table) as the page knows them: every condition forge has, what
// each type checks (src/records/conditions/types.rs), and the one place a condition is put in
// words ("Carries 1 × Linen Cloth"), for the Conditions editor's list and header and for every
// condition id box (their lookup: ✏ and "✚ New condition…" open the Conditions editor).
//
//   const conds = useConditions();        // null until forge's catalog has come
//   conds.lookup                          // an IdBox's lookup: id → what it checks
//   conds.say(check)                      // a check in words
//
// A check is a condition's [type, value1, value2, value3, value4, flags].

import { useMemo } from "react";
import { useTopic } from "../bridge";
import { Lookup, Option } from "../kit/boxes";
import { CLASS_BITS, RACE_BITS } from "./classes";
import { useCreatureNames, useDbcNames, useItemNames, useQuestNames, useWorldNames } from "./names";
import { TARGETS } from "./targets";

/** One value a type reads: its column, label, kind (types.rs says what kinds mean) and ?. */
export type CondField = [column: string, label: string, kind: string, help: string];
/** `words` say what it checks; `not` the same reversed (types.rs says how they are written). */
export type CondType = { id: number; group: string; name: string; help: string; words: string; not: string; fields: CondField[] };
export type Check = [type: number, v1: number, v2: number, v3: number, v4: number, flags: number];

/** What forge sends (topic `condition.catalog`): every condition [id, …check], and the types. */
export type CondCatalog = {
  rows: [number, ...Check][];
  groups: string[];
  types: [number, string, string, string, string, string, CondField[]][];
  options: Record<string, [number, string][]>;
};

/** The flags' bits. */
export const REVERSE = 1;
export const SWAP = 2;
/** The columns of a check, in order. */
export const CHECK_COLUMNS = ["type", "value1", "value2", "value3", "value4", "flags"];

/** The names a value of each id kind is said with. */
export type Names = Record<string, Lookup>;

/** How deep a condition naming others says theirs ("All of: …"); past it, "condition N". */
const DEPTH = 2;

export class Conditions {
  readonly types: CondType[];
  readonly groups: string[];
  readonly options: Record<string, [number, string][]>;
  /** Every condition's check, by id. */
  private checks = new Map<number, Check>();
  /** Each check (as a key) → its condition: the table can't hold two alike. */
  private byCheck = new Map<string, number>();
  /** Every condition and what it checks, by id. */
  readonly said: [number, string][];
  /** The same as an IdBox's lookup (✏ opens the Conditions editor). */
  readonly lookup: Lookup;

  constructor(
    cat: CondCatalog,
    /** The names its values are said with, by kind (an id value's box looks in them too). */
    readonly names: Names,
  ) {
    this.types = cat.types.map(([id, group, name, help, words, not, fields]) => ({ id, group, name, help, words, not, fields }));
    this.groups = cat.groups;
    this.options = cat.options;
    for (const [id, ...check] of cat.rows) {
      this.checks.set(id, check);
      this.byCheck.set(check.join(","), id);
    }
    this.said = cat.rows.map(([id, ...check]) => [id, this.say(check)]);
    this.lookup = new Lookup(this.said, TARGETS.condition);
  }

  type(id: number): CondType | undefined {
    return this.types.find((t) => t.id === id);
  }

  /** The type dropdown: every type under its group. */
  typeOptions(): Option[] {
    return this.groups.flatMap((g) => this.types.filter((t) => t.group === g).map((t) => ({ value: t.id, label: t.name, hover: t.help, group: g })));
  }

  /** Another condition checking exactly `check` (not `not`), if there is one. */
  sameAs(check: Check, not: number): number | null {
    const id = this.byCheck.get(check.join(","));
    return id !== undefined && id !== not ? id : null;
  }

  /** Condition `id`'s check, if forge has it. */
  check(id: number): Check | undefined {
    return this.checks.get(id);
  }

  /** What `check` checks, in words; `negate`: said as what must not hold ("Hasn't turned in
   *  …"). A reversed condition is said with its type's reversed words, and "Not" says the
   *  condition it reverses that way. */
  say(check: Check, depth = 0, negate = false): string {
    const [type, ...rest] = check;
    const flags = check[5];
    const not = negate !== ((flags & REVERSE) !== 0);
    const inner = type === -3 ? this.checks.get(rest[0]) : undefined;
    let s: string;
    if (inner && depth < DEPTH) s = this.say(inner, depth + 1, !not);
    else {
      const t = this.type(type);
      s = t ? this.fill(t, rest.slice(0, 4), depth, not) : `${not ? "Not: " : ""}Unknown check ${type}`;
    }
    if (flags & SWAP) s += " (source and target swapped)";
    return s;
  }

  /** `t`'s words (its reversed ones, with `not`) with its values named. */
  private fill(t: CondType, values: number[], depth: number, not: boolean): string {
    const at = (col: string) => values[Number(col.replace("value", "")) - 1] ?? 0;
    const value = (f: CondField) => this.value(f[2], at(f[0]), depth);
    return (not ? t.not : t.words)
      .replace(/\{any\}/g, () => {
        // Every value set, joined by the later values' label ("or", "and").
        const set = t.fields.filter((f) => at(f[0]) !== 0);
        const join = ` ${t.fields[1]?.[1] ?? "or"} `;
        return set.length ? set.map(value).join(join) : "nothing";
      })
      .replace(/\{(\d)(~?)\}/g, (_, k, other) => {
        const f = t.fields.find((x) => x[0] === `value${k}`);
        if (!f) return String(values[Number(k) - 1] ?? 0);
        return other ? this.otherOption(f[2], at(f[0])) : value(f);
      });
  }

  /** The other option of a list of two (`{k~}`: "Doesn't know" for "Knows"). */
  private otherOption(kind: string, v: number): string {
    const pairs = this.options[kind.replace(/^choice:/, "")] ?? [];
    return pairs.find(([x]) => x !== v)?.[1] ?? String(v);
  }

  /** One value, by its kind. */
  private value(kind: string, v: number, depth: number): string {
    if (kind === "condition") {
      if (v === 0) return "nothing";
      const c = this.checks.get(v);
      return c && depth < DEPTH ? `(${this.say(c, depth + 1)})` : `condition ${v}`;
    }
    const list = kind.match(/^(choice|flags):(.+)$/);
    if (list) {
      const pairs = list[2] === "races" ? RACE_BITS : list[2] === "classes" ? CLASS_BITS : (this.options[list[2]] ?? []);
      if (list[1] === "choice") return pairs.find(([x]) => x === v)?.[1] ?? String(v);
      const on = pairs.filter(([b]) => v & b).map(([, n]) => n);
      return on.length ? on.join(" or ") : `any ${list[2] === "races" ? "race" : list[2] === "classes" ? "class" : "one"}`;
    }
    if (kind === "yesno") return v ? "yes" : "no";
    const lookup = this.names[kind];
    if (lookup) return v === 0 ? "nothing" : (lookup.name(v) ?? `${kind} ${v}`);
    return String(v);
  }
}

/** Every name a condition's values may need, by kind (each topic is followed while it's used). */
export function useConditionNames(): Names {
  const dbc = useDbcNames();
  const items = useItemNames();
  const quests = useQuestNames();
  const creatures = useCreatureNames();
  const objects = useTopic<[number, string][]>("names.objects");
  const world = useWorldNames();
  return useMemo(
    () => ({
      spell: dbc.spells,
      faction: dbc.factions,
      skill: dbc.skills,
      area: dbc.zones,
      map: dbc.maps,
      game_event: world.events,
      item: items,
      quest: quests,
      creature: creatures,
      object: new Lookup(objects ?? [], TARGETS.gameobject),
    }),
    [dbc, items, quests, creatures, objects, world],
  );
}

/** Every condition and what it checks (null until forge's catalog has come). */
export function useConditions(): Conditions | null {
  const cat = useTopic<CondCatalog>("condition.catalog");
  const names = useConditionNames();
  return useMemo(() => (cat ? new Conditions(cat, names) : null), [cat, names]);
}
