// The item's tooltip as the game shows it, from the record as edited: the lines the 1.12
// client writes, in its order and wording (its own text from the client's files:
// editor/tipdata.ts),
// for an item fresh in a bag and no character in particular, so nothing is red for a level
// or class and no set piece counts as worn. Beside it, as item sites show them: the item's
// icon, and what a vendor pays for it under the lines.

import { useEffect, useState } from "react";
import { float, int, Row, text } from "../../data/record";
import { ALL_CLASSES, ALL_RACES, ALLIANCE, CLASS_BITS, HORDE, RACE_BITS } from "../../data/classes";
import { Coins, GameIcon, GameTip, HelpedTip, TIP, TipLine } from "../../kit/gametip";
import { useReading } from "../../editor/settle";
import { LockSide, readLock } from "../../lists/lock";
import { C, DAMAGE_N, Names, row, State } from "./shared";
import { setLines, TipData, useTipData } from "../../editor/tipdata";

const HELP =
  "How its tooltip reads in game, as edited: the game's own lines, in its order, for an item fresh in a bag. Nothing here depends on a character, so no line is red and no set piece counts as worn; a random suffix isn't named. The icon and the sell price are extras (the game shows the price only at a vendor).";

const SPELLS_N = 5;
const STATS_N = 10;

/** `bonding` → the line's key. */
const BIND: Record<number, string> = { 1: "ITEM_BIND_ON_PICKUP", 2: "ITEM_BIND_ON_EQUIP", 3: "ITEM_BIND_ON_USE", 4: "ITEM_BIND_QUEST", 5: "ITEM_BIND_QUEST" };
/** `inventory_type` → its `INVTYPE_…` key (the game has no line for a few of them). */
const SLOT: Record<number, string> = {
  1: "HEAD", 2: "NECK", 3: "SHOULDER", 4: "BODY", 5: "CHEST", 6: "WAIST", 7: "LEGS", 8: "FEET", 9: "WRIST", 10: "HAND", 11: "FINGER",
  12: "TRINKET", 13: "WEAPON", 14: "SHIELD", 15: "RANGED", 16: "CLOAK", 17: "2HWEAPON", 19: "TABARD", 20: "ROBE", 21: "WEAPONMAINHAND",
  22: "WEAPONOFFHAND", 23: "HOLDABLE", 24: "AMMO", 25: "THROWN", 26: "RANGEDRIGHT", 28: "RELIC",
};
const BAG = 18;
const CLOAK = 16;
const WEAPON = 2;
const AMMO = 6;
/** `stat_type` → its key, in the order the game lists them. */
const STATS: [number, string][] = [[4, "STRENGTH"], [3, "AGILITY"], [7, "STAMINA"], [5, "INTELLECT"], [6, "SPIRIT"], [1, "HEALTH"], [0, "MANA"]];
/** The resistance columns by school (1 holy … 6 arcane), and the order single ones are listed in. */
const RESIST = ["holy_res", "fire_res", "nature_res", "frost_res", "shadow_res", "arcane_res"];
const RESIST_ORDER = [6, 2, 3, 4, 5];
const TRIGGER = ["ITEM_SPELL_TRIGGER_ONUSE", "ITEM_SPELL_TRIGGER_ONEQUIP", "ITEM_SPELL_TRIGGER_ONPROC"];
const FLAG_CONJURED = 0x2;
const FLAG_OPENS = 0x4;
/** A lock's way: a key item, or a kind of lock at a skill. */
const KEY_ITEM = 1;
const KEY_SKILL = 2;

/** Races and classes by id, in the client's tables' order (a mask's bit is 1 << (id − 1)). */
const byBit = (bits: [number, string][]) => [...bits].sort((a, b) => a[0] - b[0]);
const RACES = byBit(RACE_BITS);
const CLASSES = byBit(CLASS_BITS);

const sign = (v: number) => (v > 0 ? "+" : "-");
/** A damage bound as the game rounds it: the least down, the most up. */
const least = (m: number) => Math.trunc(m > 0 ? m : m - 0.99999);
const most = (m: number) => Math.trunc(m > 0 ? m + 0.99999 : m);

/** The spells its lines name (the slots in use), and its set. */
const spellsOf = (r: Row) => [...Array(SPELLS_N).keys()].map((k) => int(r, `spellid_${k + 1}`)).filter((id) => id > 0);

