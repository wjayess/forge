// What every part of the quest editor uses: what forge sends, what quest_template's numbers
// mean (VMaNGOS), the names ids are looked up in, and the boxes on the edited quest row.

import { int, setInt } from "../../data/record";
import { TARGETS } from "../../data/targets";
import { DbcNames } from "../../data/names";
import * as R from "../../data/questRewards";
import { GoTo } from "../../editor/spawns";
import type { Ctx } from "../../editor/spec";
import { mainRow } from "../../editor/fields";
import { IdBox, Lookup, NumberBox } from "../../kit/boxes";
import { ListItem } from "../../kit/recordlist";

export const T = "quest_template";
export const LOCALES = "locales_quest";
export const TRIGGERS = "areatrigger_involvedrelation";
export const EVENTS = "game_event_quest";

// ── What forge sends ────────────────────────────────────────────────────────────────────────────

/** entry, title, level, min level, zone (negative = category), next in chain */
type Summary = [number, string, number, number, number, number];
export type Catalog = { quests: Summary[]; objects: [number, string, number][]; questgivers: number[]; rewards: R.RewardTables };
/** item, from an object (else a creature), source entry, chance %, quest only */
export type Drop = [number, boolean, number, number, boolean];
export type Extra = {
  patch: number;
  effective: number | null;
  item_starters: number[];
  /** quest_start_scripts / quest_end_scripts steps: [delay ms, command, comment]. */
  scripts: Record<string, [string, string, string][]>;
  drops: Drop[];
};
export type C = Ctx<Extra>;

// ── What its numbers mean (VMaNGOS) ─────────────────────────────────────────────────────────────

export const QUEST_FLAGS: [number, string][] = [
  [0x1, "Stay alive"], [0x2, "Party accept"], [0x4, "Exploration"], [0x8, "Sharable"], [0x20, "Epic"],
  [0x40, "Raid"], [0x100, "Deliver more"], [0x200, "Hidden rewards"], [0x400, "Auto-rewarded"],
];
export const SPECIAL_FLAGS: [number, string][] = [[0x1, "Repeatable"], [0x2, "Explore or event"]];
export const METHODS: [number, string][] = [[0, "Autocomplete (no objectives)"], [1, "Disabled"], [2, "Normal"]];
/** `GAMEOBJECT_TYPE_QUESTGIVER`: the only object type the server takes as a quest giver. */
const QUESTGIVER_OBJECT = 2;
/** locales_quest columns (without `_locN`), their names, and whether they're long. */
export const LOCALE_TEXTS: [string, string, string, boolean?][] = [
  ["Title", "Title", "The title in the picked language. Empty = the English one."],
  ["Details", "Description", "The description in the picked language. Empty = the English one.", true],
  ["Objectives", "Objectives", "The quest log's objectives in the picked language. Empty = the English ones.", true],
  ["RequestItemsText", "Progress", "The progress text in the picked language. Empty = the English one.", true],
  ["OfferRewardText", "Completion", "The completion text in the picked language. Empty = the English one.", true],
  ["EndText", "End text", "The end text in the picked language. Empty = the English one."],
  ...[1, 2, 3, 4].map((i): [string, string, string] => [`ObjectiveText${i}`, `Objective ${i}`, `Objective line ${i} in the picked language. Empty = the English one.`]),
];

const NO_TABLES: R.RewardTables = { xp: [], max_money: [], usual_money: [], shapes: [] };

// ── Names ───────────────────────────────────────────────────────────────────────────────────────

export function names(cat: Catalog | undefined) {
  const all = cat?.quests ?? [];
  const list: ListItem[] = all.map(([id, title, level, min]) => ({
    id,
    text: `${title || "(untitled)"}  [${level}]`,
    lc: title.toLowerCase(),
    more: `Level ${level}, from level ${min}`,
  }));
  const objects = cat?.objects ?? [];
  return {
    list,
    quests: new Lookup(all.map(([id, t]) => [id, t]), TARGETS.quest),
    objects: new Lookup(objects.map(([id, n]) => [id, n]), TARGETS.gameobject),
    /** Quest-giver objects: the only ones that can start or end a quest. */
    givers: new Lookup(objects.filter(([, , t]) => t === QUESTGIVER_OBJECT).map(([id, n]) => [id, n]), TARGETS.gameobject),
    questgivers: new Set(cat?.questgivers ?? []),
    /** Quests another quest's Next in chain points at. */
    ledTo: new Set(all.map((q) => q[5]).filter((n) => n > 0)),
    rewards: cat?.rewards ?? NO_TABLES,
  };
}
export type Names = ReturnType<typeof names>;

export type State = { dbc: DbcNames; creatures: Lookup; items: Lookup };
export type All = { n: Names; st: State };

// ── Shared bits ─────────────────────────────────────────────────────────────────────────────────

export const { row, setRow, rowCtx } = mainRow<Extra>(T);
export const range = (c: C, col: string): [number, number] => c.loaded.record.limits[`${T}.${col}`] ?? [-2147483648, 2147483647];

/** A number box on the edited quest row. */
export function Num(p: { c: C; col: string; width?: number }) {
  const r = row(p.c);
  if (!r) return null;
  const [lo, hi] = range(p.c, p.col);
  return <NumberBox width={p.width} value={int(r, p.col)} min={lo} max={hi} onChange={(v) => setRow(p.c, (x) => setInt(x, p.col, v))} />;
}

/** An id box on the edited quest row (`negative`: the column holds it negated). */
export function Id(p: { c: C; col: string; lookup: Lookup; negative?: boolean }) {
  const r = row(p.c);
  if (!r) return null;
  const v = int(r, p.col);
  const sign = p.negative || v < 0 ? -1 : 1;
  return <IdBox value={Math.abs(v)} lookup={p.lookup} onChange={(x) => setRow(p.c, (r) => setInt(r, p.col, sign * x))} />;
}


/** 🎯 to an NPC or object that starts, ends or is an objective of the quest. */
export function NpcGoTo({ c, id, object }: { c: C; id: number; object: boolean }) {
  if (id <= 0) return null;
  return <GoTo kind={object ? "gameobject" : "creature"} entry={id} leaveTo={c.leaveTo} />;
}

