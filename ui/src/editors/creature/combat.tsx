// The creature editor's Combat rows: each stat's multiplier (on what its class has at its
// level) = what it has in game. Health's multiplier is picked from Blizzard's usual for
// its rank and level and the other values Blizzard commonly gave, or Custom (which alone
// shows a box); Damage is a box with Suggest. Also the rule that keeps a multiplier on the
// usual when the level, rank or Racial leader changes, and the attack speeds' box (seconds).
// The numbers are data/creatureStats.ts's.

import { useState } from "react";
import { Base, CreatureStats, Line, sameMultiplier, Usual } from "../../data/creatureStats";
import { float, int, Row, setFloat, setInt } from "../../data/record";
import { Choice, NumberBox, Option } from "../../kit/boxes";
import { RC, State } from "./shared";

/** A level's base and the level itself. */
type At = { base: Base; level: number };

/** One stat of a creature: its multiplier's column, and how its numbers read. */
type Stat = {
  col: string;
  /** Which of Blizzard's usual multipliers is this stat's (armor and mana have none). */
  usual?: "health" | "damage";
  /** How its multiplier is set besides typing it: picked from lines, or a Suggest button. */
  tune?: "lines" | "suggest";
  /** What it has in game with multiplier `mult`, at its lowest and highest level. */
  now(s: CreatureStats, r: Row, mult: number, lo: At, hi: At): string;
};

const whole = (n: number) => Math.round(n).toLocaleString("en-US");
const tenth = (n: number) => (Math.round(n * 10) / 10).toLocaleString("en-US");
/** "1,452–1,596", or the one number when both ends are the same. */
const span = (a: string, b: string) => (a === b ? a : `${a}–${b}`);

export const HEALTH: Stat = {
  col: "health_multiplier",
  usual: "health",
  tune: "lines",
  now: (s, _, mult, lo, hi) => `${span(whole(s.health(lo.base, mult)), whole(s.health(hi.base, mult)))} health`,
};

export const DAMAGE: Stat = {
  col: "damage_multiplier",
  usual: "damage",
  tune: "suggest",
  now(s, r, mult, lo, hi) {
    const [a, b] = [lo, hi].map((at) => s.hit(at.base, mult, float(r, "damage_variance")));
    const hit = (h: typeof a) => span(whole(h.least), whole(h.most));
    const seconds = int(r, "base_attack_time") / 1000;
    const perSecond = seconds > 0 ? `, ${span(tenth(a.average / seconds), tenth(b.average / seconds))} a second` : "";
    const hits = lo.level === hi.level ? `${hit(a)} a hit` : `${hit(a)} a hit at level ${lo.level}, ${hit(b)} at level ${hi.level}`;
    return `${hits}${perSecond}`;
  },
};

export const ARMOR: Stat = {
  col: "armor_multiplier",
  now: (s, _, mult, lo, hi) => `${span(whole(s.armor(lo.base, mult)), whole(s.armor(hi.base, mult)))} armor`,
};

export const MANA: Stat = {
  col: "mana_multiplier",
  now: (s, _, mult, lo, hi) => (hi.base.mana === 0 ? "no mana" : `${span(whole(s.mana(lo.base, mult)), whole(s.mana(hi.base, mult)))} mana`),
};

const STATS = [HEALTH, DAMAGE, ARMOR, MANA];

/** The levels its spawns have: the lowest and the highest. */
function levels(r: Row): [number, number] {
  const lo = Math.max(1, int(r, "level_min"));
  return [lo, Math.max(lo, int(r, "level_max"))];
}

/** Blizzard's usual multipliers for the creature as its row stands. */
const usualOf = (s: CreatureStats, r: Row): Usual | null => s.usual(int(r, "rank"), levels(r)[0], int(r, "racial_leader") !== 0);

/** A stat's row: [multiplier] = what it has in game. The multiplier is a box, or for
 *  Health a pick with a box only under Custom; Damage has Suggest after its result. Just the
 *  box until the tables are in, or for a class and level the server has no base for. */
