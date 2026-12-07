// The item editor's Stats and Spells tabs: weapon damage (with Blizzard's usual and
// Suggest), the stat bonuses, the spells and their uses and cooldowns.

import { useEffect, useState } from "react";
import { call } from "../../bridge";
import { float, int, setFloat, setInt } from "../../data/record";
import { useReading } from "../../editor/settle";
import { Slots } from "../../editor/slots";
import { Help } from "../../kit/basics";
import { Choice, NumberBox, Option } from "../../kit/boxes";
import { DAMAGE_N, Names, RC } from "./shared";

export const DAMAGE: Slots = {
  title: "Damage",
  help: "What each hit does: every range rolls on each hit and they add up. The first is the weapon's own damage; the others add damage of another school (a fire sword's extra fire). At most 5.",
  n: DAMAGE_N,
  cols: ["dmg_min", "dmg_max", "dmg_type"],
  used: 2,
  full: "A weapon has at most 5 damage ranges",
  columns: [
    { heading: "Damage", help: "The least and most one hit does (a random amount in between)." },
    { heading: "School", help: "The kind of damage: physical (lowered by armor) or a magic school (lowered by that resistance).", fill: true },
  ],
};

export const STATS: Slots = {
  title: "Stat bonuses",
  help: 'The "+N Stat" lines on its tooltip, on while it\'s worn (Stamina, Strength, Agility, Intellect, Spirit, Health, Mana). A negative number takes some away. At most 10.',
  n: 10,
  cols: ["stat_type", "stat_value"],
  used: 2,
  full: "An item has at most 10 stat bonuses",
  columns: [
    { heading: "Gives", help: "How much of the stat it adds (negative = takes away)." },
    { heading: "Stat", help: "Which stat.", fill: true },
  ],
};

export const SPELLS: Slots = {
  title: "Spells",
  help: 'Spells the item casts or gives. Use: right-clicking it casts the spell (potions, trinkets). Equip: the spell is on while it\'s worn ("Equip: +12 spell damage"). Chance on hit: a weapon\'s proc, cast on hitting at a rate per minute. At most 5.',
  n: 5,
  cols: ["spellid_", "spelltrigger_", "spellcharges_", "spellppmrate_", "spellcooldown_", "spellcategory_", "spellcategorycooldown_"],
  used: 1,
  full: "An item has at most 5 spells",
  columns: [
    { heading: "Spell", help: "The spell (Spell.dbc)." },
    { heading: "When", help: "What casts it. Use: right-clicking the item. Equip: on while it's worn. Chance on hit: a weapon's proc, about N times a minute (0 = the spell's own chance)." },
    { heading: "Uses and cooldown", help: "For Use spells: how many times it can be used, and how long before it can be used again. Equip and Chance on hit spells need none of this.", fill: true },
  ],
};

/** The weapon's damage per second, with Blizzard's usual for one like it: amber Unusual when
 *  it's far off, Suggest (forge works it out: src/web/item.rs). */
export type Damage = { dps: number | null; weapon: boolean; usual?: number; why?: string; unusual?: boolean; suggest?: [number, number] | null; speed?: number; why_not?: string };
export function PerSecond({ c }: { c: RC }) {
  const r = c.row;
  const ranges = [...Array(DAMAGE_N).keys()].map((i) => [float(r, `dmg_min${i + 1}`), float(r, `dmg_max${i + 1}`)]);
  const args = {
    class: int(r, "class"),
    subclass: int(r, "subclass"),
    quality: int(r, "quality"),
    inventory_type: int(r, "inventory_type"),
    item_level: int(r, "item_level"),
    delay: int(r, "delay"),
    ranges,
  };
  const k = JSON.stringify(args);
  const [d, setD] = useState<{ k: string; v: Damage } | null>(null);
  useEffect(() => {
    let live = true;
    void call<Damage>("item.damage", args).then((v) => live && setD({ k, v }), () => {});
    return () => {
      live = false;
    };
  }, [k]); // eslint-disable-line react-hooks/exhaustive-deps
  useReading(d?.k !== k);
  const v = d?.v;
  return (
    <span className="row">
      <span className="weak">{v?.dps != null ? `${v.dps.toFixed(1)} damage per second` : "no damage yet"}</span>
      {v?.weapon && v.unusual && <span className="amber">Unusual</span>}
      {v?.weapon && (
        <button
          className="small"
          disabled={!v.suggest}
          title={
            v.suggest && v.usual !== undefined
              ? `Damage ${v.suggest[0].toFixed(0)}–${v.suggest[1].toFixed(0)} at ${(v.speed ?? 0).toFixed(2)} s a swing: Blizzard's usual ${v.usual.toFixed(1)} per second, ${v.why}`
              : (v.why_not ?? "Set its speed first")
          }
          onClick={() =>
            v.suggest &&
            c.setRow((x) => {
              setFloat(x, "dmg_min1", v.suggest![0]);
              setFloat(x, "dmg_max1", v.suggest![1]);
            })
          }
        >
          Suggest
        </button>
      )}
    </span>
  );
}