/** The tooltip being written: each part of the item adds its lines, in the game's order. */
class Lines {
  readonly list: TipLine[] = [];
  constructor(
    private readonly r: Row,
    private readonly tip: TipData,
    private readonly n: Names,
    private readonly st: State,
    /** Its lock as edited (a Lock.dbc row), when it has one. */
    private readonly lock: Row | null,
  ) {}

  /** The whole tooltip. */
  static of(r: Row, tip: TipData, n: Names, st: State, lock: Row | null): TipLine[] {
    const l = new Lines(r, tip, n, st, lock);
    l.head();
    l.slot();
    l.damage();
    l.defence();
    l.limits();
    l.spells();
    l.set();
    l.foot();
    return l.list;
  }

  private add(text: string | null, color?: string, right?: string) {
    if (text !== null) this.list.push({ text, color, right });
  }

  /** The game's line under `key` (none when the client has no such line). */
  private say(key: string, args: (string | number)[] = [], color?: string) {
    this.add(this.tip.say(key, ...args), color);
  }

  private int(col: string) {
    return int(this.r, col);
  }

  /** Its name, then what it is before anything else: conjured, bound, unique, a quest's
   *  start, locked. */
  private head() {
    const { r } = this;
    this.list.push({ text: text(r, "name"), color: this.n.quality.get(this.int("quality"))?.color, title: true });
    if (this.int("flags") & FLAG_CONJURED) this.say("ITEM_CONJURED");
    const bind = BIND[this.int("bonding")];
    if (bind) this.say(bind);
    const unique = this.int("max_count");
    if (unique === 1) this.say("ITEM_UNIQUE");
    else if (unique > 1) this.say("ITEM_UNIQUE_MULTIPLE", [unique]);
    if (this.int("start_quest") !== 0) this.say("ITEM_STARTS_QUEST");
    if (this.locked) {
      this.say("LOCKED", [], TIP.red);
      // The line under it reads the lock's first way.
      const [way, what] = this.lock ? [int(this.lock, "Type0"), int(this.lock, "Index0")] : [0, 0];
      if (way === KEY_ITEM) this.say("LOCKED_WITH_ITEM", [this.n.items.name(what) ?? ""]);
      if (way === KEY_SKILL) this.say("LOCKED_WITH_SPELL_KNOWN", [this.st.locks.types.find(([id]) => id === what)?.[1] ?? ""]);
    }
  }

  private get locked(): boolean {
    return this.int("lock_id") !== 0;
  }

  /** Where it's worn and what kind it is, in one line; a bag's size in its place. */
  private slot() {
    const [cls, worn] = [this.int("class"), this.int("inventory_type")];
    const kind = this.tip.kind(cls, this.int("subclass"));
    if (worn === BAG) {
      if (kind) this.say("CONTAINER_SLOTS", [this.int("container_slots"), kind.name]);
      return;
    }
    // Ammo says its class ("Projectile") where others say their slot.
    const where = cls === AMMO ? this.n.className(cls) : SLOT[worn] ? this.tip.say(`INVTYPE_${SLOT[worn]}`) : null;
    const what = worn === CLOAK || !kind || kind.hidden ? null : kind.name;
    if (where !== null && what !== null) this.add(where, undefined, what);
    else this.add(where ?? what);
  }

  /** A weapon's damage ranges (the first with its speed), then its damage per second. */
  private damage() {
    const cls = this.int("class");
    const secs = this.int("delay") / 1000;
    let first = true;
    let perSwing = 0;
    for (let k = 1; k <= DAMAGE_N; k++) {
      const [min, max, school] = [float(this.r, `dmg_min${k}`), float(this.r, `dmg_max${k}`), this.int(`dmg_type${k}`)];
      const [lo, hi] = [least(min), most(max)];
      if (lo === 0 && hi === 0) continue;
      const named = school !== 0 ? [this.tip.say(`SPELL_SCHOOL${school}_CAP`) ?? ""] : [];
      // Ammo adds to the weapon's damage per second; anything else hits for a range.
      const [key, args]: [string, (string | number)[]] =
        cls === AMMO
          ? [school !== 0 ? "AMMO_SCHOOL_DAMAGE_TEMPLATE" : "AMMO_DAMAGE_TEMPLATE", [(lo + hi) / 2, ...named]]
          : school !== 0
            ? ["DAMAGE_TEMPLATE_WITH_SCHOOL", [lo, hi, ...named]]
            : lo === hi
              ? ["SINGLE_DAMAGE_TEMPLATE", [lo]]
              : ["DAMAGE_TEMPLATE", [lo, hi]];
      const speed = first && cls === WEAPON ? `${this.tip.say("SPEED") ?? ""} ${secs.toFixed(2)}` : undefined;
      this.add(this.tip.say(first ? key : `PLUS_${key}`, ...args), undefined, speed);
      perSwing += (min + max) / 2;
      first = false;
    }
    if (!first && cls === WEAPON && secs > 0) this.say("DPS_TEMPLATE", [perSwing / secs]);
  }

