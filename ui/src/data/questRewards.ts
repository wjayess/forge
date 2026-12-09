// Quest rewards as Blizzard set them (design: copy Blizzard's process; the same rules
// as src/quest_rewards.rs, on the tables forge sends in quest.catalog).
//
// Blizzard's quest XP is one of 7 steps of a per-level amount (10, 25, 50, 75, 100, 125, 150%):
// 99% of the game's quests sit exactly on one. The step was a designer's pick, so the editor
// has the designer pick it ("Importance") and the rest follows Blizzard's numbers:
// - XP = xp[level][step];
// - money instead of XP at max level = max_money[level][step];
// - money is typed: Blizzard's own amounts vary (half its quests of a level share one), so
//   Suggest only offers the level's usual amount (usual_money); the wizard still picks a
//   multiple of it;
// - "Blizzard quests like this" (`like`): how Blizzard's quests of the same shape were rewarded.
// A stored value off these tables is "Unusual" and kept until one is picked.

import { int, Row } from "./record";

export type RewardTables = {
  /** Per level 1–60, the XP of steps 10% … 150%. */
  xp: number[][];
  max_money: number[][];
  usual_money: number[];
  /** kind, place in a chain, quest type, quests per step (no XP … 150%), of them giving money. */
  shapes: [number, number, number, number[], number][];
};

/** The steps: 0 = no XP, then 10% … 150%. */
export const STEPS: [string, string][] = [
  ["No XP", "gives no XP"],
  ["Breadcrumb", "10%: sends the player on (talk to someone, a chain's first step)"],
  ["Errand", "25%: a small step in a chain"],
  ["Minor", "50%: a side step"],
  ["Notable", "75%"],
  ["Normal", "100%: a full quest"],
  ["Major", "125%: a big one, a group or dungeon quest"],
  ["Finale", "150%: a chain's end, an elite or dungeon finale"],
];
const PERCENT = ["", "10%", "25%", "50%", "75%", "100%", "125%", "150%"];

/** "Normal (100%)". */
export const stepName = (s: number) => (s === 0 ? STEPS[0][0] : `${STEPS[s][0]} (${PERCENT[s]})`);

/** The tables' row for a quest level (above 60 uses 60); null for levels they can't price
 *  (0, or −1 = the player's level). */
const levelRow = (level: number) => (level >= 1 ? Math.min(level, 60) - 1 : null);

export function xp(t: RewardTables, level: number, step: number): number | null {
  if (step === 0) return 0;
  const l = levelRow(level);
  return l === null ? null : (t.xp[l]?.[step - 1] ?? null);
}

/** The step a stored XP is on; null = unusual. */
export function stepOf(t: RewardTables, level: number, value: number): number | null {
  if (value <= 0) return 0;
  const l = levelRow(level);
  if (l === null || !t.xp[l]) return null;
  const k = t.xp[l].indexOf(value);
  return k < 0 ? null : k + 1;
}

export function maxLevelMoney(t: RewardTables, level: number, step: number): number | null {
  if (step === 0) return 0;
  const l = levelRow(level);
  return l === null ? null : (t.max_money[l]?.[step - 1] ?? null);
}

/** The money choices: none, or a multiple of the level's usual amount. */
export const MONEY: [string, number][] = [["None", 0], ["½×", 0.5], ["1×", 1], ["2×", 2], ["3×", 3]];

/** Rounded the way Blizzard's amounts are (5 copper, or 50 past 10s). */
function roundMoney(c: number): number {
  const q = c < 1000 ? 5 : 50;
  return Math.max(q, Math.round(c / q) * q);
}

export function usualMoney(t: RewardTables, level: number): number | null {
  const l = levelRow(level);
  return l === null ? null : (t.usual_money[l] ?? null);
}

/** What Suggest puts in: the level's usual amount, rounded as Blizzard's are. */
export function suggestedMoney(t: RewardTables, level: number): number | null {
  const u = usualMoney(t, level);
  return u === null ? null : roundMoney(u);
}