/** A Use spell's uses, its cooldown and the group it shares one with. */
export function UseLines({ c, k, n }: { c: RC; k: number; n: Names }) {
  const r = c.row;
  const col = (x: string) => `${x}_${k}`;
  const charges = int(r, col("spellcharges"));
  const kind = charges === 0 ? 0 : charges > 0 ? 1 : 2;
  const count = Math.max(1, Math.abs(charges));
  const cooldown = (cname: string) => {
    const ms = int(r, cname);
    return (
      <span className="row wrap">
        <Choice
          value={ms >= 0 ? 1 : 0}
          options={[
            { value: 0, label: "The spell's own" },
            { value: 1, label: "Its own" },
          ]}
          onChange={(v) => c.setRow((x) => setInt(x, cname, v === 1 ? 0 : -1))}
        />
        {ms >= 0 && (
          <>
            <NumberBox decimal value={ms / 1000} min={0} max={2_000_000} onChange={(v) => c.setRow((x) => setInt(x, cname, Math.round(v * 1000)))} />
            <span>s</span>
          </>
        )}
      </span>
    );
  };
  const group = Math.max(0, int(r, col("spellcategory")));
  const title = (g: number) => {
    if (g === 0) return "None (the spell's own)";
    const others = (n.groups.find((x) => x[0] === g)?.[1] ?? []).filter((i) => i[0] !== c.loaded.id).map((i) => i[1]);
    return others.length === 0 ? `Group ${g} (no other item)` : others.length === 1 ? others[0] : `${others[0]} and ${others.length - 1} more`;
  };
  const groupOptions: Option[] = [
    { value: 0, label: title(0) },
    ...n.groups.map(([g, list]) => ({
      value: g,
      label: title(g),
      hover: list.length > 1 ? list.slice(0, 12).map((i) => i[1]).join("\n") + (list.length > 12 ? `\nand ${list.length - 12} more` : "") : undefined,
    })),
  ];
  return (
    <div className="use-grid">
      <span className="use-label">
        Uses
        <Help text="How many times it can be used. Unlimited: as often as the cooldown allows. Limited, then it stays: after the last use it's still there, just spent (a wand-like trinket). Limited, then used up: it disappears with its last use (a potion: 1)." />
      </span>
      <span className="row wrap">
        <Choice
          value={kind}
          options={[
            { value: 0, label: "Unlimited" },
            { value: 1, label: "Limited, then it stays" },
            { value: 2, label: "Limited, then used up" },
          ]}
          onChange={(v) => c.setRow((x) => setInt(x, col("spellcharges"), v === 0 ? 0 : v === 1 ? count : -count))}
        />
        {kind !== 0 && (
          <>
            <NumberBox value={count} min={1} max={255} onChange={(v) => c.setRow((x) => setInt(x, col("spellcharges"), kind === 1 ? v : -v))} />
            <span>{count === 1 ? "use" : "uses"}</span>
          </>
        )}
      </span>
      <span className="use-label">
        Cooldown
        <Help text="How long before this item can be used again. The spell's own: the cooldown the spell has. Its own: a time set here (0 = none)." />
      </span>
      {cooldown(col("spellcooldown"))}
      <span className="use-label">
        Shares a cooldown with
        <Help text="Items in one group share a cooldown: using one puts the others on cooldown too (every healing potion, say). None (the spell's own): it has no group of its own, so it shares the one the spell itself is in, if any (most items). The time below is how long the others are locked." />
      </span>
      <Choice value={group} options={groupOptions} onChange={(v) => c.setRow((x) => setInt(x, col("spellcategory"), v))} />
      <span className="use-label">
        For
        <Help text="How long using it locks the rest of its group. The spell's own: the spell's time. Its own: a time set here (0 = none)." />
      </span>
      {cooldown(col("spellcategorycooldown"))}
    </div>
  );
}