  /** Armor and block, the stats it adds, its resistances, and what an item carries of its
   *  own: a random suffix to come, its durability, how long it lasts. */
  private defence() {
    if (this.int("armor") > 0) this.say("ARMOR_TEMPLATE", [this.int("armor")]);
    if (this.int("block") > 0) this.say("SHIELD_BLOCK_TEMPLATE", [this.int("block")]);
    for (const [type, key] of STATS) {
      for (let k = 1; k <= STATS_N; k++) {
        const v = this.int(`stat_value${k}`);
        if (this.int(`stat_type${k}`) === type && v !== 0) this.say(`ITEM_MOD_${key}`, [sign(v), Math.abs(v)]);
      }
    }
    const res = RESIST.map((col) => this.int(col));
    if (res[0] !== 0 && res.every((v) => v === res[0])) this.say("ITEM_RESIST_ALL", [sign(res[0]), Math.abs(res[0])]);
    else {
      for (const school of RESIST_ORDER) {
        const v = res[school - 1];
        if (v !== 0) this.say("ITEM_RESIST_SINGLE", [sign(v), Math.abs(v), this.tip.say(`SPELL_SCHOOL${school}_CAP`) ?? ""]);
      }
    }
    if (this.int("random_property") !== 0) this.say("ITEM_RANDOM_ENCHANT", [], TIP.green);
    const durability = this.int("max_durability");
    if (durability > 0) this.say("DURABILITY_TEMPLATE", [durability, durability]);
    this.lasts(this.int("duration"));
  }

  /** "Duration: 2 hrs": the largest unit that fits, rounded up. */
  private lasts(seconds: number) {
    if (seconds <= 0) return;
    const [unit, size] = ([["DAYS", 86400], ["HOURS", 3600], ["MIN", 60]] as [string, number][]).find(([, s]) => seconds >= s) ?? ["SEC", 1];
    this.say(`ITEM_DURATION_${unit}`, [Math.ceil(seconds / size)]);
  }

  /** Who can use it: races and classes, level, skill, spell, PvP rank, reputation. */
  private limits() {
    this.racesAndClasses();
    if (this.int("required_level") > 1) this.say("ITEM_MIN_LEVEL", [this.int("required_level")]);
    const skill = this.st.dbc.skills.name(this.int("required_skill"));
    if (skill !== undefined) this.skill(skill, this.int("required_skill_rank"));
    const spell = this.st.dbc.spells.name(this.int("required_spell"));
    if (spell !== undefined) this.say("ITEM_REQ_SKILL", [spell]);
    const rank = this.int("required_honor_rank");
    if (rank !== 0) this.say("ITEM_REQ_SKILL", [this.rankTitle(rank)]);
    const faction = this.st.dbc.factions.name(this.int("required_reputation_faction"));
    if (faction !== undefined) {
      this.say("ITEM_REQ_REPUTATION", [faction, this.tip.say(`FACTION_STANDING_LABEL${this.int("required_reputation_rank") + 1}`) ?? ""]);
    }
  }

  private skill(name: string, rank: number) {
    this.add(this.tip.needsSkill(name, rank));
  }