export function money(t: RewardTables, level: number, choice: number): number | null {
  if (choice === 0) return 0;
  const u = usualMoney(t, level);
  return u === null ? null : roundMoney(u * MONEY[choice][1]);
}

/** The choice a stored money reward is; null = unusual. Money to pay (negative) is none. */
export function moneyChoice(t: RewardTables, level: number, now: number): number | null {
  if (now <= 0) return 0;
  for (let c = 1; c < MONEY.length; c++) if (money(t, level, c) === now) return c;
  return null;
}

/** What a quest is like: kind (0 talk only, 1 delivers an item, 2 objectives), place in a chain
 *  (0 standalone, 1 start, 2 middle, 3 end), quest type. */
export type Shape = { kind: number; pos: number; typ: number };

/** `explore`: it has area triggers to reach; `ledTo`: another quest's Next in chain is it. */
export function shapeOf(q: Row, explore: boolean, ledTo: boolean): Shape {
  const any = (col: string, n: number) => [...Array(n).keys()].some((i) => int(q, `${col}${i + 1}`) !== 0);
  const objectives = any("ReqCreatureOrGOId", 4) || any("ReqItemId", 4) || explore;
  const kind = objectives ? 2 : any("ReqSourceId", 4) ? 1 : 0;
  const before = ledTo || int(q, "PrevQuestId") !== 0;
  const after = int(q, "NextQuestInChain") > 0;
  const pos = before ? (after ? 2 : 3) : after ? 1 : 0;
  return { kind, pos, typ: Math.min(255, Math.max(0, int(q, "Type"))) };
}

/** How Blizzard rewarded quests of a shape. */
export type Like = { steps: number[]; money: number; quests: number; what: string };

const KIND = ["talk-only", "delivery", "objective"];
const POS = ["standalone", "chain-start", "mid-chain", "chain-end"];
const TYPE: Record<number, string> = { 1: "elite ", 21: "life ", 41: "PvP ", 62: "raid ", 81: "dungeon ", 82: "world event ", 83: "legendary ", 84: "escort " };
/** Enough quests to go by. */
const ENOUGH = 15;

/** Blizzard's quests like this one: the same kind, place and type; with too few, the same kind
 *  and place; then the same kind. */
export function like(t: RewardTables, s: Shape): Like {
  const k = Math.min(s.kind, 2);
  const tries: [(c: RewardTables["shapes"][number]) => boolean, string][] = [
    [(c) => c[0] === s.kind && c[1] === s.pos && c[2] === s.typ, `${POS[s.pos]} ${TYPE[s.typ] ?? ""}${KIND[k]} quests`],
    [(c) => c[0] === s.kind && c[1] === s.pos, `${POS[s.pos]} ${KIND[k]} quests`],
    [(c) => c[0] === s.kind, `${KIND[k]} quests`],
  ];
  let last: Like = { steps: Array(8).fill(0), money: 0, quests: 0, what: "" };
  for (const [f, what] of tries) {
    const steps = Array(8).fill(0);
    let m = 0;
    for (const c of t.shapes.filter(f)) {
      c[3].forEach((n, i) => (steps[i] += n));
      m += c[4];
    }
    last = { steps, money: m, quests: steps.reduce((a, b) => a + b, 0), what };
    if (last.quests >= ENOUGH) return last;
  }
  return last;
}

/** The step most of them used. */
export function usualStep(l: Like): number {
  let best = 5;
  for (let s = 0; s < 8; s++) if (l.steps[s] > l.steps[best]) best = s;
  return best;
}

/** "Breadcrumb 49% · Errand 19% · Minor 15%": the three most used steps. */
export function top(l: Like): string {
  return [...Array(8).keys()]
    .filter((s) => l.steps[s] > 0)
    .sort((a, b) => l.steps[b] - l.steps[a])
    .slice(0, 3)
    .map((s) => `${STEPS[s][0]} ${Math.floor((l.steps[s] * 100) / Math.max(1, l.quests))}%`)
    .join(" · ");
}