export function StatRow({ c, st, stat }: { c: RC; st: State; stat: Stat }) {
  const r = c.row;
  const mult = float(r, stat.col);
  const set = (v: number) => c.setRow((x) => setFloat(x, stat.col, v));
  const box = <NumberBox decimal value={mult} onChange={set} />;
  const s = st.stats;
  const [lo, hi] = levels(r).map((level) => ({ level, base: s?.of(int(r, "unit_class"), level) ?? null }));
  if (!s || !lo.base || !hi.base) return <span className="row">{box}</span>;
  const [a, b] = [lo as At, hi as At];
  const lines = s.healthLines(int(r, "rank"), lo.level, int(r, "racial_leader") !== 0);
  return (
    <span className="row wrap">
      {stat.tune === "lines" ? <Lines key={c.loaded.id} lines={lines} mult={mult} onPick={set} /> : box}
      <span className="weak">{`= ${stat.now(s, r, mult, a, b)}`}</span>
      {stat.tune === "suggest" && stat.usual && <Suggest usual={usualOf(s, r)} of={stat.usual} mult={mult} result={(v) => stat.now(s, r, v, a, b)} onPick={set} />}
    </span>
  );
}

/** A multiplier as a pick: one of `lines`, or Custom, which alone shows a box to type one
 *  in. A value on no line is Custom; Custom picked by hand stays picked while the row is up,
 *  whatever is typed. With no lines (a boss) there is only Custom. */
function Lines(p: { lines: Line[]; mult: number; onPick(mult: number): void }) {
  const [byHand, setByHand] = useState(false);
  const CUSTOM = p.lines.length;
  const on = p.lines.findIndex((l) => sameMultiplier(l.mult, p.mult));
  const picked = byHand || on < 0 ? CUSTOM : on;
  const options: Option[] = [
    ...p.lines.map((l, i) => ({ value: i, label: `${l.label} × ${l.mult}`, hover: l.hover })),
    { value: CUSTOM, label: "Custom", hover: p.lines.length ? "A multiplier of its own" : "Blizzard set every boss by hand: there is no usual for one" },
  ];
  const pick = (i: number) => {
    setByHand(i === CUSTOM);
    if (i !== CUSTOM) p.onPick(p.lines[i].mult);
  };
  return (
    <>
      <Choice value={picked} options={options} onChange={pick} />
      {picked === CUSTOM && <NumberBox decimal value={p.mult} onChange={p.onPick} />}
    </>
  );
}

/** The button that sets Blizzard's usual multiplier: greyed while the value is on it, or
 *  when there is none. */
function Suggest(p: { usual: Usual | null; of: "health" | "damage"; mult: number; result(mult: number): string; onPick(mult: number): void }) {
  const value = p.usual?.[p.of];
  const off = value !== undefined && !sameMultiplier(p.mult, value);
  const hover =
    value === undefined
      ? "Blizzard set every boss by hand: there is no usual for one"
      : off
        ? `× ${value} = ${p.result(value)}: Blizzard's usual for ${p.usual!.of}`
        : `It has Blizzard's usual for ${p.usual!.of}: × ${value}`;
  return (
    <button className="small" disabled={!off} title={hover} onClick={() => off && p.onPick(value)}>
      Suggest
    </button>
  );
}

/** A time the database keeps in milliseconds (an attack speed), typed in seconds. */
export function Seconds({ c, col }: { c: RC; col: string }) {
  return <NumberBox decimal min={0} value={int(c.row, col) / 1000} onChange={(v) => c.setRow((r) => setInt(r, col, Math.round(v * 1000)))} />;
}

/** A multiplier that was on Blizzard's usual stays on it when the creature's level, rank or
 *  Racial leader changes (`was` → `now`); one set by hand, or changed in the same edit, is
 *  left alone. */
export function followUsual(s: CreatureStats | null, was: Row | undefined, now: Row) {
  if (!s || !was) return;
  const [before, after] = [usualOf(s, was), usualOf(s, now)];
  if (!before || !after) return;
  for (const stat of STATS) {
    if (!stat.usual) continue;
    const [from, to] = [before[stat.usual], after[stat.usual]];
    const kept = sameMultiplier(float(was, stat.col), from) && sameMultiplier(float(now, stat.col), from);
    if (kept && !sameMultiplier(from, to)) setFloat(now, stat.col, to);
  }
}

/** The multipliers a new creature of this rank and level starts with: Blizzard's usual, else 1. */
export function startingMultipliers(s: CreatureStats | null, rank: number, level: number) {
  const usual = s?.usual(rank, level, false);
  return { health_multiplier: usual?.health ?? 1, damage_multiplier: usual?.damage ?? 1 };
}
