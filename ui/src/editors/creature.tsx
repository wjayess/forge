// Creatures (the bar): a creature (its creature_template patch rows, its translated name and
// subname, its reputation on kill), with every list it has edited in place (drops, weapons,
// spell list, what it sells and teaches, gossip menu, AI events), and the quests it starts and
// ends (read only). forge's side is src/web/creature.rs.

import { useEffect, useMemo, useState } from "react";
import { call } from "../bridge";
import { float, fromWire, int, newRow, RecordData, Row, rows, rowsMut, setFloat, setInt, setText, text } from "../data/record";
import {
  CreatureDisplayNames,
  DbcNames,
  FactionNames,
  useCreatureDisplayNames,
  useDbcNames,
  useFactionNames,
  useItemNames,
  useListNames,
  useQuestNames,
} from "../data/names";
import { defineEditor } from "../editor/define";
import { Slots, SlotsBox } from "../editor/slots";
import type { Ctx, EditorSpec, Loaded, RowCtx, SectionSpec, WizardProps } from "../editor/spec";
import { Translations } from "../editor/translations";
import { Copy, EditMark, Help } from "../kit/basics";
import { Check, Choice, IdBox, Lookup, MoneyBox, NextFreeId, NumberBox, Option, Tags, TextBox } from "../kit/boxes";
import { Col, FieldRow, ListBox, ListItem } from "../kit/layout";
import { Preview } from "../kit/modelview";
import { Modal, openWindow } from "../kit/windows";
import { AiEventsBox } from "../lists/ai";
import { CLASS_BITS, RACE_BITS } from "../data/classes";
import { GossipBox } from "../lists/gossip";
import { Host, listsAttachment, LootBox } from "../lists/loot";
import { SpellListBox } from "../lists/spells";
import { SELLS, TEACHES, TradeBox } from "../lists/trade";
import { WeaponsBox } from "../lists/weapons";

const T = "creature_template";
const LOCALES = "locales_creature";
const REP = "creature_onkill_reputation";

// ── What forge sends ────────────────────────────────────────────────────────────────────

/** entry, name, subname, level_min, level_max, rank, type */
type Summary = [number, string, string, number, number, number, number];
type Catalog = { creatures: Summary[] };
type Extra = { patch: number; effective: number | null; starts: number[]; ends: number[] };
type C = Ctx<Extra>;
type RC = RowCtx<Extra>;

// ── What its numbers mean (VMaNGOS) ───────────────────────────

const RANKS: [number, string][] = [[0, "Normal"], [1, "Elite"], [2, "Rare elite"], [3, "Boss"], [4, "Rare"]];
const TYPES: [number, string][] = [
  [0, "None"], [1, "Beast"], [2, "Dragonkin"], [3, "Demon"], [4, "Elemental"], [5, "Giant"], [6, "Undead"],
  [7, "Humanoid"], [8, "Critter"], [9, "Mechanical"], [10, "Not specified"], [11, "Totem"],
];
const FAMILIES: [number, string][] = [
  [0, "None"], [1, "Wolf"], [2, "Cat"], [3, "Spider"], [4, "Bear"], [5, "Boar"], [6, "Crocolisk"], [7, "Carrion bird"],
  [8, "Crab"], [9, "Gorilla"], [11, "Raptor"], [12, "Tallstrider"], [15, "Felhunter"], [16, "Voidwalker"],
  [17, "Succubus"], [19, "Doomguard"], [20, "Scorpid"], [21, "Turtle"], [23, "Imp"], [24, "Bat"], [25, "Hyena"],
  [26, "Owl"], [27, "Wind serpent"],
];
/** The classes creature_classlevelstats has: mangosd won't start with a creature of any other
 *  (0 included). */
const CLASSES: [number, string][] = [[1, "Warrior"], [2, "Paladin"], [4, "Rogue"], [8, "Mage"]];
const CLASS_HELP =
  "Sets its base health, damage, armor and mana at each level (creature_classlevelstats): Paladins and Mages have mana, Warriors and Rogues don't. Only these four exist for creatures: the server won't start with any other.";
/** npc_flags (UNIT_NPC_FLAG_*, 1.12): bit, name, what it does. */
const NPC_FLAGS: [number, string, string][] = [
  [0x1, "Gossip", "It talks: right-clicking it shows its gossip menu (Interactions › Gossip)."],
  [0x2, "Quest giver", "It gives or takes quests: the ! and ? over its head (Interactions › Quests; who starts and ends a quest is set in the quest editor)."],
  [0x4, "Vendor", "It sells items (Interactions › Sells)."],
  [0x8, "Flight master", "Flies players between the flight points they know."],
  [0x10, "Trainer", "It trains players: spells, professions, riding or pet skills (Interactions › Teaches)."],
  [0x20, "Spirit healer", "Resurrects dead players' ghosts at a graveyard (with resurrection sickness)."],
  [0x40, "Spirit guide", "A battleground spirit guide: dead players gather by it and are resurrected in waves."],
  [0x80, "Innkeeper", "An innkeeper: players can make the inn their home (hearthstone) and rest there."],
  [0x100, "Banker", "Opens the player's bank."],
  [0x200, "Petitioner", "Sells guild charters and takes them back once signed."],
  [0x400, "Tabard designer", "Lets a guild design its tabard."],
  [0x800, "Battlemaster", "Queues players for a battleground."],
  [0x1000, "Auctioneer", "Opens the auction house."],
  [0x2000, "Stable master", "Stables hunters' pets."],
  [0x4000, "Repairs", "Repairs players' gear (only with Vendor as well)."],
];
const SCHOOLS: [number, string][] = [[0, "Physical"], [1, "Holy"], [2, "Fire"], [3, "Nature"], [4, "Frost"], [5, "Shadow"], [6, "Arcane"]];
const SCHOOL_BITS: [number, string][] = SCHOOLS.map(([k, n]) => [1 << k, n]);
const MECHANICS = [
  "Charm", "Disorient", "Disarm", "Distract", "Fear", "Fumble", "Root", "Pacify", "Silence", "Sleep", "Snare", "Stun",
  "Freeze", "Knockout", "Bleed", "Bandage", "Polymorph", "Banish", "Shield", "Shackle", "Mount", "Persuade", "Turn",
  "Horror", "Invulnerability", "Interrupt", "Daze", "Discovery", "Immune shield", "Sap",
];
const MECHANIC_BITS: [number, string][] = MECHANICS.map((n, k) => [2 ** k, n]);
const INHABIT: [number, string][] = [[0x1, "Ground"], [0x2, "Water"], [0x4, "Air"]];
const MOVEMENT: [number, string][] = [[0, "Stays put"], [1, "Wanders"], [2, "Follows waypoints"]];
const STANDINGS: [number, string][] = [[0, "Hated"], [1, "Hostile"], [2, "Unfriendly"], [3, "Neutral"], [4, "Friendly"], [5, "Honored"], [6, "Revered"], [7, "Exalted"]];
/** The AIs VMaNGOS knows by name (ai_name). */
const AIS: [string, string][] = [
  ["", "Default (by its type and flags)"],
  ["EventAI", "EventAI (runs its AI events)"],
  ["GuardAI", "GuardAI (a city guard)"],
  ["BasicAI", "BasicAI (melee only)"],
  ["NullAI", "NullAI (does nothing)"],
  ["TotemAI", "TotemAI (a totem)"],
];

