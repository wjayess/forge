// Items (the bar): an item (its item_template patch rows and its translations), with what
// opening and disenchanting it give and its lock edited in place, and where it comes from
// (read only). Everything about the kind is in this file: the catalog's names, the spec
// (tabs → sections → fields), its rules, the wizard. forge's side is src/web/item.rs.

import { useEffect, useMemo, useState } from "react";
import { call } from "../bridge";
import { float, fromWire, int, Row, rows, rowsMut, setFloat, setInt, text } from "../data/record";
import { DbcNames, useDbcNames, useLockNames, useListNames, useQuestNames, LockNames } from "../data/names";
import { defineEditor } from "../editor/define";
import { Translations } from "../editor/translations";
import { useReading } from "../editor/settle";
import { SlotsBox, Slots } from "../editor/slots";
import type { Ctx, EditorSpec, Loaded, RowCtx, WizardProps } from "../editor/spec";
import { Need, WhoBox } from "../editor/who";
import { EditMark, Help } from "../kit/basics";
import { Choice, IdBox, Lookup, MoneyBox, NextFreeId, NumberBox, Option, Tags, TextBox } from "../kit/boxes";
import { FieldRow, ListItem } from "../kit/layout";
import { Modal, openWindow } from "../kit/windows";
import { Host, listsAttachment, listTitle, LootBox, rowCount } from "../lists/loot";
import { lockAttachment, LockBox } from "../lists/lock";

const T = "item_template";
const LOCALES = "locales_item";

// ── What forge sends ────────────────────────────────────────────────────────────────────

type Pairs = [number, string][];
type Bits = [number, string][];
type Types = {
  classes: [number, string, Pairs][];
  slots: Pairs;
  qualities: [number, string, string][];
  bonding: Pairs;
  stats: Pairs;
  triggers: Pairs;
  schools: Pairs;
  flags: Bits;
  flag_help: string;
  extra_flags: Bits;
  bag_families: Pairs;
  materials: Pairs;
  sheaths: Pairs;
  foods: Pairs;
  ammo: Pairs;
  page_materials: Pairs;
  rep_ranks: Pairs;
  honor_ranks: Pairs;
};
type Catalog = {
  /** entry, name, quality, class, subclass, slot, display, cooldown groups */
  items: [number, string, number, number, number, number, number, number[]][];
  /** item look id, icon */
  displays: Pairs;
  types: Types;
};

type Sources = {
  creatures: [number, string, string][];
  objects: Pairs;
  containers: Pairs;
  shared_lists: number[];
  vendors: Pairs;
  quests: [number, string, string][];
  more: string[];
};
type Extra = { patch: number; effective: number | null; sources: Sources; pages: string[] };
type C = Ctx<Extra>;
type RC = RowCtx<Extra>;

const NO_TYPES: Types = {
  classes: [], slots: [], qualities: [], bonding: [], stats: [], triggers: [], schools: [], flags: [], flag_help: "",
  extra_flags: [], bag_families: [], materials: [], sheaths: [], foods: [], ammo: [], page_materials: [], rep_ranks: [],
  honor_ranks: [],
};

const opts = (p: Pairs): Option[] => p.map(([value, label]) => ({ value, label }));

function names(cat: Catalog | undefined) {
  const t = cat?.types ?? NO_TYPES;
  const items = cat?.items ?? [];
  const quality = new Map(t.qualities.map(([q, n, color]) => [q, { name: n, color }]));
  const classes = new Map(t.classes.map(([c, n, subs]) => [c, { name: n, subs }]));
  const className = (c: number) => classes.get(c)?.name ?? `class ${c}`;
  const subName = (c: number, s: number) => classes.get(c)?.subs.find((x) => x[0] === s)?.[1];
  const slotName = (s: number) => t.slots.find((x) => x[0] === s)?.[1] ?? `slot ${s}`;
  /** "Weapon › Dagger" (the class alone when it has one subclass). */
  const kindName = (c: number, s: number) => {
    const subs = classes.get(c)?.subs ?? [];
    const sub = subName(c, s);
    return sub === undefined ? `${className(c)} › subclass ${s}` : subs.length > 1 ? `${className(c)} › ${sub}` : className(c);
  };
  /** "Plate", "Sword (two-hand)": the subclass when the class has several, else the class. */
  const kindShort = (c: number, s: number) => {
    const subs = classes.get(c)?.subs ?? [];
    const sub = subName(c, s);
    return sub !== undefined && subs.length > 1 ? sub : className(c);
  };
  const list: ListItem[] = items.map(([id, n, q, c, s, slot]) => {
    const kind = kindName(c, s);
    return { id, text: n || "(unnamed)", lc: n.toLowerCase(), color: quality.get(q)?.color, more: slot === 0 ? kind : `${kind} · ${slotName(slot)}` };
  });
  // A look reads as its icon and the first item using it.
  const user = new Map<number, string>();
  for (const [, n, , , , , d] of items) if (!user.has(d) && n) user.set(d, n);
  const groups = new Map<number, [number, string][]>();
  for (const [e, n, , , , , , cats] of items) {
    for (const g of cats) {
      const l = groups.get(g) ?? [];
      if (l[l.length - 1]?.[0] !== e) l.push([e, n]);
      groups.set(g, l);
    }
  }
  return {
    t,
    list,
    items: new Lookup(items.map(([id, n]) => [id, n])),
    displays: new Lookup((cat?.displays ?? []).map(([id, icon]) => [id, user.has(id) ? `${icon} · ${user.get(id)}` : icon])),
    groups: [...groups].sort((a, b) => a[0] - b[0]),
    quality,
    qualities: t.qualities.map(([value, label, color]) => ({ value, label, color })) as Option[],
    classOptions: t.classes.map(([value, label]) => ({ value, label })) as Option[],
    subs: (c: number) => opts(classes.get(c)?.subs ?? []),
    kindShort,
    slotName,
  };
}
type Names = ReturnType<typeof names>;

