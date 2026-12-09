// A creature's stats as the server works them out, and Blizzard's usual multipliers.
//
// VMaNGOS (Creature::InitStatsForLevel): each stat is what the creature's class has at its
// level (creature_classlevelstats) times the template's multiplier for it. Rank and Racial
// leader change nothing on the server; they are what Blizzard picked the multiplier by:
// - a normal or rare creature's health × rises with its level (1 to 20, 1.35 at 60);
// - an elite's health × is 3, its damage × rises with its level (1.7 to 37, 5 at 60);
// - every racial leader has health × 300 and damage × 15;
// - a boss has no usual: each was set by hand.
// Health set by hand mostly sits on a few more round values (RUNGS): with the usual they
// cover 77% of Blizzard's creatures, so Health is picked from those lines, or Custom.
// The tables come from forge (the call creature.stats, src/records/creatures/stats.rs).

import { useEffect, useState } from "react";
import { call } from "../bridge";

/** class, level, health, mana, armor, melee damage, ranged damage */
type BaseRow = [number, number, number, number, number, number, number];
type PerLevel = { health: number[]; damage: number[] };
export type StatTables = { base: BaseRow[]; usual: { normal: PerLevel; elite: PerLevel; leader: [number, number] } };

/** What a class has at a level, before a creature's multipliers. */
export type Base = { health: number; mana: number; armor: number; damage: number };
/** The multipliers Blizzard usually gave, and whom they are usual for ("an elite of level 60"). */
export type Usual = { health: number; damage: number; of: string };
/** A line Health can be picked from: a multiplier Blizzard commonly gave, and who has it. */
export type Line = { label: string; mult: number; hover: string };
/** A melee hit: its least, most and average. */
export type Hit = { least: number; most: number; average: number };

const NORMAL = 0;
const ELITE = 1;
const RARE_ELITE = 2;
const RARE = 4;

/** The other health multipliers Blizzard commonly gave: label, multiplier, who mostly has it. */
const RUNGS: Record<"normal" | "elite", [string, number, string][]> = {
  normal: [
    ["Guard", 2, "Town guards and named town NPCs"],
    ["Service NPC", 3, "Auctioneers, bankers and others meant to outlast a raid on their town"],
  ],
  elite: [
    ["Named", 5, "Named elites and low dungeon bosses"],
    ["Dungeon boss", 8, "Dungeon bosses"],
    ["End boss", 10, "The last bosses of level 60 dungeons"],
  ],
};

/** The server multiplies in single precision. */
const times = (a: number, b: number) => Math.fround(Math.fround(a) * Math.fround(b));

export class CreatureStats {
  private readonly base = new Map<string, Base>();

  constructor(private readonly tables: StatTables) {
    for (const [cls, level, health, mana, armor, damage] of tables.base) this.base.set(`${cls}:${level}`, { health, mana, armor, damage });
  }

  /** A class's base at a level; null when the server has none (it won't start with such a
   *  creature). */
  of(cls: number, level: number): Base | null {
    return this.base.get(`${cls}:${level}`) ?? null;
  }

  /** Never under 1. */
  health(b: Base, mult: number): number {
    return Math.max(1, Math.round(times(b.health, mult)));
  }

  mana(b: Base, mult: number): number {
    return Math.round(times(b.mana, mult));
  }

  armor(b: Base, mult: number): number {
    return Math.trunc(times(b.armor, mult));
  }

  /** A hit lands between average × (1 − variance) and average × (1 + variance). */
  hit(b: Base, mult: number, variance: number): Hit {
    const average = times(b.damage, mult);
    const spread = times(average, variance);
    return { least: average - spread, most: average + spread, average };
  }

  /** Blizzard's usual multipliers for a creature of this rank and level; null when there is
   *  none (a boss that isn't a racial leader). */
  usual(rank: number, level: number, leader: boolean): Usual | null {
    const { normal, elite, leader: [health, damage] } = this.tables.usual;
    if (leader) return { health, damage, of: "a racial leader" };
    const at = (t: number[]) => t[Math.min(Math.max(level, 1), t.length) - 1] ?? 1;
    const from = (t: PerLevel, what: string): Usual => ({ health: at(t.health), damage: at(t.damage), of: `${what} of level ${level}` });
    switch (rank) {
      case NORMAL:
        return from(normal, "a normal creature");
      case RARE:
        return from(normal, "a rare creature");
      case ELITE:
        return from(elite, "an elite");
      case RARE_ELITE:
        return from(elite, "a rare elite");
      default:
        return null;
    }
  }

  /** The lines Health is picked from for a creature of this rank and level: Blizzard's
   *  usual first, then the other common values for its rank. None for a boss that isn't a
   *  racial leader (every one was set by hand). */
  healthLines(rank: number, level: number, leader: boolean): Line[] {
    const usual = this.usual(rank, level, leader);
    if (!usual) return [];
    const rungs = leader ? [] : rank === NORMAL || rank === RARE ? RUNGS.normal : RUNGS.elite;
    return [
      { label: "Usual", mult: usual.health, hover: `Blizzard's usual for ${usual.of}` },
      ...rungs.map(([label, mult, hover]) => ({ label, mult, hover })),
    ];
  }
}

/** Two multipliers that are the same number as the database keeps them (single precision). */
export const sameMultiplier = (a: number, b: number) => Math.fround(a) === Math.fround(b);

let asked: Promise<CreatureStats> | null = null;

/** The tables, read once (forge never changes them); null until they are in. */
export function useCreatureStats(): CreatureStats | null {
  const [stats, setStats] = useState<CreatureStats | null>(null);
  useEffect(() => {
    if (!asked) {
      asked = call<StatTables>("creature.stats", {}).then((t) => new CreatureStats(t));
      asked.catch(() => (asked = null));
    }
    let live = true;
    asked.then((s) => live && setStats(s), () => {});
    return () => {
      live = false;
    };
  }, []);
  return stats;
}