const opts = (list: [number, string][]): Option[] => list.map(([value, label]) => ({ value, label }));
const levels = (lo: number, hi: number) => (hi > lo ? `${lo}–${hi}` : `${lo}`);
const isElite = (rank: number) => rank !== 0 && rank !== 4;
/** The XP a kill gives a player of the creature's own level (VMaNGOS MaNGOS::XP::Gain at rate
 *  1; `dungeon`: elites give 2.5× in a 5-man dungeon instead of 2×). */
const killXp = (level: number, rank: number, mult: number, dungeon: boolean) =>
  Math.floor((level * 5 + 45) * (!isElite(rank) ? 1 : dungeon ? 2.5 : 2) * mult);
const trimNum = (x: number) => String(Math.round(x * 100) / 100);
const classProblem = (k: number) =>
  CLASSES.some(([c]) => c === k) ? null : k === 0 ? "None: the server won't start" : `Class ${k}: the server won't start`;

// ── Names ───────────────────────────────────────────────────────────────────────────────

function names(cat: Catalog | undefined) {
  const all = cat?.creatures ?? [];
  const list: ListItem[] = all.map(([id, n, sub, lo, hi, rank]) => {
    const r = rank !== 0 ? ` ${RANKS.find((x) => x[0] === rank)?.[1] ?? ""}` : "";
    return {
      id,
      text: `${n || "(unnamed)"}  [${levels(lo, hi)}]`,
      lc: `${n} ${sub}`.toLowerCase(),
      more: sub || rank !== 0 ? `${sub ? `<${sub}>\n` : ""}Level ${levels(lo, hi)}${r}` : undefined,
    };
  });
  return { list, creatures: new Lookup(all.map(([id, n]) => [id, n])) };
}
type Names = ReturnType<typeof names>;

type State = {
  dbc: DbcNames;
  quests: Lookup;
  items: Lookup;
  factions: FactionNames;
  displays: CreatureDisplayNames;
  listNames: Map<string, string>;
};

// ── Shared bits ─────────────────────────────────────────────────────────────────────────

const row = (c: C) => c.rowOf(T)?.row ?? null;
const setRow = (c: C, fn: (r: Row) => void) =>
  c.change((d) => {
    const r = rowsMut(d, T)[c.at];
    if (r) fn(r);
  });
const rowCtx = (c: C): RC | null => {
  const ref = c.rowOf(T);
  return ref ? { ...c, table: T, row: ref.row, setRow: (fn) => setRow(c, fn) } : null;
};

const openQuest = (c: C, id: number) => c.leaveTo(() => void openWindow("quests", { id }));
const openItem = (c: C, id: number) => c.leaveTo(() => void openWindow("items", { id }));
/** ✏ on a display: the display editor, which can then save a copy just for this creature. */
const openDisplay = (c: C, id: number, column: string) =>
  c.leaveTo(() => void openWindow("displays", { id, from: { entry: c.loaded.id, name: text(row(c) ?? {}, "name"), column } }));

/** What the in-place lists need from this editor. */
function host(c: C, st: State): Host {
  const r = row(c) ?? {};
  return {
    c,
    me: { kind: "creature", id: c.loaded.id },
    name: text(r, "name") || `creature ${c.loaded.id}`,
    noun: "creature",
    items: st.items,
    openItem: (id) => openItem(c, id),
    listNames: st.listNames,
    rank: int(r, "rank"),
  };
}

/** What kind of trainer it is, and whom it turns away (above its Teaches box). */
const TRAINER_TYPES: [number, string][] = [[0, "Class"], [1, "Mounts"], [2, "Professions"], [3, "Pets"]];
/** ChrClasses / ChrRaces ids (a mask's bit n is id n + 1), with what 0 means. */
const byId = (bits: [number, string][], none: string): Option[] => [{ value: 0, label: none }, ...bits.map(([bit, label]) => ({ value: Math.log2(bit) + 1, label })).sort((x, y) => x.value - y.value)];
const TRAINER_CLASSES = byId(CLASS_BITS, "None");
const TRAINER_RACES = byId(RACE_BITS, "Anyone");

function Trains({ c, st }: { c: C; st: State }) {
  const r = row(c);
  if (!r) return null;
  const set = (col: string) => (v: number) => setRow(c, (x) => setInt(x, col, v));
  return (
    <div className="grid">
      <FieldRow name="Trains" help="What kind of trainer it is. Class: trains its class only. Mounts: trains its race (or anyone exalted with its faction). Professions: trains whoever knows its needed spell. Pets: trains hunters.">
        <Choice value={int(r, "trainer_type")} options={opts(TRAINER_TYPES)} onChange={set("trainer_type")} />
      </FieldRow>
      <FieldRow name="Trains class" help="For a class trainer: the class it trains; everyone else is turned away (with None it trains nobody). Other kinds of trainer don't use it.">
        <Choice value={int(r, "trainer_class")} options={TRAINER_CLASSES} onChange={set("trainer_class")} />
      </FieldRow>
      <FieldRow name="Trains race" help="For a mount trainer: the race it trains; players of another race are turned away unless they are exalted with its faction. Anyone = no limit. Other kinds of trainer don't use it.">
        <Choice value={int(r, "trainer_race")} options={TRAINER_RACES} onChange={set("trainer_race")} />
      </FieldRow>
      <FieldRow name="Needs spell" help="For a profession trainer: a spell the player must already know to train with it (the profession itself, for a trainer of its higher ranks). 0 = none. Other kinds of trainer don't use it.">
        <IdBox value={int(r, "trainer_spell")} lookup={st.dbc.spells} onChange={set("trainer_spell")} />
      </FieldRow>
    </div>
  );
}