/** The names the item editor shows besides its own catalog. */
type State = { dbc: DbcNames; quests: Lookup; locks: LockNames; listNames: Map<string, string> };

// ── Rules ───────────────────────────────────────────────────────────────────────────────

const row = (c: C) => c.rowOf(T)?.row ?? null;
const setRow = (c: C, fn: (r: Row) => void) =>
  c.change((d) => {
    const r = rowsMut(d, T)[c.at];
    if (r) fn(r);
  });

const DAMAGE_N = 5;

/** It's a weapon (or ammo), or has damage: Stats shows the Weapon section. */
function isWeapon(c: C): boolean {
  const r = row(c);
  if (!r) return false;
  if ([2, 6].includes(int(r, "class"))) return true;
  for (let k = 1; k <= DAMAGE_N; k++) if (float(r, `dmg_min${k}`) !== 0 || float(r, `dmg_max${k}`) !== 0) return true;
  return false;
}

const openQuest = (c: C, id: number) => c.leaveTo(() => void openWindow("quests", { id }));

// ── General ─────────────────────────────────────────────────────────────────────────────

/** ▶ beside Equipment sound: the sound its material makes equipped. */
function SoundButton({ r }: { r: Row }) {
  const args = { class: int(r, "class"), subclass: int(r, "subclass"), material: int(r, "material") };
  const worn = int(r, "inventory_type") !== 0;
  const [heard, setHeard] = useState<{ when: string | null; read?: boolean } | null>(null);
  const k = JSON.stringify(args);
  useEffect(() => {
    let live = true;
    void call<{ when: string | null; read?: boolean }>("sound.item", { ...args, play: false }).then((h) => live && setHeard(h), () => {});
    return () => {
      live = false;
    };
  }, [k]); // eslint-disable-line react-hooks/exhaustive-deps
  const why = !worn
    ? "It isn't equipped, so it makes no equipment sound"
    : heard && heard.when === null && heard.read === false
      ? "The client's sound tables aren't read yet"
      : "This material makes no sound on this kind of item";
  const ok = worn && !!heard?.when;
  return (
    <button disabled={!ok} title={ok ? `Play the sound it makes ${heard!.when}` : why} onClick={() => void call("sound.item", { ...args, play: true })}>
      ▶
    </button>
  );
}

/** "Who can use it" (editor/who.tsx): classes, races, then each other limit that's set. */
function WhoCanUse({ c, n, st }: { c: C; n: Names; st: State }) {
  const ref = c.rowOf(T);
  if (!ref) return null;
  const rc = { ...c, table: T, row: ref.row, setRow: (fn: (r: Row) => void) => setRow(c, fn) };
  const r = ref.row;
  const t = n.t;
  const range = (col: string) => c.loaded.record.limits[`${T}.${col}`] ?? [0, Number.MAX_SAFE_INTEGER];
  const num = (col: string) => <NumberBox value={int(r, col)} min={range(col)[0]} max={range(col)[1]} onChange={(v) => setRow(c, (x) => setInt(x, col, v))} />;
  const id = (col: string, lookup: Lookup) => <IdBox value={int(r, col)} lookup={lookup} onChange={(v) => setRow(c, (x) => setInt(x, col, v))} />;
  const needs: Need[] = [
    { k: "skill", label: "Skill", cols: ["required_skill", "required_skill_rank"], help: "A profession or weapon skill the player needs, and the rank in it (Engineering 200, say).", cell: () => <>{id("required_skill", st.dbc.skills)} at {num("required_skill_rank")}</> },
    { k: "spell", label: "Knows spell", cols: ["required_spell"], help: "A spell the player must know (a profession specialisation such as Gnomish Engineer, say).", cell: () => id("required_spell", st.dbc.spells) },
    {
      k: "rep",
      label: "Reputation",
      cols: ["required_reputation_faction", "required_reputation_rank"],
      help: "A faction and the standing a player needs with it (Honored with the Argent Dawn, say).",
      cell: () => (
        <>
          {id("required_reputation_faction", st.dbc.factions)} at least
          <Choice value={int(r, "required_reputation_rank")} options={opts(t.rep_ranks)} onChange={(o) => setRow(c, (x) => setInt(x, "required_reputation_rank", o))} />
        </>
      ),
    },
    {
      k: "honor",
      label: "PvP rank",
      cols: ["required_honor_rank"],
      help: "The PvP rank a player needs (Knight-Lieutenant, say): the old honor system's rewards.",
      cell: () => <Choice value={int(r, "required_honor_rank")} options={opts(t.honor_ranks)} onChange={(o) => setRow(c, (x) => setInt(x, "required_honor_rank", o))} />,
      start: (x) => int(x, "required_honor_rank") === 0 && setInt(x, "required_honor_rank", 5),
    },
    { k: "zone", label: "Only in zone", cols: ["area_bound"], help: "It can only be used in this zone (quest items for one place).", cell: () => id("area_bound", st.dbc.zones) },
    { k: "map", label: "Only on map", cols: ["map_bound"], help: "It can only be used on this map (an instance's id, say).", cell: () => num("map_bound") },
  ];
  return (
    <WhoBox
      c={rc}
      title="Who can use it"
      help="What a player needs to use (or equip) it. Each row is one limit. A kind with no row isn't limited: no Class rows = every class can use it, no Race rows = every race, no Skill row = no skill needed, and so on. Players who don't qualify see it in red. + adds a limit; - removes the picked one."
      empty="Everyone can use it"
      verb="use it"
      classCol="allowable_class"
      raceCol="allowable_race"
      none={-1}
      columns={[
        { heading: "Limit", help: "The kind of limit: class and race rows each allow one more class or race." },
        { heading: "Needs", help: "What the player needs.", fill: true },
      ]}
      needs={needs}
    />
  );
}