  /** One race and one class at most read "Orc Warrior Only."; otherwise a list each, left
   *  out for one that lets everyone in. */
  private racesAndClasses() {
    const [races, classes] = [this.int("allowable_race"), this.int("allowable_class")];
    const several = (mask: number) => (mask & (mask - 1)) !== 0;
    const allowed = (rows: [number, string][], mask: number) => rows.filter(([bit]) => mask & bit).map(([, name]) => name);
    if (several(races) || several(classes)) {
      const list = (key: string, rows: [number, string][], mask: number) => {
        const names = allowed(rows, mask);
        if (names.length > 0 && names.length < rows.length) this.say(key, [names.join(", ")]);
      };
      list("ITEM_RACES_ALLOWED", RACES, races & ALL_RACES);
      list("ITEM_CLASSES_ALLOWED", CLASSES, classes & ALL_CLASSES);
      return;
    }
    const only = [...allowed(RACES, races), ...allowed(CLASSES, classes)].join(" ");
    if (only) this.say("RACE_CLASS_ONLY", [only]);
  }

  /** A PvP rank's title: the Alliance's or the Horde's by who can use the item, else both
   *  ("Private / Scout"). The game's keys end in 1 for the Alliance, 0 for the Horde. */
  private rankTitle(rank: number): string {
    const races = this.int("allowable_race") & ALL_RACES;
    const sides = [[ALLIANCE, 1], [HORDE, 0]].filter(([side]) => races === 0 || races & side);
    const titles = sides.map(([, key]) => this.tip.say(`PVP_RANK_${rank}_${key}`) ?? "");
    return [...new Set(titles)].join(" / ");
  }

  /** A green line per spell that says what it does, with its charges under it. */
  private spells() {
    for (let k = 1; k <= SPELLS_N; k++) {
      const does = this.tip.spell(this.int(`spellid_${k}`));
      if (does === null) continue;
      const when = TRIGGER[this.int(`spelltrigger_${k}`)];
      this.add(when ? `${this.tip.say(when) ?? ""} ${does}` : does, TIP.green);
      const charges = this.int(`spellcharges_${k}`);
      if (charges !== 0 && charges !== -1) this.say(Math.abs(charges) === 1 ? "ITEM_SPELL_CHARGES" : "ITEM_SPELL_CHARGES_P1", [Math.abs(charges)]);
    }
  }

  /** Its set: the name with how many pieces, each piece, then what wearing several gives. */
  private set() {
    const set = this.tip.set(this.int("set_id"));
    if (!set) return;
    this.add("");
    this.list.push(...setLines(this.tip, set, (entry) => this.n.items.name(entry), (id) => this.st.dbc.skills.name(id)));
  }

  /** Its description in quotes, then how a click uses it. */
  private foot() {
    const description = text(this.r, "description");
    if (description) this.add(`"${description}"`, TIP.gold);
    if (this.int("flags") & FLAG_OPENS && !this.locked) this.say("ITEM_OPENABLE", [], TIP.green);
    else if (this.int("page_text") !== 0) this.say("ITEM_READABLE", [], TIP.green);
  }
}

/** Its lock (lock `id`; 0 = none): as edited once the lock's box has it (the Contents tab),
 *  else as read here, again whenever the record is. */
function useLock(c: C, id: number): Row | null {
  const edited = (c.side.lock as LockSide | undefined)?.edit ?? null;
  const [read, setRead] = useState<{ id: number; of: unknown; row: Row | null } | null>(null);
  const have = read !== null && read.id === id && read.of === c.loaded;
  const wanted = id !== 0 && edited === null && !have;
  useEffect(() => {
    if (!wanted) return;
    let live = true;
    const of = c.loaded;
    const land = (row: Row | null) => live && setRead({ id, of, row });
    void readLock(id).then(land, () => land(null));
    return () => {
      live = false;
    };
  }, [wanted, id, c.loaded]);
  useReading(wanted);
  return edited ?? (have ? read.row : null);
}

/** The item's icon and tooltip, as edited. */
export function ItemTip({ c, n, st }: { c: C; n: Names; st: State }) {
  const r = row(c);
  const tip = useTipData(r ? spellsOf(r) : [], r ? int(r, "set_id") : 0);
  const lock = useLock(c, r ? Math.max(0, int(r, "lock_id")) : 0);
  if (!r) return null;
  const sells = int(r, "sell_price");
  return (
    <HelpedTip help={HELP} icon={<GameIcon name={n.icon(int(r, "display_id"))} />}>
      <GameTip
        lines={Lines.of(r, tip, n, st, lock)}
        foot={
          sells > 0 ? (
            <span className="row">
              Sell Price: <Coins copper={sells} />
            </span>
          ) : undefined
        }
      />
    </HelpedTip>
  );
}