// ── General ─────────────────────────────────────────────────────────────────────────────

function Faction({ c, st }: { c: RC; st: State }) {
  const f = int(c.row, "faction");
  const [word, color] = st.factions.reaction.get(f) ?? ["Friendly", undefined];
  return (
    <span className="row">
      <IdBox value={f} lookup={st.factions.lookup} onChange={(v) => c.setRow((r) => setInt(r, "faction", v))} />
      <span style={{ color }}>{`• ${word}`}</span>
    </span>
  );
}

const DISPLAYS: Slots = {
  title: "Displays",
  help: "The models it can look like. Each spawn picks one when it appears, by their chances. At most 4.",
  n: 4,
  cols: ["display_id", "display_probability", "display_scale"],
  used: 2,
  full: "A creature has at most 4 displays",
  columns: [
    { heading: "Display", help: "A model with its skin (a CreatureDisplayInfo.dbc id). The name after it is the model file and the first creature using it.", fill: true },
    { heading: "Chance", help: "How likely this one is, against the others' chances (100 and 100 = half each)." },
    { heading: "Size", help: "Its scale (1 = normal, 2 = twice as big). 0 = the size the model has in the client's data, shown after it." },
  ],
};

function Displays({ c, st }: { c: C; st: State }) {
  const rc = rowCtx(c);
  if (!rc) return null;
  const r = rc.row;
  const anyUsed = [1, 2, 3, 4].some((k) => int(r, `display_id${k}`) !== 0 || int(r, `display_probability${k}`) !== 0);
  return (
    <SlotsBox
      s={DISPLAYS}
      c={rc}
      fill={(x, k) => setInt(x, `display_probability${k}`, anyUsed ? 1 : 100)}
      cells={(k) => {
        const id = int(r, `display_id${k}`);
        const scale = float(r, `display_scale${k}`);
        return [
          <span className="row nowrap" key="d">
            <IdBox value={id} lookup={st.displays.lookup} onChange={(v) => rc.setRow((x) => setInt(x, `display_id${k}`, v))} />
            {id > 0 && <EditMark hover="Open it in the display editor" onClick={() => openDisplay(c, id, `display_id${k}`)} />}
          </span>,
          <NumberBox key="p" width={70} value={int(r, `display_probability${k}`)} min={0} max={65535} onChange={(v) => rc.setRow((x) => setInt(x, `display_probability${k}`, v))} />,
          <span className="row nowrap" key="s">
            <NumberBox decimal width={70} value={scale} min={0} max={100} onChange={(v) => rc.setRow((x) => setFloat(x, `display_scale${k}`, v))} />
            {scale === 0 && <span className="weak">{`model's own (×${trimNum(st.displays.scales.get(id) ?? 1)})`}</span>}
          </span>,
        ];
      }}
    />
  );
}

// ── Drops ───────────────────────────────────────────────────────────────────────────────

const DROPS: [string, string, string, string][] = [
  ["loot", "loot_id", "Kill loot", "What its corpse drops (creature_loot_template). Custom = its own table; Shared… = a table other creatures use too (a change asks whether it's for all of them)."],
  ["pickpocket", "pickpocket_loot_id", "Pickpocket loot", "What rogues can pick from its pockets (pickpocketing_loot_template). Custom = its own table; Shared… = a table other creatures use too."],
  ["skinning", "skinning_loot_id", "Skinning loot", "What skinning (or mining, herbalism for some creatures) its corpse gives (skinning_loot_template). Custom = its own table; Shared… = a table other creatures use too."],
];

/** Reputation on kill: a box row per faction it gives reputation with (each table row, one
 *  per patch, holds up to two). */
function Reputation({ c, st }: { c: C; st: State }) {
  if (!c.rec.defaults[REP]) return null;
  const all = rows(c.rec, REP);
  const slots: [number, number][] = all.flatMap((r, i) =>
    [1, 2].filter((n) => n === 1 || int(r, `RewOnKillRepFaction${n}`) !== 0).map((n): [number, number] => [i, n]),
  );
  const patches = all.length > 1 || all.some((r) => int(r, "patch") !== 0);
  const columns: Col[] = [
    { heading: "Faction", help: "The faction whose reputation changes.", fill: true },
    { heading: "Gives", help: "Reputation per kill (negative = lost)." },
    { heading: "Up to", help: "It stops giving reputation once the killer reaches this standing." },
    { heading: "Team", help: "On: the killer's whole group gets it, not just the killer." },
  ];
  if (patches) columns.push({ heading: "From patch", help: "The content patch (0–10) this row starts at; the newest row up to the server's patch is the one used." });
  const set = (i: number, fn: (r: Row) => void) => c.change((d) => fn(rowsMut(d, REP)[i]));
  return (
    <ListBox
      title="Reputation on kill"
      help="Reputation players gain or lose with factions for killing it. At most two factions a row."
      columns={columns}
      rows={slots.map(([i, n]) => {
        const r = all[i];
        const cells = [
          <IdBox key="f" value={int(r, `RewOnKillRepFaction${n}`)} lookup={st.dbc.factions} onChange={(v) => set(i, (x) => setInt(x, `RewOnKillRepFaction${n}`, v))} />,
          <NumberBox key="v" width={70} value={int(r, `RewOnKillRepValue${n}`)} min={-2147483648} max={2147483647} onChange={(v) => set(i, (x) => setInt(x, `RewOnKillRepValue${n}`, v))} />,
          <Choice key="m" value={int(r, `MaxStanding${n}`)} options={opts(STANDINGS)} onChange={(v) => set(i, (x) => setInt(x, `MaxStanding${n}`, v))} />,
          <Check key="t" value={int(r, `IsTeamAward${n}`) !== 0} onChange={(on) => set(i, (x) => setInt(x, `IsTeamAward${n}`, on ? 1 : 0))} />,
        ];
        if (patches) cells.push(n === 1 ? <NumberBox key="p" width={50} value={int(r, "patch")} min={0} max={10} onChange={(v) => set(i, (x) => setInt(x, "patch", v))} /> : <span key="p" />);
        return cells;
      })}
      empty="None"
      addHover="Add a faction"
      onAdd={() =>
        c.change((d) => {
          const list = rowsMut(d, REP);
          // A row's free second slot first, else a new row.
          const free = list.find((r) => int(r, "RewOnKillRepFaction1") !== 0 && int(r, "RewOnKillRepFaction2") === 0);
          if (free) setInt(free, "MaxStanding2", 7);
          else {
            const fresh = newRow(d, REP, { creature_id: c.loaded.id, patch: 0 });
            if (!fresh) return;
            setInt(fresh, "MaxStanding1", 7);
            list.push(fresh);
          }
        })
      }
      onRemove={(ks) =>
        c.change((d) => {
          const list = rowsMut(d, REP);
          const cols = ["RewOnKillRepFaction", "RewOnKillRepValue", "MaxStanding", "IsTeamAward"];
          // Highest first, so a row's second faction goes before its first moves up.
          for (const k of ks) {
            const [i, n] = slots[k];
            const r = list[i];
            if (n === 1) {
              // The second faction moves up; with none, the row goes.
              for (const col of cols) {
                setInt(r, `${col}1`, int(r, `${col}2`));
                setInt(r, `${col}2`, 0);
              }
              if (int(r, "RewOnKillRepFaction1") === 0) list.splice(i, 1);
            } else for (const col of cols) setInt(r, `${col}2`, 0);
          }
        })
      }
    />
  );
}