/** Its name and description in the other clients' languages (a locales_item row is made once
 *  something is typed). */
// ── Stats ───────────────────────────────────────────────────────────────────────────────

const DAMAGE: Slots = {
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

const STATS: Slots = {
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

const SPELLS: Slots = {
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
type Damage = { dps: number | null; weapon: boolean; usual?: number; why?: string; unusual?: boolean; suggest?: [number, number] | null; speed?: number; why_not?: string };
function PerSecond({ c }: { c: RC }) {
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
function UseLines({ c, k, n }: { c: RC; k: number; n: Names }) {
  const r = c.row;
  const col = (x: string) => `${x}_${k}`;
  const charges = int(r, col("spellcharges"));
  const kind = charges === 0 ? 0 : charges > 0 ? 1 : 2;
  const count = Math.max(1, Math.abs(charges));
  const cooldown = (cname: string) => {
    const ms = int(r, cname);
    return (
      <span className="row">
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
    if (g === 0) return "The spell's group";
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
      <span className="row">
        Uses
        <Help text="How many times it can be used. Unlimited: as often as the cooldown allows. Limited, then it stays: after the last use it's still there, just spent (a wand-like trinket). Limited, then used up: it disappears with its last use (a potion: 1)." />
      </span>
      <span className="row">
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
      <span className="row">
        Cooldown
        <Help text="How long before this item can be used again. The spell's own: the cooldown the spell has. Its own: a time set here (0 = none)." />
      </span>
      {cooldown(col("spellcooldown"))}
      <span className="row">
        Shares a cooldown with
        <Help text="Items in one group share a cooldown: using one puts the others on cooldown too (every healing potion, say). The spell's group: the group the spell itself is in, if any. The time below is how long the others are locked." />
      </span>
      <Choice value={group} options={groupOptions} width={220} onChange={(v) => c.setRow((x) => setInt(x, col("spellcategory"), v))} />
      <span className="row">
        For
        <Help text="How long using it locks the rest of its group. The spell's own: the spell's time. Its own: a time set here (0 = none)." />
      </span>
      {cooldown(col("spellcategorycooldown"))}
    </div>
  );
}

// ── Contents and where it comes from ───────────────────────────────────────────────────

function host(c: C, n: Names, st: State): Host {
  return {
    c,
    me: { kind: "item", id: c.loaded.id },
    name: text(row(c) ?? {}, "name") || `item ${c.loaded.id}`,
    noun: "item",
    items: n.items,
    openItem: (id) => c.open(id),
    listNames: st.listNames,
  };
}

function Contents({ c, n, st }: { c: C; n: Names; st: State }) {
  const ref = c.rowOf(T);
  if (!ref) return null;
  const r = ref.row;
  const h = host(c, n, st);
  const set = (fn: (r: Row) => void) => setRow(c, fn);
  const money = (col: string) => (
    <MoneyBox value={int(r, col)} max={c.loaded.record.limits[`${T}.${col}`]?.[1]} onChange={(v) => set((x) => setInt(x, col, v))} />
  );
  const openable = (int(r, "flags") & 0x4) !== 0 || int(r, "lock_id") !== 0;
  const gives = rowCount(c, "item_loot") > 0 || int(r, "max_money_loot") > 0;
  return (
    <>
      <div className="grid">
        <FieldRow name="Money inside" help="Money a player finds when opening it, picked at random between the two amounts. 0 = none.">
          <span className="row wrap">
            {money("min_money_loot")}
            to
            <MoneyBox
              value={int(r, "max_money_loot")}
              max={c.loaded.record.limits[`${T}.max_money_loot`]?.[1]}
              onChange={(v) => set((x) => setInt(x, "max_money_loot", Math.max(v, int(x, "min_money_loot"))))}
            />
          </span>
        </FieldRow>
      </div>
      <LockBox
        c={c}
        me={h.me}
        name={h.name}
        row={r}
        column="lock_id"
        setColumn={(id) => set((x) => setInt(x, "lock_id", id))}
        types={st.locks.types}
        locks={st.locks.locks}
        items={n.items}
        openItem={(id) => c.open(id)}
        help="A lock (Lock.dbc) players must open before they can loot it: any one of its ways opens it. A key item: carrying it. A lock type (Lockpicking, Herbalism, Mining, Open…): the player's skill for it must be at least the value (0 = anyone with the skill). At most 8 ways. Custom = a lock only it uses (empty = no lock); Shared… = a lock other items or objects use too (a change asks whether it's for all of them)."
      />
      <LootBox
        h={h}
        kind="item_loot"
        column="entry"
        title="Opens into"
        help={'What a player gets when opening it (item_loot_template, kept under the item\'s own id): a bag of goodies, a lockbox, a clam. It needs "Can be opened" (General › Flags) or a lock.'}
        row={r}
        setColumn={() => {}}
      />
      {gives && !openable && (
        <div className="row">
          <span className="amber">Players can't open it.</span>
          <button className="small" title="The flag that lets players right-click it open (General › Flags)" onClick={() => set((x) => setInt(x, "flags", int(x, "flags") | 0x4))}>
            Turn on "Can be opened"
          </button>
        </div>
      )}
      <LootBox
        h={h}
        kind="disenchant"
        column="disenchant_id"
        title="Disenchants into"
        help="What disenchanting it gives (disenchant_loot_template). Usually shared by every item of a quality and level band. Custom = its own table; Shared… = one other items use too. 0 = it can't be disenchanted."
        row={r}
        setColumn={(id) => set((x) => setInt(x, "disenchant_id", id))}
      />
    </>
  );
}

const SOURCE_HELP: Record<string, string> = {
  "Dropped by": "Creatures whose kill loot holds it (not counting shared drop lists, which have their own line). Click one to open it.",
  "Pickpocketed from": "Creatures a rogue can pickpocket it from. Click one to open it.",
  "Skinned from": "Creatures that give it when skinned (or mined, herbed or engineered). Click one to open it.",
  "Found in": "Objects (chests, nodes, fishing pools …) whose loot holds it. Click one to open it.",
  Inside: "Items that give it when opened. Click one to open it.",
  "Sold by": "Vendors that sell it, from their own lists. Click one to open it.",
  "Quest reward": "Quests that always give it as a reward. Click one to open it.",
  "Quest reward (choice)": "Quests that offer it as one of the rewards to choose from. Click one to open it.",
  "Quests need it": "Quests that ask the player to bring it. Click one to open it.",
  "Given by quest": "Quests that hand it to the player when accepted. Click one to open it.",
};

function ComesFrom({ c, st }: { c: C; st: State }) {
  const s = c.loaded.sources;
  const SHOWN = 8;
  const empty = !s.creatures.length && !s.objects.length && !s.containers.length && !s.shared_lists.length && !s.vendors.length && !s.quests.length;
  if (empty) return <div className="weak">Nothing drops, sells or rewards it.</div>;
  const line = (label: string, entries: [string, () => void][], more: boolean) => {
    if (entries.length === 0) return null;
    const rest = entries.slice(SHOWN);
    return (
      <FieldRow key={label} name={label} help={SOURCE_HELP[label]}>
        <span className="row wrap">
          {entries.slice(0, SHOWN).map(([t, go], i) => (
            <span key={i} className="row nowrap">
              {t}
              <EditMark hover="Open it in its editor" onClick={go} />
            </span>
          ))}
          {(rest.length > 0 || more) && (
            <span title={rest.slice(0, 40).map(([t]) => t).join("\n")}>{more ? `and ${rest.length}+ more` : `and ${rest.length} more`}</span>
          )}
        </span>
      </FieldRow>
    );
  };
  const creatures = (how: string) => s.creatures.filter((x) => x[2] === how).map(([e, n]): [string, () => void] => [`${n} (${e})`, () => c.leaveTo(() => void openWindow("creatures", { id: e }))]);
  const quests = (how: string) => s.quests.filter((x) => x[2] === how).map(([e, n]): [string, () => void] => [`${n} (${e})`, () => openQuest(c, e)]);
  const more = (k: string) => s.more.includes(k);
  return (
    <div className="grid">
      {line("Dropped by", creatures("drop"), more("creatures"))}
      {line("Pickpocketed from", creatures("pickpocket"), more("creatures"))}
      {line("Skinned from", creatures("skinning"), more("creatures"))}
      {line("Found in", s.objects.map(([e, n]) => [`${n} (object ${e})`, () => c.leaveTo(() => void openWindow("gameobjects", { id: e }))]), more("objects"))}
      {line("Inside", s.containers.map(([e, n]) => [`${n} (${e})`, () => c.open(e)]), more("items"))}
      {line("Sold by", s.vendors.map(([e, n]) => [`${n} (${e})`, () => c.leaveTo(() => void openWindow("creatures", { id: e }))]), more("vendors"))}
      {line("Quest reward", quests("reward"), more("quests"))}
      {line("Quest reward (choice)", quests("choice of reward"), more("quests"))}
      {line("Quests need it", quests("needed"), more("quests"))}
      {line("Given by quest", quests("given at the start"), more("quests"))}
      {s.shared_lists.length > 0 && (
        <FieldRow
          name="In shared drop lists"
          help="Shared drop lists holding it: whoever rolls one of these lists can drop it. A loot table's row opens one in place."
        >
          <span className="row wrap">
            {s.shared_lists.slice(0, SHOWN).map((id) => (
              <span key={id}>{listTitle(st.listNames, "reference", id)}</span>
            ))}
            {s.shared_lists.length > SHOWN && <span>and {s.shared_lists.length - SHOWN} more</span>}
          </span>
        </FieldRow>
      )}
    </div>
  );
}

// ── The spec ────────────────────────────────────────────────────────────────────────────

const money = (col: string) => (c: RC) => (
  <MoneyBox value={int(c.row, col)} max={c.loaded.record.limits[`${T}.${col}`]?.[1]} onChange={(v) => c.setRow((r) => setInt(r, col, v))} />
);

function spec(n: Names, st: State): Omit<EditorSpec<Extra>, "key"> {
  const t = n.t;
  return {
    title: "Item editor",
    noun: "item",
    plural: "items",
    patches: { table: T, effective: (l) => l.effective ?? 0 },
    attachments: [listsAttachment<Extra>("item"), lockAttachment<Extra>("item", "lock_id")],
    canDelete: true,
    newHover: "Make an item step by step (starting from the one open)",
    tabs: [
      {
        name: "General",
        sections: [
          {
            title: "General",
            table: T,
            fields: [
              { kind: "text", col: "name", label: "Name", help: "What players see in bags, tooltips, chat links and loot windows. It shows in the colour of its quality." },
              {
                kind: "choice",
                col: "quality",
                label: "Quality",
                help: "Poor (grey), Common (white), Uncommon (green), Rare (blue), Epic (purple), Legendary (orange) or Artifact. It colours the name, sets the group loot threshold it rolls under, and decides what disenchanting gives (only Uncommon and better can be disenchanted).",
                options: n.qualities,
              },
              {
                kind: "custom",
                label: "Kind",
                help: "Its class and subclass (Weapon › Sword, Armor › Plate, Consumable › Potion …). The game uses it for the tooltip's type line, for which weapon and armour skills a player needs to use it, and for the auction house's categories.",
                draw: (c) => {
                  const cl = int(c.row, "class");
                  const subs = n.subs(cl);
                  return (
                    <span className="row">
                      <Choice
                        value={cl}
                        options={n.classOptions}
                        onChange={(v) =>
                          v !== cl &&
                          c.setRow((r) => {
                            setInt(r, "class", v);
                            setInt(r, "subclass", n.subs(v)[0]?.value ?? 0);
                          })
                        }
                      />
                      {subs.length > 1 && <Choice value={int(c.row, "subclass")} options={subs} onChange={(v) => c.setRow((r) => setInt(r, "subclass", v))} />}
                    </span>
                  );
                },
              },
              {
                kind: "choice",
                col: "inventory_type",
                label: "Worn in",
                help: 'Where it\'s worn or held (Head, Chest, One-hand, Two-hand, Ranged, Bag …). "Non-equippable" for anything that isn\'t worn. One-hand, Main hand and Off hand also decide which hands a weapon can go in.',
                options: opts(t.slots),
              },
              {
                kind: "id",
                col: "display_id",
                label: "Model",
                help: "Its look: the icon in bags and, for things that are worn or held, the model on the character (an ItemDisplayInfo.dbc id). The name after the box is the icon file and the first item using the same look.",
                lookup: n.displays,
              },
              { kind: "int", col: "item_level", label: "Item level", help: "How powerful it is, used by the server for disenchanting results and random suffix stats, and by forge's damage Suggest. The 1.12 tooltip doesn't show it." },
              { kind: "int", col: "required_level", label: "Required level", help: "The level a player needs to equip or use it. 0 = any level." },
              {
                kind: "custom",
                label: "Buy price",
                help: 'What a vendor charges for it (for a whole lot when "Sold in lots of" is more than 1). Friendly reputation and better lower it, as in the game.',
                draw: money("buy_price"),
              },
              { kind: "custom", label: "Sell price", help: "What a vendor pays a player for it. 0 = vendors won't buy it.", draw: money("sell_price") },
              {
                kind: "choice",
                col: "bonding",
                label: "Binds",
                help: "When it becomes soulbound (can't be traded): when picked up, when equipped, when used, or as a quest item. Quest items are also soulbound.",
                options: opts(t.bonding),
              },
              { kind: "int", col: "stackable", label: "Stacks to", help: "How many fit in one bag slot. 1 = each takes its own slot." },
              { kind: "text", col: "description", label: "Description", help: "The yellow line in quotes at the bottom of its tooltip. Empty = none." },
              {
                kind: "custom",
                label: "Flags",
                help: t.flag_help,
                draw: (c) => <Tags value={int(c.row, "flags")} bits={t.flags} onChange={(v) => c.setRow((r) => setInt(r, "flags", v))} />,
              },
              {
                kind: "custom",
                label: "Equipment sound",
                help: "The sounds it makes while equipped, picked by what it's made of: a weapon's or shield's sound when drawn and put away (metal or wood), whether its hits ring as metal, and, for chest armor, the rustle of walking in it (chain, plate and leather; cloth is silent). ▶ plays it. Only equipped items make these sounds: for an item that isn't worn (Worn in: Not equipped) it's greyed out. Picking it up and putting it down sound by its model, not this.",
                draw: (c) => (
                  <span className="row">
                    <Choice
                      value={int(c.row, "material")}
                      options={opts(t.materials)}
                      disabled={int(c.row, "inventory_type") === 0}
                      onChange={(v) => c.setRow((r) => setInt(r, "material", v))}
                    />
                    <SoundButton r={c.row} />
                  </span>
                ),
              },
              {
                kind: "int",
                col: "buy_count",
                rare: true,
                label: "Sold in lots of",
                help: "How many a vendor hands over per purchase (arrows come 200 at a time). The buy price is for the whole lot.",
              },
              {
                kind: "int",
                col: "max_count",
                rare: true,
                label: "Unique",
                help: 'How many of it one character may carry at once. 0 = no limit; 1 = the tooltip says "Unique"; more = "Unique (N)". Looting, buying or a quest reward fails once a player has that many.',
                note: (c) => {
                  const m = int(c.row, "max_count");
                  return m <= 0 ? "no limit" : m === 1 ? '"Unique"' : `"Unique (${m})"`;
                },
              },
              { kind: "int", col: "duration", rare: true, label: "Lasts", help: "Seconds until it vanishes from the player's bags. 0 = it lasts for ever.", note: () => "s" },
              {
                kind: "custom",
                rare: true,
                label: "Server flags",
                help: "Flags only the server reads. Mail stationery: it can be used as a letter's background. Drops whatever the quest status: a quest drop that drops even for players not on the quest. Not obtainable: kept out of loot and vendors (a test or removed item).",
                draw: (c) => <Tags value={int(c.row, "extra_flags")} bits={t.extra_flags} onChange={(v) => c.setRow((r) => setInt(r, "extra_flags", v))} />,
              },
            ],
            after: (c) => <WhoCanUse c={c} n={n} st={st} />,
            find: ["Who can use it"],
          },
          {
            title: "Translations",
            help: "Its name and description in the other clients' languages",
            before: (c) => <Translations c={c} table={LOCALES} fields={[["name", "Name", "Its name in the picked language, for players whose client uses it. Empty = the English name."], ["description", "Description", "Its description in the picked language. Empty = the English one."]]} />,
            find: ["Translations"],
          },
        ],
      },
      {
        name: "Stats",
        sections: [
          {
            title: "Weapon",
            table: T,
            when: isWeapon,
            before: (c) => {
              const ref = c.rowOf(T);
              if (!ref) return null;
              const rc: RC = {
                ...c,
                table: T,
                row: ref.row,
                setRow: (fn) => setRow(c, fn),
              };
              return (
                <>
                  <div className="grid">
                    <FieldRow name="Speed" help="Seconds between its swings or shots. Faster weapons hit more often for less; the damage per second stays the same.">
                      <NumberBox decimal value={int(ref.row, "delay") / 1000} min={0} max={65} onChange={(v) => setRow(c, (r) => setInt(r, "delay", Math.round(v * 1000)))} />
                      <span>s</span>
                    </FieldRow>
                  </div>
                  <SlotsBox
                    s={DAMAGE}
                    c={rc}
                    cells={(k) => {
                      const [lo, hi] = [float(ref.row, `dmg_min${k}`), float(ref.row, `dmg_max${k}`)];
                      return [
                        <span className="row" key="d">
                          <NumberBox decimal value={lo} onChange={(v) => rc.setRow((r) => setFloat(r, `dmg_min${k}`, v))} />–
                          <NumberBox decimal value={hi} onChange={(v) => rc.setRow((r) => setFloat(r, `dmg_max${k}`, v))} />
                          {lo > hi && <span className="red">backwards</span>}
                        </span>,
                        <Choice key="s" value={int(ref.row, `dmg_type${k}`)} options={opts(t.schools)} onChange={(v) => rc.setRow((r) => setInt(r, `dmg_type${k}`, v))} />,
                      ];
                    }}
                  />
                </>
              );
            },
            fields: [
              {
                kind: "custom",
                label: "Per second",
                help: "Its damage per second: the average hit of all its damage ranges divided by its speed. Amber Unusual: more than 10% off what Blizzard's weapons of its quality, hand and item level do. Suggest sets the first damage range to Blizzard's usual at its speed (hover it for the numbers); the other ranges stay.",
                draw: (c) => <PerSecond c={c} />,
              },
              {
                kind: "choice",
                col: "ammo_type",
                label: "Fires",
                help: "For bows, guns and crossbows: the ammo it fires (arrows or bullets). For ammo itself: what kind it is.",
                options: opts(t.ammo),
              },
              {
                kind: "choice",
                col: "sheath",
                label: "Carried",
                help: "How the model carries it when it isn't drawn: on the back, at the hip, a shield on the back.",
                options: opts(t.sheaths),
              },
              {
                kind: "decimal",
                col: "range_mod",
                rare: true,
                label: "Range bonus",
                help: "Raises a ranged weapon's range by this percentage. Blizzard's bows and guns leave it at 0 or 100.",
                note: () => "%",
              },
            ],
            find: ["Speed", "Damage"],
          },
          {
            title: "Defence",
            table: T,
            fields: [
              { kind: "int", col: "armor", label: "Armor", help: "Armor it adds when worn: it lowers the physical damage the wearer takes." },
              { kind: "int", col: "block", label: "Block", help: "For shields: how much damage a successful block stops." },
              { kind: "int", col: "holy_res", rare: true, label: "Holy resistance", help: "Holy resistance it adds when worn." },
              ...(
                [
                  ["fire_res", "Fire resistance", "fire"],
                  ["nature_res", "Nature resistance", "nature"],
                  ["frost_res", "Frost resistance", "frost"],
                  ["shadow_res", "Shadow resistance", "shadow"],
                  ["arcane_res", "Arcane resistance", "arcane"],
                ] as const
              ).map(([col, label, school]) => ({
                kind: "int" as const,
                col,
                rare: true,
                label,
                help: `${label[0] + label.slice(1)} it adds when worn: less ${school} damage taken, and ${school} spells resisted more often.`,
              })),
            ],
          },
          {
            title: "Stat bonuses",
            table: T,
            before: (c) => {
              const ref = c.rowOf(T);
              if (!ref) return null;
              const rc: RC = { ...c, table: T, row: ref.row, setRow: (fn) => setRow(c, fn) };
              return (
                <SlotsBox
                  s={STATS}
                  c={rc}
                  fill={(r, k) => {
                    // Stamina +1 to start with: both can be changed in the row.
                    setInt(r, `stat_type${k}`, t.stats[0]?.[0] ?? 0);
                    setInt(r, `stat_value${k}`, 1);
                  }}
                  cells={(k) => {
                    const lim = c.loaded.record.limits[`${T}.stat_value${k}`] ?? [-32768, 32767];
                    return [
                      <NumberBox key="v" value={int(ref.row, `stat_value${k}`)} min={lim[0]} max={lim[1]} onChange={(v) => rc.setRow((r) => setInt(r, `stat_value${k}`, v))} />,
                      <Choice key="s" value={int(ref.row, `stat_type${k}`)} options={opts(t.stats)} onChange={(v) => rc.setRow((r) => setInt(r, `stat_type${k}`, v))} />,
                    ];
                  }}
                />
              );
            },
          },
        ],
      },
      {
        name: "Spells",
        sections: [
          {
            title: "Spells",
            before: (c) => {
              const ref = c.rowOf(T);
              if (!ref) return null;
              const rc: RC = { ...c, table: T, row: ref.row, setRow: (fn) => setRow(c, fn) };
              const d = c.rec.defaults[T] ?? {};
              return (
                <SlotsBox
                  s={SPELLS}
                  c={rc}
                  cells={(k) => {
                    const col = (x: string) => `${x}_${k}`;
                    const trigger = int(ref.row, col("spelltrigger"));
                    const useCols = ["spellcharges", "spellcooldown", "spellcategory", "spellcategorycooldown"];
                    const set = useCols.some((x) => int(ref.row, col(x)) !== int(d, col(x)));
                    return [
                      <IdBox key="s" value={int(ref.row, col("spellid"))} lookup={st.dbc.spells} onChange={(v) => rc.setRow((r) => setInt(r, col("spellid"), v))} />,
                      <span key="w" className="col">
                        <Choice value={trigger} options={opts(t.triggers)} onChange={(v) => rc.setRow((r) => setInt(r, col("spelltrigger"), v))} />
                        {trigger === 2 && (
                          <span className="row">
                            <NumberBox decimal value={float(ref.row, col("spellppmrate"))} min={0} onChange={(v) => rc.setRow((r) => setFloat(r, col("spellppmrate"), v))} />
                            times a minute
                          </span>
                        )}
                      </span>,
                      trigger === 0 || set ? <UseLines key="u" c={rc} k={k} n={n} /> : <span key="u" className="weak">—</span>,
                    ];
                  }}
                />
              );
            },
            find: ["Uses", "Cooldown", "Shares a cooldown with"],
          },
        ],
      },
      {
        name: "Contents",
        sections: [
          {
            title: "Contents",
            help: "What opening it gives (a bag of goodies, a lockbox, a clam) and what disenchanting it gives.",
            before: (c) => <Contents c={c} n={n} st={st} />,
            find: ["Money inside", "Lock", "Opens into", "Disenchants into"],
          },
        ],
      },
      {
        name: "More",
        sections: [
          {
            title: "More",
            table: T,
            fields: [
              {
                kind: "custom",
                label: "Starts quest",
                help: 'Right-clicking the item offers this quest (its tooltip says "This Item Begins a Quest"). 0 = none.',
                draw: (c) => {
                  const q = int(c.row, "start_quest");
                  return (
                    <span className="row">
                      <IdBox value={q} lookup={st.quests} onChange={(v) => c.setRow((r) => setInt(r, "start_quest", v))} />
                      {q > 0 && <EditMark hover="Open it in the quest editor" onClick={() => openQuest(c, q)} />}
                    </span>
                  );
                },
              },
              {
                kind: "id",
                col: "set_id",
                label: "Set",
                help: "The item set it belongs to (ItemSet.dbc): wearing several pieces of the set gives its set bonuses. 0 = none.",
                lookup: st.dbc.itemSets,
              },
              {
                kind: "int",
                col: "max_durability",
                label: "Durability",
                help: "How much wear it takes before it breaks; it loses some on death and in combat, and repairs cost more the higher it is. 0 = it never wears out.",
              },
              {
                kind: "custom",
                label: "Bag slots",
                help: "For bags: how many slots it has, and what it may hold (any item, or only arrows, bullets, soul shards, herbs, enchanting materials …). 0 = not a bag.",
                draw: (c) => {
                  const lim = c.loaded.record.limits[`${T}.container_slots`] ?? [0, 255];
                  return (
                    <span className="row">
                      <NumberBox value={int(c.row, "container_slots")} min={lim[0]} max={lim[1]} onChange={(v) => c.setRow((r) => setInt(r, "container_slots", v))} />
                      for
                      <Choice value={int(c.row, "bag_family")} options={opts(t.bag_families)} onChange={(v) => c.setRow((r) => setInt(r, "bag_family", v))} />
                    </span>
                  );
                },
              },
              {
                kind: "custom",
                label: "Text",
                help: "Text it shows when read (letters, books, notes): its first page (a page_text id; each page names the next), the background it's drawn on, and the language. 0 = nothing to read. The line under it shows the start of the text.",
                draw: (c) => {
                  const lim = c.loaded.record.limits[`${T}.page_text`] ?? [0, Number.MAX_SAFE_INTEGER];
                  return (
                    <span className="row">
                      page
                      <NumberBox value={int(c.row, "page_text")} min={lim[0]} max={lim[1]} onChange={(v) => c.setRow((r) => setInt(r, "page_text", v))} />
                      on
                      <Choice value={int(c.row, "page_material")} options={opts(t.page_materials)} onChange={(v) => c.setRow((r) => setInt(r, "page_material", v))} />
                    </span>
                  );
                },
                under: (c) => {
                  const pages = c.loaded.pages;
                  if (pages.length === 0) return null;
                  return (
                    <span className="weak" title={pages.join("\n\n— next page —\n\n")}>
                      {`${pages.length === 1 ? "1 page" : `${pages.length} pages`} · "${[...pages[0]].slice(0, 80).join("")}…"`}
                    </span>
                  );
                },
              },
              {
                kind: "choice",
                col: "food_type",
                label: "Pet food",
                help: "What a hunter's pet eats it as (meat, fish, cheese, bread, fungus, fruit, raw meat, raw fish). None = pets won't eat it.",
                options: opts(t.foods),
              },
              {
                kind: "int",
                col: "random_property",
                rare: true,
                label: "Random suffix",
                help: 'A random suffix ("of the Bear" and so on, an item_enchantment_template id): when it drops it gets one of that list\'s suffixes and their stats. 0 = none.',
              },
            ],
          },
        ],
      },
      {
        name: "Comes from",
        sections: [
          {
            title: "Where it comes from",
            help: "Read when the item opened. Loot, vendor lists and quests are edited in their own editors.",
            before: (c) => <ComesFrom c={c} st={st} />,
            find: ["Where it comes from"],
          },
        ],
      },
      {
        name: "Advanced",
        advanced: [
          {
            table: T,
            title: "Every column",
            fixed: ["entry", "patch"],
            money: ["buy_price", "sell_price", "min_money_loot", "max_money_loot"],
          },
        ],
      },
    ],

    parse: (raw): Loaded<Extra> => ({ ...raw, record: fromWire(raw.record) }),
    name: (c) => text(row(c) ?? {}, "name"),
    color: (c) => n.quality.get(int(row(c) ?? {}, "quality"))?.color,
    summary: (c) => {
      const r = row(c);
      if (!r) return [];
      const q = n.quality.get(int(r, "quality"))?.name ?? "?";
      const out = [{ text: `${q} ${n.kindShort(int(r, "class"), int(r, "subclass")).toLowerCase()}`, tab: "General" }];
      const slot = int(r, "inventory_type");
      if (slot !== 0) out.push({ text: n.slotName(slot), tab: "General" });
      const need = int(r, "required_level");
      if (need > 0) out.push({ text: `Level ${need}`, tab: "General" });
      else if (int(r, "item_level") > 0) out.push({ text: `Item level ${int(r, "item_level")}`, tab: "General" });
      return out;
    },
    blocker: (c) => {
      const r = row(c);
      if (!r) return null;
      if (text(r, "name").trim() === "") return "It needs a name";
      if (int(r, "display_id") === 0) return "It needs a model (a display under General)";
      for (let k = 1; k <= DAMAGE_N; k++) {
        if (float(r, `dmg_min${k}`) > float(r, `dmg_max${k}`)) return `Damage ${k}: the least is more than the most`;
      }
      return null;
    },
    label: (c) => `Edit item ${text(row(c) ?? {}, "name")} (${c.loaded.id})`,
    wizard: (p) => <NewItem {...p} n={n} />,
  };
}

// ── ✚ New item ──────────────────────────────────────────────────────────────────────────

/** A new item: name, kind, slot, quality, levels and model; starts from the open item's kind,
 *  slot, model and how it's carried (never its stats). */
function NewItem(p: WizardProps & { n: Names }) {
  const { n } = p;
  const from = p.open as Loaded<Extra> | null;
  const src = from ? rows(from.record, T)[from.effective ?? 0] : undefined;
  const [v, setV] = useState(() => ({
    name: "",
    class: src ? int(src, "class") : 0,
    subclass: src ? int(src, "subclass") : 0,
    inventory_type: src ? int(src, "inventory_type") : 0,
    quality: src ? int(src, "quality") : 1,
    item_level: src ? int(src, "item_level") : 1,
    required_level: src ? int(src, "required_level") : 0,
    display_id: src ? int(src, "display_id") : 0,
  }));
  const [id, setId] = useState<number | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [adding, setAdding] = useState(false);
  useEffect(() => {
    void call<number>("item.next_id").then(setId, () => {});
  }, []);
  const set = (k: keyof typeof v, x: number | string) => setV((o) => ({ ...o, [k]: x }));
  const blocker = v.name.trim() === "" ? "Give it a name" : v.display_id === 0 ? "Pick its model (a display)" : id === null ? "Waiting for a free id…" : null;
  const create = async () => {
    setError(null);
    setAdding(true);
    try {
      p.onDone(await call<number>("item.add", { ...v, like: src ? p.openId : null }));
    } catch (e) {
      setError((e as Error).message);
      setAdding(false);
    }
  };
  const subs = n.subs(v.class);
  return (
    <Modal title="New item" width={640} onClose={p.onClose}>
      <div className="hline" />
      <div className="grid">
        <FieldRow name="Name" help="The item's name, in its quality's colour.">
          <TextBox value={v.name} onChange={(x) => set("name", x)} />
        </FieldRow>
        <FieldRow name="Kind" help="Its class and subclass: weapon › sword, armor › plate, consumable › potion …">
          <Choice
            value={v.class}
            options={n.classOptions}
            onChange={(x) => x !== v.class && setV((o) => ({ ...o, class: x, subclass: n.subs(x)[0]?.value ?? 0 }))}
          />
          {subs.length > 1 && <Choice value={v.subclass} options={subs} onChange={(x) => set("subclass", x)} />}
        </FieldRow>
        <FieldRow name="Worn in" help="The slot it's equipped in; Not equipped for anything else.">
          <Choice value={v.inventory_type} options={opts(n.t.slots)} onChange={(x) => set("inventory_type", x)} />
        </FieldRow>
        <FieldRow name="Quality" help="Poor (grey) to Legendary (orange): its name's colour, and how loot rules and disenchanting treat it.">
          <Choice value={v.quality} options={n.qualities} onChange={(x) => set("quality", x)} />
        </FieldRow>
        <FieldRow name="Item level" help="How strong it is meant to be; Blizzard's usual weapon damage follows it.">
          <NumberBox value={v.item_level} min={0} max={255} onChange={(x) => set("item_level", x)} />
        </FieldRow>
        <FieldRow name="Required level" help="The level a player needs to use it; 0 = any.">
          <NumberBox value={v.required_level} min={0} max={255} onChange={(x) => set("required_level", x)} />
        </FieldRow>
        <FieldRow
          name="Model"
          help="How it looks (and its icon): an ItemDisplayInfo.dbc id. Open an item before making a new one to start from its kind, slot, model and how it's carried."
          under={src ? <span className="weak">{`Started from ${text(src, "name")} (${p.openId}): its kind, slot, model and how it's carried`}</span> : undefined}
        >
          <IdBox value={v.display_id} lookup={n.displays} onChange={(x) => set("display_id", x)} />
        </FieldRow>
        <FieldRow name="Id" help="Its entry: the next free one, taken again when it's created.">
          <NextFreeId id={id} />
        </FieldRow>
      </div>
      <div className="weak pad">Stats, damage, spells and prices are set in the editor afterwards.</div>
      <div className="hline" />
      <div className="row">
        <button title="Close without adding anything" onClick={p.onClose}>
          Cancel
        </button>
        {error && <span className="red">{error}</span>}
        <span className="grow" />
        {blocker && <span className="weak">{blocker}</span>}
        <button
          disabled={!!blocker || adding || !p.app.sandbox}
          title={adding ? "Adding…" : (blocker ?? "Add it to the sandbox as one history entry")}
          onClick={() => void create()}
        >
          ✚ Create item
        </button>
      </div>
    </Modal>
  );
}

// ── The window ──────────────────────────────────────────────────────────────────────────

export const ItemEditor = defineEditor<Extra, Catalog, Names, State>({
  window: "items",
  key: "item",
  names,
  items: (n) => n.list,
  useState() {
    const dbc = useDbcNames();
    const quests = useQuestNames();
    const locks = useLockNames();
    const listNames = useListNames();
    return useMemo(() => ({ dbc, quests, locks, listNames }), [dbc, quests, locks, listNames]);
  },
  spec,
});