// ── Interactions ────────────────────────────────────────────────────────────────────────

function NpcFlags({ c }: { c: C }) {
  const r = row(c);
  if (!r) return null;
  const flags = int(r, "npc_flags");
  const has = NPC_FLAGS.filter(([b]) => (flags & b) !== 0);
  const unknown = flags & ~NPC_FLAGS.reduce((m, [b]) => m | b, 0);
  return (
    <ListBox
      title="NPC flags"
      help="What players can do with it when they talk to it (creature_template.npc_flags): gossip, quest giver, vendor, trainer, flight master and the rest. + adds one, - removes the picked one. Sells, Teaches and Gossip below say what it sells, teaches and says. The server reads these at startup: restart the test realm to see a change."
      columns={[{ heading: "Service", help: "One thing it does for players; its ? says what.", fill: true }]}
      rows={has.map(([, n, help]) => [
        <span className="row" key="n">
          {n}
          <Help text={help} />
        </span>,
      ])}
      empty="Nothing: it only stands there"
      note={unknown !== 0 ? <span className="weak">{`and flags forge doesn't name: ${unknown} (Advanced)`}</span> : undefined}
      addOff={has.length === NPC_FLAGS.length ? "It does everything already" : undefined}
      addMenu={(close) => (
        <div className="menu-list scroll">
          {NPC_FLAGS.filter(([b]) => (flags & b) === 0).map(([b, n, help]) => (
            <div
              key={b}
              className="menu-item"
              title={help}
              onClick={() => {
                setRow(c, (x) => setInt(x, "npc_flags", int(x, "npc_flags") | b));
                close();
              }}
            >
              {n}
            </div>
          ))}
        </div>
      )}
      onRemove={(is) => setRow(c, (x) => setInt(x, "npc_flags", is.reduce((m, i) => m & ~has[i][0], int(x, "npc_flags"))))}
    />
  );
}

function Quests({ c, st }: { c: C; st: State }) {
  const { starts, ends } = c.loaded;
  if (starts.length === 0 && ends.length === 0) return <div className="weak">It starts and ends no quests.</div>;
  const line = (label: string, help: string, q: number) => {
    const name = st.quests.name(q) ?? "(unknown quest)";
    return (
      <FieldRow key={`${label}${q}`} name={label} help={help}>
        <span className="row">
          {name}
          <EditMark hover={`Open ${name} in the quest editor`} onClick={() => openQuest(c, q)} />
          <span className="mono weak">#{q}</span>
          <Copy text={String(q)} />
        </span>
      </FieldRow>
    );
  };
  return (
    <div className="grid">
      {starts.map((q) => line("Starts", "A quest it offers players (it's one of the quest's starters). Who starts a quest is changed in the quest editor: ✏.", q))}
      {ends.map((q) => line("Ends", "A quest players turn in to it (it's one of the quest's enders). Who ends a quest is changed in the quest editor: ✏.", q))}
    </div>
  );
}

// ── The preview ─────────────────────────────────────────────────────────────────────────

const PREVIEW_HELP =
  "How it looks in game: the display picked with ⏴ ⏵ (one of its Displays, below; each spawn shows one by their chances). Drag to turn it, right-drag to move the view, the wheel zooms. Its weapons and size aren't drawn here.";

/** The displays it can show (slots 1–4 with a display), and which the preview shows. */
function looks(c: C): { ids: number[]; at: number } {
  const r = row(c);
  const ids = r ? [1, 2, 3, 4].map((k) => int(r, `display_id${k}`)).filter((d) => d > 0) : [];
  const want = (c.side.look as number | undefined) ?? 0;
  return { ids, at: Math.min(Math.max(0, want), Math.max(0, ids.length - 1)) };
}

function CreaturePreview({ c }: { c: C }) {
  const { ids, at } = looks(c);
  const turn = (by: number) => c.setSide("look", () => (at + by + ids.length) % ids.length);
  const under =
    ids.length > 1 ? (
      <div className="row">
        <button className="small" title="The display before" onClick={() => turn(-1)}>
          ⏴
        </button>
        <span className="weak">{`Display ${at + 1} of ${ids.length}`}</span>
        <button className="small" title="The next display" onClick={() => turn(1)}>
          ⏵
        </button>
      </div>
    ) : undefined;
  return <Preview help={PREVIEW_HELP} size={260} under={under} />;
}

// ── The spec ────────────────────────────────────────────────────────────────────────────

function spec(n: Names, st: State): Omit<EditorSpec<Extra>, "key"> {
  void n;
  const general: SectionSpec<Extra> = {
    title: "General",
    table: T,
    aside: (c) => <CreaturePreview c={c} />,
    fields: [
      { kind: "text", col: "name", label: "Name", help: "Shown over its head, on the target frame and in chat when it speaks." },
      { kind: "text", col: "subname", label: "Subname", help: "The line in angle brackets under its name, such as <Weapon Merchant> or <Stormwind Guard>. Empty = none." },
      {
        kind: "custom",
        label: "Level",
        help: "Each spawn gets a level picked at random in this range (the same number twice = always that level). Its health, damage, armor and mana come from its class at that level, times the multipliers under Combat.",
        draw: (c) => (
          <span className="row">
            <NumberBox width={60} value={int(c.row, "level_min")} min={1} max={255} onChange={(v) => c.setRow((r) => setInt(r, "level_min", v))} />
            to
            <NumberBox width={60} value={int(c.row, "level_max")} min={1} max={255} onChange={(v) => c.setRow((r) => setInt(r, "level_max", v))} />
          </span>
        ),
      },
      {
        kind: "custom",
        label: "Faction",
        help: "Its faction template (FactionTemplate.dbc): whom it's friendly, neutral or hostile to, and so the colour of its name. The word beside it is how players see it: Hostile attacks both sides, Unfriendly and Neutral are that to both, Friendly is friendly to at least one side (green in the world).",
        draw: (c) => <Faction c={c} st={st} />,
      },
      { kind: "choice", col: "rank", label: "Rank", help: "Normal; Elite (gold dragon on the portrait, double kill XP); Rare elite (silver dragon, elite); Boss (a skull instead of a level, elite); Rare (silver dragon, normal XP).", options: opts(RANKS) },
      { kind: "choice", col: "type", label: "Creature type", help: "Beast, Humanoid, Undead and so on. Spells and abilities check it (Hibernate takes beasts, Shackle Undead undead, Polymorph humanoids and beasts), as do hunters' tracking and skinning (beasts).", options: opts(TYPES) },
      { kind: "choice", col: "pet_family", label: "Beast family", help: "For beasts: its family (Wolf, Cat, Bear …), which decides whether hunters can tame it and which abilities it can learn as a pet. None for everything else.", options: opts(FAMILIES) },
      {
        kind: "custom",
        label: "Class",
        help: CLASS_HELP,
        draw: (c) => {
          const k = int(c.row, "unit_class");
          const bad = classProblem(k);
          return (
            <span className="row">
              <Choice value={k} options={bad ? [...opts(CLASSES), { value: k, label: k === 0 ? "None" : `Class ${k}`, off: "The server won't start with it" }] : opts(CLASSES)} onChange={(v) => c.setRow((r) => setInt(r, "unit_class", v))} />
              {bad && <span className="red">{bad}</span>}
            </span>
          );
        },
      },
      {
        kind: "custom",
        label: "Civilian",
        help: "Killing it as a player of the other side is a dishonorable kill (it costs honor). Civilians also don't attack players on sight.",
        draw: (c) => <Check value={int(c.row, "civilian") !== 0} onChange={(on) => c.setRow((r) => setInt(r, "civilian", on ? 1 : 0))} />,
      },
      {
        kind: "custom",
        label: "Racial leader",
        help: "A racial leader (Thrall, Magni …): killing it gives the other side's players the racial leader honor reward.",
        draw: (c) => <Check value={int(c.row, "racial_leader") !== 0} onChange={(on) => c.setRow((r) => setInt(r, "racial_leader", on ? 1 : 0))} />,
      },
    ],
  };

  return {
    title: "Creature editor",
    noun: "creature",
    plural: "creatures",
    patches: { table: T, effective: (l) => l.effective ?? 0 },
    attachments: [listsAttachment<Extra>("creature")],
    canDelete: true,
    spawns: "creature",
    newHover: "Make a creature step by step",
    tabs: [
      {
        name: "General",
        sections: [
          general,
          {
            title: "Display",
            table: T,
            before: (c) => <Displays c={c} st={st} />,
            fields: [
              {
                kind: "custom",
                label: "Rides",
                help: "A mount it sits on (a creature display: a horse, a wolf, a kodo …). 0 = it's on foot.",
                draw: (c) => {
                  const m = int(c.row, "mount_display_id");
                  return (
                    <span className="row">
                      <IdBox value={m} lookup={st.displays.lookup} onChange={(v) => c.setRow((r) => setInt(r, "mount_display_id", v))} />
                      {m > 0 && <EditMark hover="Open it in the display editor" onClick={() => openDisplay(c, m, "mount_display_id")} />}
                    </span>
                  );
                },
              },
            ],
            find: ["Displays"],
          },
          {
            title: "Translations",
            help: "Its name and subname in the other clients' languages: pick a language, then type. Empty = the English text.",
            before: (c) => (
              <Translations
                c={c}
                table={LOCALES}
                fields={[
                  ["name", "Name", "Its name in the picked language. Empty = the English name."],
                  ["subname", "Subname", "Its subname in the picked language. Empty = the English one."],
                ]}
              />
            ),
            find: ["Translations"],
          },
        ],
      },
      {
        name: "Combat",
        sections: [
          {
            title: "Combat",
            table: T,
            fields: [
              { kind: "decimal", col: "health_multiplier", label: "Health ×", help: "Its health is its class's base health at its level times this (1 = the usual)." },
              {
                kind: "custom",
                label: "Damage ×",
                help: "Its melee damage is its class's base damage at its level times this (1 = the usual). Variance spreads its hits: each hit lands between average × (1 − variance) and average × (1 + variance).",
                draw: (c) => (
                  <span className="row">
                    <NumberBox decimal width={70} value={float(c.row, "damage_multiplier")} onChange={(v) => c.setRow((r) => setFloat(r, "damage_multiplier", v))} />
                    variance
                    <NumberBox decimal width={70} value={float(c.row, "damage_variance")} onChange={(v) => c.setRow((r) => setFloat(r, "damage_variance", v))} />
                  </span>
                ),
              },
              { kind: "decimal", col: "armor_multiplier", label: "Armor ×", help: "Its armor is its class's base armor at its level times this (1 = the usual). Armor lowers the physical damage it takes." },
              { kind: "decimal", col: "mana_multiplier", label: "Mana ×", help: "Its mana is its class's base mana at its level times this. Only Paladins and Mages have mana." },
              { kind: "choice", col: "damage_school", label: "Damage school", help: "The kind of damage its melee hits do: physical (lowered by armor) or a magic school (lowered by that resistance).", options: opts(SCHOOLS) },
              {
                kind: "custom",
                label: "Attack speed",
                help: "Milliseconds between its melee swings, and between its ranged shots (2000 = 2 s). Its damage per hit doesn't change with it.",
                draw: (c) => (
                  <span className="row">
                    <NumberBox width={80} value={int(c.row, "base_attack_time")} min={0} max={4294967295} onChange={(v) => c.setRow((r) => setInt(r, "base_attack_time", v))} />
                    ms, ranged
                    <NumberBox width={80} value={int(c.row, "ranged_attack_time")} min={0} max={4294967295} onChange={(v) => c.setRow((r) => setInt(r, "ranged_attack_time", v))} />
                    ms
                  </span>
                ),
              },
              {
                kind: "decimal",
                col: "xp_multiplier",
                rare: true,
                label: "Experience ×",
                help: "Kill XP is worked out by the server at each kill (VMaNGOS Formulas.h): player level × 5 + 45, plus 5% per level the creature is above the player (up to +20%), less as it turns grey; ×2 for an elite, ×2.5 for an elite in a 5-man dungeon; then × this multiplier and the server's XP rate. 0 = no XP. The number after the box is what a player of its own level gets.",
                note: (c) => {
                  const [lo, hi] = [Math.max(1, int(c.row, "level_min")), Math.max(1, int(c.row, "level_max"))];
                  const [rank, mult] = [int(c.row, "rank"), float(c.row, "xp_multiplier")];
                  let t = hi > lo ? `= ${killXp(lo, rank, mult, false)}–${killXp(hi, rank, mult, false)} XP to a player of its level` : `= ${killXp(lo, rank, mult, false)} XP to a player of its level`;
                  if (isElite(rank)) t += ` (${killXp(lo, rank, mult, true)} in a 5-man dungeon)`;
                  return <span className="weak">{t}</span>;
                },
              },
              {
                kind: "custom",
                rare: true,
                label: "Resistances",
                help: "Its resistance to each magic school: less damage taken from that school, and its spells resisted more often.",
                draw: (c) => (
                  <span className="row wrap">
                    {(["holy", "fire", "nature", "frost", "shadow", "arcane"] as const).map((s) => (
                      <span className="row nowrap" key={s}>
                        {s}
                        <NumberBox width={55} value={int(c.row, `${s}_res`)} min={-32768} max={32767} onChange={(v) => c.setRow((r) => setInt(r, `${s}_res`, v))} />
                      </span>
                    ))}
                  </span>
                ),
              },
              {
                kind: "custom",
                rare: true,
                label: "Immune to schools",
                help: "Schools of magic that can't hurt or affect it at all.",
                draw: (c) => <Tags value={int(c.row, "school_immune_mask")} bits={SCHOOL_BITS} onChange={(v) => c.setRow((r) => setInt(r, "school_immune_mask", v))} />,
              },
              {
                kind: "custom",
                rare: true,
                label: "Immune to",
                help: "Effects that never work on it: stuns, fear, roots, slows, silences, polymorph and so on. Bosses are usually immune to most.",
                draw: (c) => <Tags value={int(c.row, "mechanic_immune_mask")} bits={MECHANIC_BITS} onChange={(v) => c.setRow((r) => setInt(r, "mechanic_immune_mask", v))} />,
              },
              { kind: "int", col: "pet_spell_list_id", rare: true, label: "Pet spell list", help: "When it's a player's pet (tamed, summoned or charmed): the spells on its pet bar (a CreatureSpellData.dbc id). 0 = none." },
              { kind: "id", col: "spawn_spell_id", rare: true, label: "Casts on spawn", help: "A spell it casts on itself as it spawns (a visual, a shield, a stealth). 0 = none.", lookup: st.dbc.spells },
              { kind: "id", col: "totem_spell_id", rare: true, label: "Totem spell", help: "For a totem: the spell the totem casts when placed. 0 = none.", lookup: st.dbc.spells },
              { kind: "text", col: "auras", rare: true, label: "Auras", help: "Spells it always has on it (an aura of light, a permanent buff), as spell ids separated by spaces. Empty = none." },
            ],
            after: (c) => {
              const r = row(c);
              if (!r) return null;
              return (
                <>
                  <WeaponsBox h={host(c, st)} row={r} setColumn={(id) => setRow(c, (x) => setInt(x, "equipment_id", id))} />
                  <SpellListBox h={host(c, st)} row={r} setColumn={(id) => setRow(c, (x) => setInt(x, "spell_list_id", id))} spells={st.dbc.spells} />
                </>
              );
            },
            find: ["Weapons", "Spell list"],
          },
        ],
      },
      {
        name: "Drops",
        sections: [
          {
            title: "Drops",
            table: T,
            before: (c) => {
              const r = row(c);
              if (!r) return null;
              const h = host(c, st);
              return DROPS.map(([kind, col, title, help]) => (
                <LootBox key={kind} h={kind === "loot" ? h : { ...h, rank: undefined }} kind={kind} column={col} title={title} help={help} row={r} setColumn={(id) => setRow(c, (x) => setInt(x, col, id))} />
              ));
            },
            fields: [
              {
                kind: "custom",
                label: "Money",
                help: "Money its corpse drops, picked at random between the two amounts. 0 = none.",
                draw: (c) => {
                  const max = (k: string) => c.loaded.record.limits[`${T}.${k}`]?.[1];
                  return (
                    <span className="row wrap">
                      <MoneyBox value={int(c.row, "gold_min")} max={max("gold_min")} onChange={(v) => c.setRow((r) => setInt(r, "gold_min", v))} />
                      to
                      <MoneyBox value={int(c.row, "gold_max")} max={max("gold_max")} onChange={(v) => c.setRow((r) => setInt(r, "gold_max", v))} />
                    </span>
                  );
                },
              },
            ],
            after: (c) => <Reputation c={c} st={st} />,
            find: DROPS.map((d) => d[2]).concat(["Reputation on kill"]),
          },
        ],
      },
      {
        name: "Interactions",
        sections: [
          {
            title: "Interactions",
            before: (c) => {
              const r = row(c);
              if (!r) return null;
              const h = host(c, st);
              const names = { spells: st.dbc.spells, skills: st.dbc.skills };
              return (
                <>
                  <NpcFlags c={c} />
                  <TradeBox h={h} t={SELLS} row={r} setRow={(fn) => setRow(c, fn)} names={names} />
                  <TradeBox h={h} t={TEACHES} row={r} setRow={(fn) => setRow(c, fn)} names={names} top={<Trains c={c} st={st} />} />
                </>
              );
            },
            find: ["NPC flags", "Sells", "Teaches", "Trains", "Trains class", "Trains race", "Needs spell"],
          },
          {
            title: "Gossip",
            when: (c) => {
              const r = row(c);
              return !!r && ((int(r, "npc_flags") & 0x1) !== 0 || int(r, "gossip_menu_id") !== 0);
            },
            before: (c) => {
              const r = row(c);
              return r ? <GossipBox h={host(c, st)} column="gossip_menu_id" row={r} setColumn={(id) => setRow(c, (x) => setInt(x, "gossip_menu_id", id))} /> : null;
            },
            find: ["Gossip"],
          },
          {
            title: "Quests",
            help: "Who starts and ends a quest is changed in the quest editor.",
            before: (c) => <Quests c={c} st={st} />,
            find: ["Starts quests", "Ends quests"],
          },
        ],
      },
      {
        name: "Behaviour",
        sections: [
          {
            title: "Behaviour",
            table: T,
            fields: [
              { kind: "choice", col: "movement_type", label: "Spawns", help: "How new spawns of it move: stand still, wander about their spawn point, or follow their waypoints. Each spawn keeps its own setting once placed.", options: opts(MOVEMENT) },
              {
                kind: "custom",
                label: "Speed",
                help: "How fast it walks and runs, as multipliers (1 = the usual walking or running speed).",
                draw: (c) => (
                  <span className="row">
                    walk
                    <NumberBox decimal width={70} value={float(c.row, "speed_walk")} onChange={(v) => c.setRow((r) => setFloat(r, "speed_walk", v))} />
                    run
                    <NumberBox decimal width={70} value={float(c.row, "speed_run")} onChange={(v) => c.setRow((r) => setFloat(r, "speed_run", v))} />
                  </span>
                ),
              },
              {
                kind: "custom",
                label: "Lives on",
                help: "Where it can go: on the ground, in water, in the air. A creature can't chase players anywhere else; it gives up and goes back instead.",
                draw: (c) => <Tags value={int(c.row, "inhabit_type")} bits={INHABIT} onChange={(v) => c.setRow((r) => setInt(r, "inhabit_type", v))} />,
              },
              { kind: "decimal", col: "detection_range", label: "Aggro range", help: "How close a hostile player must come before it attacks (in yards). 0 = it never starts a fight.", note: () => <span>yd</span> },
              {
                kind: "custom",
                label: "AI",
                help: "What drives it in combat. Default: the server picks (most creatures melee and cast their spell list). EventAI: runs its AI events. GuardAI: city guards. NullAI: does nothing. TotemAI: totems. BasicAI: plain melee.",
                draw: (c) => {
                  const now = text(c.row, "ai_name");
                  const known = AIS.findIndex(([n]) => n === now);
                  const options: Option[] = AIS.map(([, label], i) => ({ value: i, label }));
                  if (known < 0) options.push({ value: AIS.length, label: now });
                  return <Choice value={known < 0 ? AIS.length : known} options={options} onChange={(i) => i < AIS.length && c.setRow((r) => setText(r, "ai_name", AIS[i][0]))} />;
                },
              },
              { kind: "decimal", col: "call_for_help_range", rare: true, label: "Calls for help", help: "When it's attacked, friends of its faction within this many yards join in. 0 = it never calls.", note: () => <span>yd</span> },
              { kind: "decimal", col: "leash_range", rare: true, label: "Leash range", help: "How far it chases from where it started fighting before giving up and running home (in yards). 0 = the server's default.", note: () => <span>yd</span> },
              { kind: "text", col: "script_name", rare: true, label: "Script", help: "The name of a C++ script compiled into the server (VMaNGOS' scripts) that takes it over. Empty = none." },
            ],
            after: (c) => {
              const r = row(c);
              return r ? <AiEventsBox h={host(c, st)} ai={text(r, "ai_name")} useEventAi={() => setRow(c, (x) => setText(x, "ai_name", "EventAI"))} spells={st.dbc.spells} /> : null;
            },
            find: ["AI events"],
          },
        ],
      },
      {
        name: "Advanced",
        advanced: [
          { table: T, title: "Every column", fixed: ["entry", "patch"], money: ["gold_min", "gold_max"] },
        ],
      },
    ],

    parse: (raw): Loaded<Extra> => ({ ...raw, record: fromWire(raw.record) }),
    name: (c) => text(row(c) ?? {}, "name"),
    subname: (c) => text(row(c) ?? {}, "subname").trim(),
    preview: {
      help: PREVIEW_HELP,
      inline: true,
      look: (c) => {
        const { ids, at } = looks(c);
        return ids[at] ?? 0;
      },
    },
    summary: (c) => {
      const r = row(c);
      if (!r) return [];
      const level = `Level ${levels(int(r, "level_min"), int(r, "level_max"))}`;
      const t = int(r, "type");
      const kind = t === 0 || t === 10 ? "" : ` ${(TYPES.find((x) => x[0] === t)?.[1] ?? "").toLowerCase()}`;
      return [{ text: `${level}${kind}`, tab: "General" }];
    },
    blocker: (c) => {
      const r = row(c);
      if (!r) return null;
      if (text(r, "name").trim() === "") return "It needs a name";
      if (classProblem(int(r, "unit_class"))) return "It needs a class (General › Class): the server won't start without one";
      if ([1, 2, 3, 4].every((k) => int(r, `display_id${k}`) === 0)) return "It needs a look (a display under General › Displays)";
      if ([1, 2, 3, 4].some((k) => int(r, `display_id${k}`) === 0 && int(r, `display_probability${k}`) !== 0)) return "Pick the display in the empty row under Displays";
      return null;
    },
    onChange: (before, after) => follow(before, after),
    label: (c) => `Edit creature ${text(row(c) ?? {}, "name")} (${c.loaded.id})`,
    wizard: (p) => <NewCreature {...p} st={st} />,
  };
}

/** Rules that follow an edit, on the template rows it changed: the top level never under
 *  the bottom one, nor the most money under the least; the display chances' total (the
 *  server picks by chance / total) follows the chances. */
function follow(before: RecordData, after: RecordData) {
  const was = rows(before, T);
  rowsMut(after, T).forEach((r, i) => {
    const b = was[i];
    if (b && JSON.stringify(b) === JSON.stringify(r)) return;
    if (int(r, "level_max") < int(r, "level_min")) setInt(r, "level_max", int(r, "level_min"));
    if (int(r, "gold_max") < int(r, "gold_min")) setInt(r, "gold_max", int(r, "gold_min"));
    const total = [1, 2, 3, 4].filter((k) => int(r, `display_id${k}`) !== 0).reduce((s, k) => s + int(r, `display_probability${k}`), 0);
    if (int(r, "display_total_probability") !== total) setInt(r, "display_total_probability", total);
  });
}

// ── ✚ New creature ──────────────────────────────────────────────────────────────────────

/** A new creature: name, subname, level, faction, display, weapons, rank, type, class, NPC
 *  flags; starts from the open creature, else from the creature selected in the world. */
function NewCreature(p: WizardProps & { st: State }) {
  const { st } = p;
  const from = p.open as Loaded<Extra> | null;
  const src = from ? rows(from.record, T)[from.effective ?? 0] : undefined;
  const picked = p.app.selection?.kind === "creature" ? p.app.selection : null;
  const [v, setV] = useState(() => ({
    name: "",
    subname: "",
    level_min: src ? int(src, "level_min") : 1,
    level_max: src ? int(src, "level_max") : 1,
    faction: src ? int(src, "faction") : 7,
    display: src ? int(src, "display_id1") : (picked?.display ?? 0),
    equipment: src ? int(src, "equipment_id") : 0,
    rank: src ? int(src, "rank") : 0,
    type: src ? int(src, "type") : 7,
    class: src && !classProblem(int(src, "unit_class")) ? int(src, "unit_class") : 1,
    npc_flags: src ? int(src, "npc_flags") : 0,
  }));
  const [id, setId] = useState<number | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [adding, setAdding] = useState(false);
  useEffect(() => {
    void call<number>("creature.next_id").then(setId, () => {});
  }, []);
  const set = (k: keyof typeof v, x: number | string) => setV((o) => ({ ...o, [k]: x }));
  const blocker = v.name.trim() === "" ? "Give it a name" : v.display === 0 ? "Pick its display" : id === null ? "Waiting for a free id…" : null;
  const create = async () => {
    setError(null);
    setAdding(true);
    try {
      p.onDone(await call<number>("creature.add", { ...v, level_max: Math.max(v.level_max, v.level_min) }));
    } catch (e) {
      setError((e as Error).message);
      setAdding(false);
    }
  };
  const started = src ? `Started from ${text(src, "name")} (${p.openId})` : picked ? `Display from ${picked.name}, selected in the world` : null;
  const [word, color] = st.factions.reaction.get(v.faction) ?? ["Friendly", undefined];
  return (
    <Modal title="New creature" width={680} onClose={p.onClose}>
      <div className="hline" />
      {started && <div className="weak pad">{started}: change anything below.</div>}
      <div className="grid">
        <FieldRow name="Name" help="Shown over its head and on the target frame.">
          <TextBox value={v.name} onChange={(x) => set("name", x)} />
        </FieldRow>
        <FieldRow name="Subname" help="The line in angle brackets under its name (<Weapon Merchant>). Empty = none.">
          <TextBox value={v.subname} onChange={(x) => set("subname", x)} />
        </FieldRow>
        <FieldRow name="Level" help="Each spawn gets a level picked at random in this range.">
          <span className="row">
            <NumberBox width={60} value={v.level_min} min={1} max={255} onChange={(x) => set("level_min", x)} />
            to
            <NumberBox width={60} value={Math.max(v.level_max, v.level_min)} min={1} max={255} onChange={(x) => set("level_max", x)} />
          </span>
        </FieldRow>
        <FieldRow name="Faction" help="Whom it's friendly, neutral or hostile to (a faction template).">
          <span className="row">
            <IdBox value={v.faction} lookup={st.factions.lookup} onChange={(x) => set("faction", x)} />
            <span style={{ color }}>{`• ${word}`}</span>
          </span>
        </FieldRow>
        <FieldRow name="Display" help="How it looks: a CreatureDisplayInfo.dbc id (more can be added in the editor).">
          <IdBox value={v.display} lookup={st.displays.lookup} onChange={(x) => set("display", x)} />
        </FieldRow>
        <FieldRow name="Weapons" help="The weapon set it holds (creature_equip_template id), shared with the creature it started from. 0 = empty-handed; the editor's Weapons box gives it its own.">
          <span className="row">
            <NumberBox value={v.equipment} min={0} max={16777215} onChange={(x) => set("equipment", x)} />
            {v.equipment === 0 && <span className="weak">none</span>}
          </span>
        </FieldRow>
        <FieldRow name="Rank" help="Normal, Elite, Rare elite, Boss or Rare.">
          <Choice value={v.rank} options={opts(RANKS)} onChange={(x) => set("rank", x)} />
        </FieldRow>
        <FieldRow name="Creature type" help="Beast, Humanoid, Undead and so on (spells and skinning check it).">
          <Choice value={v.type} options={opts(TYPES)} onChange={(x) => set("type", x)} />
        </FieldRow>
        <FieldRow name="Class" help={CLASS_HELP}>
          <Choice value={v.class} options={opts(CLASSES)} onChange={(x) => set("class", x)} />
        </FieldRow>
        <FieldRow name="NPC flags" help="What players can do with it: talk, quests, vend, train, fly and so on.">
          <Tags value={v.npc_flags} bits={NPC_FLAGS.map(([b, n]) => [b, n])} onChange={(x) => set("npc_flags", x)} />
        </FieldRow>
        <FieldRow name="Id" help="Its entry: the next free one, taken again when it's created.">
          <NextFreeId id={id} />
        </FieldRow>
      </div>
      <div className="hline" />
      <div className="row">
        <button title="Close without adding anything" onClick={p.onClose}>
          Cancel
        </button>
        {error && <span className="red">{error}</span>}
        <span className="grow" />
        {blocker && <span className="weak">{blocker}</span>}
        <button disabled={!!blocker || adding || !p.app.sandbox} title={adding ? "Adding…" : (blocker ?? "Add it to the sandbox as one history entry")} onClick={() => void create()}>
          ✚ Create creature
        </button>
      </div>
    </Modal>
  );
}

// ── The window ──────────────────────────────────────────────────────────────────────────

export const CreatureEditor = defineEditor<Extra, Catalog, Names, State>({
  window: "creatures",
  key: "creature",
  names,
  items: (n) => n.list,
  useState() {
    const dbc = useDbcNames();
    const quests = useQuestNames();
    const items = useItemNames();
    const factions = useFactionNames();
    const displays = useCreatureDisplayNames();
    const listNames = useListNames();
    return useMemo(() => ({ dbc, quests, items, factions, displays, listNames }), [dbc, quests, items, factions, displays, listNames]);
  },
  spec,
});
