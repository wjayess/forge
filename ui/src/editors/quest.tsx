// Quests (the bar): a quest (its quest_template patch rows, who starts and ends it, the area
// triggers it asks for, the game events it belongs to, its translations), with the items that
// start it edited beside it. forge's side is src/web/quest.rs.
//
// Rewards copy Blizzard's process (data/questRewards.ts): the designer picks the quest's
// Importance and the XP and level-60 money follow Blizzard's tables; money is a multiple of
// the level's usual amount.

import { ReactNode, useEffect, useMemo, useRef, useState } from "react";
import { call, NEEDS_SANDBOX, useTopic, type AppState } from "../bridge";
import { float, fromWire, int, newRow, RecordData, Row, rows, rowsMut, setFloat, setInt, text } from "../data/record";
import { DbcNames, useCreatureNames, useDbcNames, useItemNames } from "../data/names";
import * as R from "../data/questRewards";
import { defineEditor } from "../editor/define";
import { markSlot, Slots, SlotsBox, slotMarked } from "../editor/slots";
import { keepOrder } from "../editor/order";
import { GoTo } from "../editor/spawns";
import { ALLIANCE, HORDE } from "../data/classes";
import type { Attachment, Ctx, EditorSpec, Loaded, RowCtx, WizardProps } from "../editor/spec";
import { Translations } from "../editor/translations";
import { Need, WhoBox } from "../editor/who";
import { EditMark, Help, Warn } from "../kit/basics";
import { Choice, IdBox, Lookup, MoneyBox, moneyText, NextFreeId, NumberBox, Option, Tags, TextArea, TextBox } from "../kit/boxes";
import { Col, FieldRow, Label, ListBox, ListItem } from "../kit/layout";
import { Modal, openWindow } from "../kit/windows";

const T = "quest_template";
const LOCALES = "locales_quest";
const TRIGGERS = "areatrigger_involvedrelation";
const EVENTS = "game_event_quest";

// ── What forge sends ────────────────────────────────────────────────────────────────────

/** entry, title, level, min level, zone (negative = category), next in chain */
type Summary = [number, string, number, number, number, number];
type Catalog = { quests: Summary[]; objects: [number, string, number][]; questgivers: number[]; rewards: R.RewardTables };
/** item, from an object (else a creature), source entry, chance %, quest only */
type Drop = [number, boolean, number, number, boolean];
type Extra = {
  patch: number;
  effective: number | null;
  item_starters: number[];
  /** quest_start_scripts / quest_end_scripts steps: [delay ms, command, comment]. */
  scripts: Record<string, [string, string, string][]>;
  drops: Drop[];
};
type C = Ctx<Extra>;
type RC = RowCtx<Extra>;

// ── What its numbers mean (VMaNGOS) ─────────────────────────────────────────────────────

const QUEST_FLAGS: [number, string][] = [
  [0x1, "Stay alive"], [0x2, "Party accept"], [0x4, "Exploration"], [0x8, "Sharable"], [0x20, "Epic"],
  [0x40, "Raid"], [0x100, "Deliver more"], [0x200, "Hidden rewards"], [0x400, "Auto-rewarded"],
];
const SPECIAL_FLAGS: [number, string][] = [[0x1, "Repeatable"], [0x2, "Explore or event"]];
const METHODS: [number, string][] = [[0, "Autocomplete (no objectives)"], [1, "Disabled"], [2, "Normal"]];
/** `GAMEOBJECT_TYPE_QUESTGIVER`: the only object type the server takes as a quest giver. */
const QUESTGIVER_OBJECT = 2;
/** locales_quest columns (without `_locN`), their names, and whether they're long. */
const LOCALE_TEXTS: [string, string, string, boolean?][] = [
  ["Title", "Title", "The title in the picked language. Empty = the English one."],
  ["Details", "Description", "The description in the picked language. Empty = the English one.", true],
  ["Objectives", "Objectives", "The quest log's objectives in the picked language. Empty = the English ones.", true],
  ["RequestItemsText", "Progress", "The progress text in the picked language. Empty = the English one.", true],
  ["OfferRewardText", "Completion", "The completion text in the picked language. Empty = the English one.", true],
  ["EndText", "End text", "The end text in the picked language. Empty = the English one."],
  ...[1, 2, 3, 4].map((i): [string, string, string] => [`ObjectiveText${i}`, `Objective ${i}`, `Objective line ${i} in the picked language. Empty = the English one.`]),
];

const opts = (list: [number, string][]): Option[] => list.map(([value, label]) => ({ value, label }));
const NO_TABLES: R.RewardTables = { xp: [], max_money: [], usual_money: [], shapes: [] };

// ── Names ───────────────────────────────────────────────────────────────────────────────

function names(cat: Catalog | undefined) {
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
    quests: new Lookup(all.map(([id, t]) => [id, t])),
    objects: new Lookup(objects.map(([id, n]) => [id, n])),
    /** Quest-giver objects: the only ones that can start or end a quest. */
    givers: new Lookup(objects.filter(([, , t]) => t === QUESTGIVER_OBJECT).map(([id, n]) => [id, n])),
    questgivers: new Set(cat?.questgivers ?? []),
    /** Quests another quest's Next in chain points at. */
    ledTo: new Set(all.map((q) => q[5]).filter((n) => n > 0)),
    rewards: cat?.rewards ?? NO_TABLES,
  };
}
type Names = ReturnType<typeof names>;

type State = { dbc: DbcNames; creatures: Lookup; items: Lookup };
type All = { n: Names; st: State };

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
const range = (c: C, col: string): [number, number] => c.loaded.record.limits[`${T}.${col}`] ?? [-2147483648, 2147483647];

/** A number box on the edited quest row. */
function Num(p: { c: C; col: string; width?: number }) {
  const r = row(p.c);
  if (!r) return null;
  const [lo, hi] = range(p.c, p.col);
  return <NumberBox width={p.width} value={int(r, p.col)} min={lo} max={hi} onChange={(v) => setRow(p.c, (x) => setInt(x, p.col, v))} />;
}

/** An id box on the edited quest row (`negative`: the column holds it negated). */
function Id(p: { c: C; col: string; lookup: Lookup; negative?: boolean }) {
  const r = row(p.c);
  if (!r) return null;
  const v = int(r, p.col);
  const sign = p.negative || v < 0 ? -1 : 1;
  return <IdBox value={Math.abs(v)} lookup={p.lookup} onChange={(x) => setRow(p.c, (r) => setInt(r, p.col, sign * x))} />;
}

const openCreature = (c: C, id: number) => c.leaveTo(() => void openWindow("creatures", { id }));
const openObject = (c: C, id: number) => c.leaveTo(() => void openWindow("gameobjects", { id }));
const openItem = (c: C, id: number) => c.leaveTo(() => void openWindow("items", { id }));

function ItemMark({ c, id, st }: { c: C; id: number; st: State }) {
  if (id <= 0) return null;
  return <EditMark hover={`Open ${st.items.name(id) ?? "it"} in the item editor`} onClick={() => openItem(c, id)} />;
}

function NpcMarks({ c, id, st, object, n }: { c: C; id: number; st: State; object: boolean; n: Names }) {
  if (id <= 0) return null;
  const name = (object ? n.objects : st.creatures).name(id) ?? "it";
  return (
    <>
      <GoTo kind={object ? "gameobject" : "creature"} entry={id} leaveTo={c.leaveTo} />
      <EditMark
        hover={`Open ${name} in the ${object ? "gameobject" : "creature"} editor`}
        onClick={() => (object ? openObject(c, id) : openCreature(c, id))}
      />
    </>
  );
}

/** A quest id with ✏ (this editor, with ⏴ Back). `col` may hold it negated. */
function QuestLink({ c, col, n }: { c: C; col: string; n: Names }) {
  const r = row(c);
  if (!r) return null;
  const id = Math.abs(int(r, col));
  return (
    <>
      <Id c={c} col={col} lookup={n.quests} />
      {id > 0 && <EditMark hover={`Open ${n.quests.name(id) ?? "that quest"}`} onClick={() => c.open(id)} />}
    </>
  );
}

// ── General ─────────────────────────────────────────────────────────────────────────────

/** Importance: the step Blizzard's designers picked, which sets the XP and the level-60 money. */
function Importance({ c, n }: { c: C; n: Names }) {
  const r = row(c);
  if (!r) return null;
  const t = n.rewards;
  const [level, xp] = [int(r, "QuestLevel"), int(r, "RewXP")];
  if (R.xp(t, level, 1) === null)
    return (
      <span className="row">
        {`${xp} XP`}
        <span className="weak">{`(no Blizzard table for level ${level}: set it in Advanced)`}</span>
      </span>
    );
  const now = R.stepOf(t, level, xp);
  const l = R.like(t, R.shapeOf(r, rows(c.rec, TRIGGERS).length > 0, n.ledTo.has(c.loaded.id)));
  const options: Option[] = R.STEPS.map(([, hover], s) => ({ value: s, label: `${R.stepName(s)} · ${R.xp(t, level, s) ?? 0} XP`, hover }));
  if (now === null) options.push({ value: -1, label: `Unusual: ${xp} XP`, color: "var(--amber)", off: "Kept until another is picked" });
  return (
    <span title={`Blizzard's ${l.what}: ${R.top(l)}`}>
      <Choice
        value={now ?? -1}
        options={options}
        onChange={(s) =>
          setRow(c, (x) => {
            const [v, m] = [R.xp(t, level, s), R.maxLevelMoney(t, level, s)];
            if (v === null || m === null) return;
            setInt(x, "RewXP", v);
            setInt(x, "RewMoneyMaxLevel", m);
          })
        }
      />
    </span>
  );
}

function Zone({ c, st }: { c: C; st: State }) {
  const r = row(c);
  if (!r) return null;
  const z = int(r, "ZoneOrSort");
  return (
    <span className="row">
      <Choice width={110} value={z < 0 ? 1 : 0} options={opts([[0, "Zone"], [1, "Category"]])} onChange={(k) => (k === 1) !== z < 0 && setRow(c, (x) => setInt(x, "ZoneOrSort", -z))} />
      <Id c={c} col="ZoneOrSort" lookup={z < 0 ? st.dbc.questSorts : st.dbc.zones} negative={z < 0} />
    </span>
  );
}

// ── Start & end ─────────────────────────────────────────────────────────────────────────

/** The items that start it, as edited (beside the record, saved with it). */
const starters = (c: C): number[] => c.side.starters ?? c.loaded.item_starters;
const STARTERS: Attachment<Extra> = {
  key: "starters",
  dirty: (s, c) => s !== undefined && JSON.stringify(s) !== JSON.stringify(c.loaded.item_starters),
  blocker: (s) => ((s ?? []) as number[]).includes(0) ? "A starter has nothing picked" : null,
  args: (s, c) => ({ starters: s ?? c.loaded.item_starters }),
};

type Who = 0 | 1 | 2;
const WHO_NAMES: [number, string][] = [[0, "NPC"], [1, "Object"], [2, "Item"]];
const whoTable = (w: Who, start: boolean) => (w === 2 ? null : `${w === 0 ? "creature" : "gameobject"}_${start ? "questrelation" : "involvedrelation"}`);

/** "Started by" / "Ended by": a row per NPC, object or (to start it) item; any of them will do. */
function WhoList({ c, all, start }: { c: C; all: All; start: boolean }) {
  const { n, st } = all;
  const kinds: Who[] = start ? [0, 1, 2] : [0, 1];
  type Line = { w: Who; i: number; id: number };
  const made: Line[] = [];
  for (const w of kinds) {
    const t = whoTable(w, start);
    if (t) rows(c.rec, t).forEach((r, i) => made.push({ w, i, id: int(r, "id") }));
    else starters(c).forEach((id, i) => made.push({ w, i, id }));
  }
  // The rows come from three places (NPCs, objects, items): a row whose kind changes stays
  // where it is shown, a new one goes to the end.
  const keyOf = (l: { w: Who; i: number }) => `${l.w}:${l.i}`;
  const order = keepOrder(c, start ? "start" : "end", made, keyOf);
  const lines = order.lines;
  const count = (w: Who) => made.filter((l) => l.w === w).length;
  /** Where a line's key goes once `gone` are taken out (each kind's rows close up). */
  const after = (gone: Line[]) => (k: string) => {
    const [w, i] = k.split(":").map(Number);
    if (gone.some((g) => g.w === w && g.i === i)) return null;
    return `${w}:${i - gone.filter((g) => g.w === w && g.i < i).length}`;
  };
  const add = (w: Who, id: number, keep = true) => {
    if (keep) order.move((k) => k, [keyOf({ w, i: count(w) })]);
    const t = whoTable(w, start);
    if (t)
      c.change((d) => {
        const fresh = newRow(d, t, { id, quest: c.loaded.id });
        if (fresh) rowsMut(d, t).push(fresh);
      });
    else c.setSide("starters", (o: number[] | undefined) => [...(o ?? c.loaded.item_starters), id]);
  };
  /** Takes lines off, highest first (each table's rows are in line order). */
  const remove = (picked: number[], keep = true) => {
    const gone = picked.map((k) => lines[k]);
    if (keep) order.move(after(gone));
    c.change((d) => {
      // Highest row first, so the ones before it keep their numbers.
      for (const l of [...gone].sort((a, b) => b.i - a.i)) {
        const t = whoTable(l.w, start);
        if (t) rowsMut(d, t).splice(l.i, 1);
      }
    });
    const items = gone.filter((l) => l.w === 2).map((l) => l.i);
    if (items.length) c.setSide("starters", (o: number[] | undefined) => (o ?? c.loaded.item_starters).filter((_, i) => !items.includes(i)));
  };
  const setId = (l: (typeof lines)[number], id: number) => {
    const t = whoTable(l.w, start);
    if (t) c.change((d) => setInt(rowsMut(d, t)[l.i], "id", id));
    else c.setSide("starters", (o: number[] | undefined) => (o ?? c.loaded.item_starters).map((x, i) => (i === l.i ? id : x)));
  };
  const sel = c.app.selection;
  const picked: [Who, number, string] | null = sel ? [sel.kind === "creature" ? 0 : 1, sel.entry, sel.name] : null;
  const columns: Col[] = [
    { heading: "Kind", help: start ? "An NPC, an object or an item (one that starts it when looted or used)." : "An NPC or an object." },
    { heading: "Who", help: "Which one.", fill: true },
  ];
  return (
    <ListBox
      title={start ? "Started by" : "Ended by"}
      help={
        start
          ? "Who offers the quest: NPCs, objects (quest givers), or items that start it when looted. Any of them will do. NPCs need the Quest giver flag (creature editor › Interactions)."
          : "Who takes the quest back: NPCs or objects. Any of them will do."
      }
      header={lines.length > 1 ? <span className="weak">any of them</span> : undefined}
      columns={columns}
      rows={lines.map((l) => [
        <Choice
          key="k"
          width={90}
          value={l.w}
          options={opts(WHO_NAMES.filter(([w]) => kinds.includes(w as Who)))}
          onChange={(w) => {
            if (w === l.w) return;
            // A new kind is a new pick (an NPC's id isn't an object's), in the same place.
            const shift = after([l]);
            const to = keyOf({ w: w as Who, i: count(w as Who) });
            order.move((k) => (k === keyOf(l) ? to : shift(k)));
            remove([lines.indexOf(l)], false);
            add(w as Who, 0, false);
          }}
        />,
        <span className="row nowrap" key="w">
          <IdBox value={l.id} lookup={l.w === 0 ? st.creatures : l.w === 1 ? n.objects : st.items} onChange={(v) => setId(l, v)} />
          {l.w === 2 ? <ItemMark c={c} id={l.id} st={st} /> : <NpcMarks c={c} id={l.id} st={st} object={l.w === 1} n={n} />}
        </span>,
      ])}
      empty={start ? "No one: nobody can take it" : "No one: it can't be turned in"}
      addMenu={(close) => (
        <div className="menu-list">
          {kinds.map((w) => (
            <div
              key={w}
              className="menu-item"
              onClick={() => {
                add(w, 0);
                close();
              }}
            >
              {WHO_NAMES[w][1]}
            </div>
          ))}
          {picked && (
            <div
              className="menu-item"
              onClick={() => {
                add(picked[0], picked[1]);
                close();
              }}
            >
              {`The selected ${picked[0] === 0 ? "NPC" : "object"}: ${picked[2]}`}
            </div>
          )}
        </div>
      )}
      onRemove={remove}
    />
  );
}

/** Whether taking the quest destroys the starting item: VMaNGOS (`Player::AddQuest`) does
 *  unless the quest asks for it (Collect) or gives it at the start. */
const takesStarter = (r: Row, item: number) => ![1, 2, 3, 4].some((i) => int(r, `ReqItemId${i}`) === item) && int(r, "SrcItemId") !== item;

/** An amber line per item that starts it and that the server takes from the bag. */
function KeptStarters({ c, st }: { c: C; st: State }) {
  const r = row(c);
  if (!r) return null;
  return (
    <>
      {starters(c)
        .filter((item) => item > 0 && takesStarter(r, item))
        .map((item) => {
          const free = [1, 2, 3, 4].find((i) => int(r, `ReqItemId${i}`) === 0);
          return (
            <Warn key={item}>
              <span className="row wrap">
                {`The server takes ${st.items.name(item) ?? "the item"} from the bag when the quest starts.`}
                <button
                  className="small"
                  disabled={free === undefined}
                  title={free === undefined ? "Collect is full (4 items)" : "Ask for it under Objectives › Collect, so it stays in the bag"}
                  onClick={() =>
                    free !== undefined &&
                    setRow(c, (x) => {
                      setInt(x, `ReqItemId${free}`, item);
                      setInt(x, `ReqItemCount${free}`, 1);
                    })
                  }
                >
                  + Add it to Collect
                </button>
                <Help text="VMaNGOS deletes the item that started a quest unless the quest asks for it (Objectives › Collect) or gives it at the start (Requirements › Item given at start). Carry doesn't count. Collect keeps it in the bag; the ender takes it when the quest is turned in." />
              </span>
            </Warn>
          );
        })}
    </>
  );
}

// ── Requirements ────────────────────────────────────────────────────────────────────────

function WhoCanTake({ c, all }: { c: C; all: All }) {
  const rc = rowCtx(c);
  if (!rc) return null;
  const { n, st } = all;
  const r = rc.row;
  const prev = int(r, "PrevQuestId");
  const needs: Need[] = [
    {
      k: "skill",
      label: "Skill",
      cols: ["RequiredSkill", "RequiredSkillValue"],
      help: "A profession (or other skill) the player needs, and how high, to take it.",
      cell: () => (
        <>
          <Id c={c} col="RequiredSkill" lookup={st.dbc.skills} /> at <Num c={c} col="RequiredSkillValue" />
        </>
      ),
    },
    {
      k: "prev",
      label: "Previous quest",
      cols: ["PrevQuestId"],
      help: 'A quest the player needs first: "done" = turned in, "in progress" = in their log right now.',
      cell: () => (
        <>
          <Choice width={110} value={prev < 0 ? 1 : 0} options={opts([[0, "done"], [1, "in progress"]])} onChange={(k) => (k === 1) !== prev < 0 && setRow(c, (x) => setInt(x, "PrevQuestId", -prev))} />
          <QuestLink c={c} col="PrevQuestId" n={n} />
        </>
      ),
    },
    {
      k: "minrep",
      label: "Min reputation",
      cols: ["RequiredMinRepFaction", "RequiredMinRepValue"],
      help: "The player needs at least this reputation with the faction to take it (raw points: 3000 = Friendly, 9000 = Honored, 21000 = Revered, 42000 = Exalted).",
      cell: () => (
        <>
          <Id c={c} col="RequiredMinRepFaction" lookup={st.dbc.factions} /> at least <Num c={c} col="RequiredMinRepValue" />
        </>
      ),
    },
    {
      k: "maxrep",
      label: "Max reputation",
      cols: ["RequiredMaxRepFaction", "RequiredMaxRepValue"],
      help: "The player must be below this reputation with the faction to take it (raw points, as Min reputation).",
      cell: () => (
        <>
          <Id c={c} col="RequiredMaxRepFaction" lookup={st.dbc.factions} /> below <Num c={c} col="RequiredMaxRepValue" />
        </>
      ),
    },
    {
      k: "breadcrumb",
      label: "Breadcrumb for",
      cols: ["BreadcrumbForQuestId"],
      help: "This quest only leads to that one: it can't be taken once that quest is taken or done.",
      cell: () => <QuestLink c={c} col="BreadcrumbForQuestId" n={n} />,
    },
    {
      k: "exclusive",
      label: "Exclusive group",
      cols: ["ExclusiveGroup"],
      help: "Quests sharing a positive number: only one of them can be done. Sharing a negative number: all of them must be done before the next quest opens.",
      cell: () => <Num c={c} col="ExclusiveGroup" />,
    },
    { k: "condition", label: "Condition", cols: ["RequiredCondition"], help: "A conditions id the player must meet to take it.", cell: () => <Num c={c} col="RequiredCondition" /> },
  ];
  return (
    <WhoBox
      c={rc}
      title="Who can take it"
      help="What a player needs to be offered the quest. Each row is one need. A kind with no row isn't needed: no Class rows = every class can take it, no Race rows = every race, no Skill row = no skill needed, and so on. Level limits are on the General tab. + adds a need; - removes the picked ones."
      empty="Everyone"
      verb="take it"
      classCol="RequiredClasses"
      raceCol="RequiredRaces"
      none={0}
      columns={[
        { heading: "Need", help: "The kind of need: class and race rows each allow one more class or race." },
        { heading: "Is", help: "What the player needs.", fill: true },
      ]}
      needs={needs}
    />
  );
}

// ── Objectives ──────────────────────────────────────────────────────────────────────────

const KILL: Slots = {
  title: "Kill or use",
  help: 'Creatures to kill, or objects to use, and how many. "With spell": the kill or use counts only when done with that spell (a quest item\'s spell on the target, say).',
  n: 4,
  cols: ["ReqCreatureOrGOId", "ReqCreatureOrGOCount", "ReqSpellCast", "ObjectiveText"],
  used: 3,
  full: "A quest has at most 4 kill or use objectives",
  columns: [
    { heading: "Does", help: "Kill a creature, or use an object." },
    { heading: "What", help: "The creature or object.", fill: true },
    { heading: "Count", help: "How many." },
    { heading: "With spell", help: "Counts only when done with this spell; none = any way." },
  ],
};
const COLLECT: Slots = {
  title: "Collect",
  help: "Items to bring to the ender; they're taken when it's turned in.",
  n: 4,
  cols: ["ReqItemId", "ReqItemCount"],
  used: 2,
  full: "A quest has at most 4 items to collect",
  columns: [
    { heading: "Item", help: "The item.", fill: true },
    { heading: "Count", help: "How many." },
    { heading: "Drops from", help: "Where it drops now (read only; loot is edited with its creature or object)." },
  ],
};
const CARRY: Slots = {
  title: "Carry",
  help: "Items the player must have in their bags (often one given at the start); taken when it's turned in.",
  n: 4,
  cols: ["ReqSourceId", "ReqSourceCount"],
  used: 2,
  full: "A quest has at most 4 carried items",
  columns: [
    { heading: "Item", help: "The item.", fill: true },
    { heading: "Count", help: "How many." },
  ],
};

/** An item and its count, the cells of a slot. */
function itemCells(c: C, all: All, id: string, count: string): ReactNode[] {
  const r = row(c)!;
  const item = int(r, id);
  return [
    <span className="row nowrap" key="i">
      <IdBox value={item} lookup={all.st.items} onChange={(v) => setRow(c, (x) => setInt(x, id, v))} />
      <ItemMark c={c} id={item} st={all.st} />
    </span>,
    <Num key="n" c={c} col={count} width={70} />,
  ];
}

/** Where items drop, read once per history (the loaded quest's own items come with it). */
const dropCache = new Map<string, Drop[]>();
function useDrops(c: C, item: number): Drop[] | null {
  const app = useTopic<AppState>("app");
  const loadedItems = useMemo(() => {
    const r = rows(c.loaded.record, T)[c.loaded.effective ?? 0];
    return r ? [1, 2, 3, 4].map((i) => int(r, `ReqItemId${i}`)) : [];
  }, [c.loaded]);
  const own = loadedItems.includes(item);
  const key = `${app?.history ?? 0}/${item}`;
  const [, redraw] = useState(0);
  useEffect(() => {
    if (own || item <= 0 || dropCache.has(key)) return;
    let live = true;
    call<Drop[]>("quest.drops", { items: [item] }).then(
      (d) => {
        dropCache.set(key, d);
        if (live) redraw((x) => x + 1);
      },
      () => {
        // It couldn't be read: nothing to show, rather than "…" for good.
        dropCache.set(key, []);
        if (live) redraw((x) => x + 1);
      },
    );
    return () => {
      live = false;
    };
  }, [key, own]); // eslint-disable-line react-hooks/exhaustive-deps
  if (item <= 0) return [];
  return own ? c.loaded.drops.filter((d) => d[0] === item) : (dropCache.get(key) ?? null);
}

/** Past this many, an item's sources are counted instead of named. */
const DROPS_NAMED = 2;

/** "Hogger (4.2%)": one source of an item. */
const dropLine = (d: Drop, n: Names, st: State) =>
  `${(d[1] ? n.objects : st.creatures).name(d[2]) ?? "?"} (${Math.round(d[3] * 100) / 100}%${d[4] ? ", quest only" : ""})`;

/** "12 creatures, 2 objects": an item's many sources counted, each named on hover (the
 *  likeliest first). */
function DropsCount({ found, n, st }: { found: Drop[]; n: Names; st: State }) {
  const by = [...found].sort((x, y) => y[3] - x[3]);
  const count = (k: number, one: string) => (k === 0 ? null : `${k} ${one}${k === 1 ? "" : "s"}`);
  const objects = found.filter((d) => d[1]).length;
  const text = [count(found.length - objects, "creature"), count(objects, "object")].filter(Boolean).join(", ");
  const more = by.length > 20 ? `\n…and ${by.length - 20} more` : "";
  return (
    <span className="weak" title={by.slice(0, 20).map((d) => dropLine(d, n, st)).join("\n") + more}>
      {text}
    </span>
  );
}

function DropsFrom({ c, all, item }: { c: C; all: All; item: number }) {
  const found = useDrops(c, item);
  if (item <= 0) return <span />;
  if (found === null) return <span className="weak">…</span>;
  if (found.length === 0) return <span className="weak">nothing (no loot has it)</span>;
  if (found.length > DROPS_NAMED) return <DropsCount found={found} n={all.n} st={all.st} />;
  return (
    <span className="row nowrap">
      {found.map((d) => (
        <span className="row nowrap" key={`${d[1]}${d[2]}`}>
          <span className="weak">{dropLine(d, all.n, all.st)}</span>
          <EditMark
            hover={`Open ${(d[1] ? all.n.objects : all.st.creatures).name(d[2]) ?? "it"} in the ${d[1] ? "gameobject" : "creature"} editor`}
            onClick={() => (d[1] ? openObject(c, d[2]) : openCreature(c, d[2]))}
          />
        </span>
      ))}
    </span>
  );
}

function Objectives({ c, all }: { c: C; all: All }) {
  const rc = rowCtx(c);
  if (!rc) return null;
  const r = rc.row;
  const { n, st } = all;
  return (
    <>
      <SlotsBox
        s={KILL}
        c={rc}
        fill={(x, k) => setInt(x, `ReqCreatureOrGOCount${k}`, 1)}
        cells={(k) => {
          const col = `ReqCreatureOrGOId${k}`;
          const id = int(r, col);
          const object = id < 0 || (id === 0 && slotMarked(KILL, rc, k, "use"));
          return [
            <Choice
              key="d"
              width={110}
              value={object ? 1 : 0}
              options={opts([[0, "Kill"], [1, "Use object"]])}
              onChange={(v) => {
                if ((v === 1) === object) return;
                setRow(c, (x) => setInt(x, col, -id));
                markSlot(KILL, rc, k, "use", v === 1);
              }}
            />,
            <span className="row nowrap" key="w">
              <IdBox value={Math.abs(id)} lookup={object ? n.objects : st.creatures} onChange={(v) => setRow(c, (x) => setInt(x, col, object ? -v : v))} />
              <NpcMarks c={c} id={Math.abs(id)} st={st} object={object} n={n} />
            </span>,
            <Num key="n" c={c} col={`ReqCreatureOrGOCount${k}`} width={70} />,
            <Id key="s" c={c} col={`ReqSpellCast${k}`} lookup={st.dbc.spells} />,
          ];
        }}
      />
      <SlotsBox
        s={COLLECT}
        c={rc}
        fill={(x, k) => setInt(x, `ReqItemCount${k}`, 1)}
        cells={(k) => [...itemCells(c, all, `ReqItemId${k}`, `ReqItemCount${k}`), <DropsFrom key="f" c={c} all={all} item={int(r, `ReqItemId${k}`)} />]}
      />
      <SlotsBox s={CARRY} c={rc} fill={(x, k) => setInt(x, `ReqSourceCount${k}`, 1)} cells={(k) => itemCells(c, all, `ReqSourceId${k}`, `ReqSourceCount${k}`)} />
      <RowsBox
        c={c}
        table={TRIGGERS}
        title="Explore"
        help="Area triggers the player must reach; the quest is done once they've been there."
        columns={[{ heading: "Area trigger", help: "An areatrigger id (AreaTrigger.dbc): a spot in the world.", fill: true }]}
        fresh={{ id: 0, quest: c.loaded.id }}
        cells={(r, set) => [<NumberBox key="t" value={int(r, "id")} min={0} max={16777215} onChange={(v) => set((x) => setInt(x, "id", v))} />]}
      />
    </>
  );
}

/** A plain list box of a table's rows owned by the quest (explore triggers, game events). */
function RowsBox(p: {
  c: C;
  table: string;
  title: string;
  help: string;
  columns: Col[];
  fresh: Record<string, number>;
  cells: (r: Row, set: (fn: (r: Row) => void) => void) => ReactNode[];
}) {
  const { c, table } = p;
  if (!c.rec.defaults[table]) return null;
  const list = rows(c.rec, table);
  return (
    <ListBox
      title={p.title}
      help={p.help}
      columns={p.columns}
      rows={list.map((r, i) => p.cells(r, (fn) => c.change((d) => fn(rowsMut(d, table)[i]))))}
      empty="None"
      onAdd={() =>
        c.change((d) => {
          const r = newRow(d, table, p.fresh);
          if (r) rowsMut(d, table).push(r);
        })
      }
      onRemove={(is) => c.change((d) => is.forEach((i) => rowsMut(d, table).splice(i, 1)))}
    />
  );
}

// ── Rewards ─────────────────────────────────────────────────────────────────────────────

const CHOICE: Slots = {
  title: "Choose one of",
  help: "Items offered as a reward: the player picks one of them.",
  n: 6,
  cols: ["RewChoiceItemId", "RewChoiceItemCount"],
  used: 2,
  full: "A quest offers at most 6 items to choose from",
  columns: [
    { heading: "Item", help: "The item.", fill: true },
    { heading: "Count", help: "How many of it." },
  ],
};
const GIVEN: Slots = {
  title: "Always given",
  help: "Items every player gets for turning it in.",
  n: 4,
  cols: ["RewItemId", "RewItemCount"],
  used: 2,
  full: "A quest gives at most 4 items",
  columns: [
    { heading: "Item", help: "The item.", fill: true },
    { heading: "Count", help: "How many of it." },
  ],
};
const REPUTATION: Slots = {
  title: "Reputation",
  help: "Reputation given for turning it in.",
  n: 5,
  cols: ["RewRepFaction", "RewRepValue"],
  used: 2,
  full: "A quest gives reputation with at most 5 factions",
  columns: [
    { heading: "Faction", help: "The faction.", fill: true },
    { heading: "Gives", help: "How much reputation (negative takes it away)." },
  ],
};

function Xp({ c, n }: { c: C; n: Names }) {
  const r = row(c);
  if (!r) return null;
  const s = R.stepOf(n.rewards, int(r, "QuestLevel"), int(r, "RewXP"));
  return (
    <span className="row wrap">
      {`${int(r, "RewXP")} XP`}
      {s !== null ? <span className="weak">{`from its importance: ${R.stepName(s)}`}</span> : <span className="amber">Unusual</span>}
    </span>
  );
}

function MaxLevelMoney({ c, n }: { c: C; n: Names }) {
  const r = row(c);
  if (!r) return null;
  const [level, stored] = [int(r, "QuestLevel"), int(r, "RewMoneyMaxLevel")];
  const s = R.stepOf(n.rewards, level, int(r, "RewXP"));
  const table = s === null ? null : R.maxLevelMoney(n.rewards, level, s);
  return (
    <span className="row wrap">
      {moneyText(stored)}
      {table !== null && table !== stored && (
        <span className="amber" title={`Blizzard's amount for this step is ${moneyText(table)}; kept as it is`}>
          Unusual
        </span>
      )}
    </span>
  );
}

/** The money reward: none or a multiple of what Blizzard's quests of the level usually gave. */
function RewardMoney({ c, n }: { c: C; n: Names }) {
  const r = row(c);
  if (!r) return null;
  const t = n.rewards;
  const [level, m] = [int(r, "QuestLevel"), int(r, "RewOrReqMoney")];
  // The same column holds money to pay: say so rather than offer a choice over it.
  if (m < 0) return <span className="weak">{`None: the player pays ${moneyText(-m)} (Objectives › Other › Pay money)`}</span>;
  if (R.usualMoney(t, level) === null) return <span>{`${moneyText(m)} (no Blizzard table for level ${level}: set it in Advanced)`}</span>;
  const now = R.moneyChoice(t, level, m);
  const options: Option[] = R.MONEY.map(([label], k) => ({ value: k, label: k === 0 ? "None" : `${label} · ${moneyText(R.money(t, level, k) ?? 0)}` }));
  if (now === null) options.push({ value: -1, label: `Unusual: ${moneyText(m)}`, color: "var(--amber)", off: "Kept until another is picked" });
  const l = R.like(t, R.shapeOf(r, rows(c.rec, TRIGGERS).length > 0, n.ledTo.has(c.loaded.id)));
  return (
    <span title={`Blizzard gave money in ${Math.floor((l.money * 100) / Math.max(1, l.quests))}% of ${l.what}`}>
      <Choice value={now ?? -1} options={options} onChange={(k) => setRow(c, (x) => setInt(x, "RewOrReqMoney", R.money(t, level, k) ?? 0))} />
    </span>
  );
}

// ── More ────────────────────────────────────────────────────────────────────────────────

const emoteSlots = (title: string, col: string, help: string): Slots => ({
  title,
  help,
  n: 4,
  cols: [col, `${col}Delay`],
  used: 2,
  full: "At most 4 emotes",
  columns: [
    { heading: "Emote", help: "The emote.", fill: true },
    { heading: "After (ms)", help: "Milliseconds after the one before." },
  ],
});
const OFFER_EMOTES = emoteSlots("Emotes when offered", "DetailsEmote", "Emotes the giver plays while offering the quest, in order.");
const TURNIN_EMOTES = emoteSlots("Emotes when turned in", "OfferRewardEmote", "Emotes the ender plays when it's turned in, in order.");

/** A script id and, read only, how many steps it has (the steps on hover). */
function Script({ c, col, table }: { c: C; col: string; table: string }) {
  const steps = c.loaded.scripts[table] ?? [];
  return (
    <span className="row">
      <Num c={c} col={col} />
      {steps.length > 0 && (
        <span className="weak" title={steps.map(([delay, cmd, note]) => `${delay} ms: command ${cmd} (${note})`).join("\n")}>
          {`${steps.length} steps (read only)`}
        </span>
      )}
    </span>
  );
}

// ── The spec ────────────────────────────────────────────────────────────────────────────

/** Why it can't be saved yet: a starter, ender, trigger, event or slot with nothing picked. */
function blocker(c: C): string | null {
  for (const [table, what] of [
    ["creature_questrelation", "A starter"],
    ["gameobject_questrelation", "A starter"],
    ["creature_involvedrelation", "An ender"],
    ["gameobject_involvedrelation", "An ender"],
    [TRIGGERS, "An explore objective"],
  ])
    if (rows(c.rec, table).some((r) => int(r, "id") === 0)) return `${what} has nothing picked`;
  if (rows(c.rec, EVENTS).some((r) => int(r, "event") === 0)) return "A game event has no event picked";
  const r = row(c);
  if (!r) return null;
  if (text(r, "Title").trim() === "") return "It needs a title";
  for (const [id, count, what] of [
    ["ReqCreatureOrGOId", "ReqCreatureOrGOCount", "A kill or use objective"],
    ["ReqItemId", "ReqItemCount", "A collect objective"],
    ["ReqSourceId", "ReqSourceCount", "A carried item"],
    ["RewChoiceItemId", "RewChoiceItemCount", "A choice reward"],
    ["RewItemId", "RewItemCount", "A reward item"],
    ["RewRepFaction", "RewRepValue", "A reputation reward"],
  ])
    for (let i = 1; i <= 6; i++) if (`${id}${i}` in r && int(r, `${id}${i}`) === 0 && int(r, `${count}${i}`) !== 0) return `${what} has nothing picked`;
  return null;
}

/** After an edit moved a quest row's level: XP and money on Blizzard's tables follow it (an
 *  unusual value stays as it is). */
function followLevel(t: R.RewardTables, before: RecordData, after: RecordData) {
  const was = rows(before, T);
  rowsMut(after, T).forEach((q, i) => {
    const b = was[i];
    if (!b) return;
    const [old, level] = [int(b, "QuestLevel"), int(q, "QuestLevel")];
    if (old === level) return;
    const step = R.stepOf(t, old, int(b, "RewXP"));
    if (step !== null && R.xp(t, level, 1) !== null) {
      setInt(q, "RewXP", R.xp(t, level, step) ?? int(q, "RewXP"));
      setInt(q, "RewMoneyMaxLevel", R.maxLevelMoney(t, level, step) ?? int(q, "RewMoneyMaxLevel"));
    }
    const money = R.moneyChoice(t, old, int(b, "RewOrReqMoney"));
    const m = money !== null && money > 0 ? R.money(t, level, money) : null;
    if (m !== null) setInt(q, "RewOrReqMoney", m);
  });
}

/** Who starts it, for the summary: the first NPC or object (🎯 goes there), else an item. */
function firstStarter(c: C, all: All): { text: string; go: ["creature" | "gameobject", number] | null } | null {
  const ids = (t: string) => rows(c.rec, t).map((r) => int(r, "id")).filter((id) => id > 0);
  const npcs = ids("creature_questrelation");
  const objects = ids("gameobject_questrelation");
  const items = starters(c).filter((i) => i > 0);
  const count = npcs.length + objects.length + items.length;
  if (count === 0) return null;
  const more = count > 1 ? ` +${count - 1}` : "";
  if (npcs.length) return { text: `from ${all.st.creatures.name(npcs[0]) ?? `#${npcs[0]}`}${more}`, go: ["creature", npcs[0]] };
  if (objects.length) return { text: `from ${all.n.objects.name(objects[0]) ?? `#${objects[0]}`}${more}`, go: ["gameobject", objects[0]] };
  return { text: `from ${all.st.items.name(items[0]) ?? `#${items[0]}`}${more}`, go: null };
}

function spec(n: Names, st: State): Omit<EditorSpec<Extra>, "key"> {
  const all: All = { n, st };
  const emotes = opts([[0, "None"], ...st.dbc.emotes]);
  return {
    title: "Quest editor",
    noun: "quest",
    plural: "quests",
    patches: { table: T, effective: (l) => l.effective ?? 0 },
    attachments: [STARTERS],
    tabs: [
      {
        name: "General",
        sections: [
          {
            title: "General",
            table: T,
            fields: [
              { kind: "text", col: "Title", label: "Title", help: "The quest's name, in the quest log and over the giver's offer." },
              {
                kind: "custom",
                label: "Level",
                help: 'The quest\'s level (sets its colour in the log and its XP) and, after "from level", the lowest level that can take it. A quest level of -1 means always the player\'s own level.',
                draw: (c) => (
                  <span className="row">
                    <Num c={c} col="QuestLevel" width={60} /> from level <Num c={c} col="MinLevel" width={60} />
                  </span>
                ),
              },
              {
                kind: "custom",
                label: "Importance",
                help: "How much the quest matters in its story. It sets the XP to Blizzard's amount for that step at the quest's level (Rewards › XP): Breadcrumb 10%, Errand 25%, Minor 50%, Notable 75%, Normal 100%, Major 125%, Finale 150%, or No XP.\n\nAn XP that isn't one of Blizzard's steps shows as Unusual and is kept until you pick one. Hover the box for how Blizzard rated quests like this one.",
                draw: (c) => <Importance c={c} n={n} />,
              },
              {
                kind: "custom",
                label: "Zone or category",
                help: "Where the quest log files it: a zone (AreaTable.dbc), or a category such as a profession, a class or Seasonal (QuestSort.dbc).",
                draw: (c) => <Zone c={c} st={st} />,
              },
              {
                kind: "choice",
                col: "Type",
                label: "Quest type",
                help: "Shown in the quest log beside its title: Elite, Group, PvP, Raid, Dungeon and so on (QuestInfo.dbc); Normal = a plain quest.",
                options: opts([[0, "Normal"], ...st.dbc.questTypes]),
              },
              {
                kind: "custom",
                label: "Flags",
                help: "Party accept: party members who can take it are asked to accept it too (escorts).\nSharable: can be shared with the party.\nHidden rewards: the rewards show only when it's turned in.\nAuto-rewarded: rewarded the moment it's done, never in the quest log.\nRepeatable: can be done again.\nExplore or event: done by an area trigger, a spell or a script rather than by the usual objectives.\n\nStay alive, Exploration, Epic, Raid and Deliver more do nothing in VMaNGOS.",
                // Two columns as one list of tags: SpecialFlags' bits ride above QuestFlags'.
                draw: (c) => (
                  <Tags
                    value={(int(c.row, "QuestFlags") & 0xffffff) | (int(c.row, "SpecialFlags") << 24)}
                    bits={[...QUEST_FLAGS, ...SPECIAL_FLAGS.map(([b, name]): [number, string] => [b << 24, name])]}
                    onChange={(v) =>
                      c.setRow((r) => {
                        setInt(r, "QuestFlags", (int(r, "QuestFlags") & ~0xffffff) | (v & 0xffffff));
                        setInt(r, "SpecialFlags", v >>> 24);
                      })
                    }
                  />
                ),
              },
              { kind: "int", col: "MaxLevel", rare: true, label: "Max level", help: "The highest level that can take it; 0 = no limit." },
              { kind: "int", col: "SuggestedPlayers", rare: true, label: "Suggested players", help: 'Shown in the quest log as "Suggested players"; 0 = not shown.' },
              { kind: "int", col: "LimitTime", rare: true, label: "Time limit", help: "Seconds the player has to finish it before it fails; 0 = no limit.", note: () => "s" },
              { kind: "choice", col: "Method", rare: true, label: "Status", help: "Normal: done by its objectives. Autocomplete: no objectives, done as soon as it's taken. Disabled: no one can take it.", options: opts(METHODS) },
            ],
          },
        ],
      },
      {
        name: "Start & end",
        sections: [
          {
            title: "Start and end",
            help: "Who offers the quest, and who takes it back.",
            before: (c) => (
              <>
                <WhoList c={c} all={all} start />
                <KeptStarters c={c} st={st} />
                <WhoList c={c} all={all} start={false} />
              </>
            ),
            find: ["Started by", "Ended by"],
          },
        ],
      },
      {
        name: "Requirements",
        sections: [
          { title: "Requirements", before: (c) => <WhoCanTake c={c} all={all} />, find: ["Who can take it", "Classes", "Races", "Skill", "Previous quest", "Min reputation", "Max reputation", "Breadcrumb for", "Exclusive group", "Condition"] },
          {
            title: "Chain",
            help: "Which quests it opens.",
            table: T,
            fields: [
              { kind: "custom", label: "Unlocks quest", help: "A quest that needs this one done before it can be taken (the other way round from Previous quest).", draw: (c) => <QuestLink c={c} col="NextQuestId" n={n} /> },
              { kind: "custom", label: "Next in chain", help: "Offered straight after this one is turned in, at the same NPC or object. Also tells forge where the quest sits in its chain (Importance).", draw: (c) => <QuestLink c={c} col="NextQuestInChain" n={n} /> },
            ],
          },
          {
            title: "At start",
            help: "What taking it gives the player.",
            table: T,
            fields: [
              {
                kind: "custom",
                label: "Item given at start",
                help: "An item put in the player's bags when they take the quest (a letter, a tool), and how many. Taken back if they abandon it.",
                draw: (c) => (
                  <span className="row">
                    <Id c={c} col="SrcItemId" lookup={st.items} />
                    <ItemMark c={c} id={int(c.row, "SrcItemId")} st={st} />×<Num c={c} col="SrcItemCount" width={60} />
                  </span>
                ),
              },
              { kind: "id", col: "SrcSpell", label: "Spell cast at start", help: "A spell cast on the player when they take it.", lookup: st.dbc.spells },
            ],
          },
        ],
      },
      {
        name: "Objectives",
        sections: [
          {
            title: "Objectives",
            help: "What the player has to do; the quest log lists each.",
            table: T,
            before: (c) => <Objectives c={c} all={all} />,
            fields: [
              {
                kind: "custom",
                rare: true,
                label: "Reach reputation",
                help: "An objective: reach this reputation with the faction (raw points: 3000 = Friendly, 9000 = Honored).",
                draw: (c) => (
                  <span className="row">
                    <Id c={c} col="RepObjectiveFaction" lookup={st.dbc.factions} /> at <Num c={c} col="RepObjectiveValue" />
                  </span>
                ),
              },
              {
                kind: "custom",
                rare: true,
                label: "Pay money",
                help: "An objective: the player pays this much when turning it in. It's stored where the money reward is, so a quest either costs money or gives it.",
                draw: (c) => {
                  const m = int(c.row, "RewOrReqMoney");
                  if (m > 0) return <span className="weak">None: it gives money (Rewards › Money)</span>;
                  return <MoneyBox value={-m} max={-range(c, "RewOrReqMoney")[0]} onChange={(v) => c.setRow((r) => setInt(r, "RewOrReqMoney", -v))} />;
                },
              },
            ],
            find: ["Kill or use", "Collect", "Carry", "Explore"],
          },
        ],
      },
      {
        name: "Texts",
        sections: [
          {
            title: "Texts",
            help: "$N name · $C class · $R race · $G male:female; · $B line break",
            table: T,
            fields: [
              { kind: "area", col: "Details", rows: 5, label: "Description", help: "The story shown when the quest is offered." },
              { kind: "area", col: "Objectives", rows: 2, label: "Quest log objectives", help: 'The short summary under "Quest Objectives" in the quest log and the offer.' },
              { kind: "area", col: "RequestItemsText", rows: 3, label: "Progress", help: "What the ender says when spoken to before the quest is done (or asking for the items)." },
              { kind: "area", col: "OfferRewardText", rows: 4, label: "Completion", help: "What the ender says when the quest is turned in, above the rewards." },
              { kind: "text", col: "EndText", rare: true, label: "End text", help: "A line the quest log shows once the objectives are done; rarely used." },
              ...[1, 2, 3, 4].map((i) => ({
                kind: "text" as const,
                col: `ObjectiveText${i}`,
                rare: true,
                label: `Objective line ${i}`,
                help: `Replaces the quest log's line for objective ${i} (e.g. "Investigate the cave"); empty = the creature or object's name and count.`,
              })),
            ],
          },
          {
            title: "Translations",
            help: "The quest's texts in the other clients' languages: pick a language, then type. Empty = the English text.",
            before: (c) => <Translations c={c} table={LOCALES} fields={LOCALE_TEXTS} />,
            find: ["Translations"],
          },
        ],
      },
      {
        name: "Rewards",
        sections: [
          {
            title: "Rewards",
            table: T,
            fields: [
              { kind: "custom", label: "XP", help: "The XP for turning it in, Blizzard's amount for its importance (General) at its level. Unusual = not one of Blizzard's steps, kept as it is. The raw number is in Advanced.", draw: (c) => <Xp c={c} n={n} /> },
              {
                kind: "custom",
                label: "Instead of XP at level 60",
                help: "Paid only to a level 60 player, in place of the XP they can't earn (patch 1.10). Follows the importance (General); Unusual = not Blizzard's amount for it. The raw number is in Advanced.",
                draw: (c) => <MaxLevelMoney c={c} n={n} />,
              },
              {
                kind: "custom",
                label: "Money",
                help: "Money for turning it in, as a multiple of what Blizzard's quests of this level usually gave. Unusual = not one of the choices, kept until you pick one. Hover the box for how often Blizzard gave money for quests like this.",
                draw: (c) => <RewardMoney c={c} n={n} />,
              },
              { kind: "id", col: "RewSpell", label: "Spell taught", help: "A spell taught when it's turned in.", lookup: st.dbc.spells },
              { kind: "id", col: "RewSpellCast", rare: true, label: "Spell cast on the player", help: "A spell cast on the player when it's turned in (a buff, a teleport).", lookup: st.dbc.spells },
              { kind: "int", col: "RewMailTemplateId", rare: true, label: "Mail template", help: "A mail template sent to the player after turning it in; 0 = none." },
              { kind: "int", col: "RewMailDelaySecs", rare: true, label: "Mail sent after", help: "Seconds after turning it in before that mail arrives.", note: () => "s" },
              {
                kind: "custom",
                rare: true,
                label: "Mail money",
                help: "Money attached to that mail.",
                draw: (c) => <MoneyBox value={int(c.row, "RewMailMoney")} max={range(c, "RewMailMoney")[1]} onChange={(v) => c.setRow((r) => setInt(r, "RewMailMoney", v))} />,
              },
              { kind: "int", col: "RewRepSpilloverMask", rare: true, label: "Reputation spillover", help: "A bit mask that changes how its reputation reward spreads to related factions; 0 = the usual." },
            ],
            after: (c) => {
              const rc = rowCtx(c);
              if (!rc) return null;
              const r = rc.row;
              return (
                <>
                  <SlotsBox s={CHOICE} c={rc} fill={(x, k) => setInt(x, `RewChoiceItemCount${k}`, 1)} cells={(k) => itemCells(c, all, `RewChoiceItemId${k}`, `RewChoiceItemCount${k}`)} />
                  <SlotsBox s={GIVEN} c={rc} fill={(x, k) => setInt(x, `RewItemCount${k}`, 1)} cells={(k) => itemCells(c, all, `RewItemId${k}`, `RewItemCount${k}`)} />
                  <SlotsBox
                    s={REPUTATION}
                    c={rc}
                    cells={(k) => [
                      <IdBox key="f" value={int(r, `RewRepFaction${k}`)} lookup={st.dbc.factions} onChange={(v) => setRow(c, (x) => setInt(x, `RewRepFaction${k}`, v))} />,
                      <Num key="v" c={c} col={`RewRepValue${k}`} width={80} />,
                    ]}
                  />
                </>
              );
            },
            find: ["Choose one of", "Always given", "Reputation"],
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
              { kind: "choice", col: "IncompleteEmote", label: "Emote while not done", help: "The emote the ender plays when spoken to before the quest is done.", options: emotes },
              { kind: "choice", col: "CompleteEmote", label: "Emote when done", help: "The emote the ender plays when the quest is turned in.", options: emotes },
              {
                kind: "custom",
                rare: true,
                label: "Map point",
                help: "A point of interest for the quest: map id, x and y, and an option; 0 = none.",
                draw: (c) => (
                  <span className="row wrap">
                    map <Num c={c} col="PointMapId" width={60} />x
                    <NumberBox decimal width={80} value={float(c.row, "PointX")} onChange={(v) => c.setRow((r) => setFloat(r, "PointX", v))} />y
                    <NumberBox decimal width={80} value={float(c.row, "PointY")} onChange={(v) => c.setRow((r) => setFloat(r, "PointY", v))} />
                    option <Num c={c} col="PointOpt" width={50} />
                  </span>
                ),
              },
              { kind: "custom", rare: true, label: "Start script", help: "A quest_start_scripts id run when the quest is taken; 0 = none. Its steps are read only here.", draw: (c) => <Script c={c} col="StartScript" table="quest_start_scripts" /> },
              { kind: "custom", rare: true, label: "Complete script", help: "A quest_end_scripts id run when it's turned in; 0 = none. Its steps are read only here.", draw: (c) => <Script c={c} col="CompleteScript" table="quest_end_scripts" /> },
            ],
            after: (c) => {
              const rc = rowCtx(c);
              if (!rc) return null;
              const r = rc.row;
              const emoteCells = (s: Slots) => (k: number) => [
                <Choice key="e" value={int(r, `${s.cols[0]}${k}`)} options={emotes} onChange={(v) => setRow(c, (x) => setInt(x, `${s.cols[0]}${k}`, v))} />,
                <Num key="d" c={c} col={`${s.cols[1]}${k}`} width={70} />,
              ];
              return (
                <>
                  {/* + starts at Talk, the usual one. */}
                  <SlotsBox s={OFFER_EMOTES} c={rc} fill={(x, k) => setInt(x, `DetailsEmote${k}`, 1)} cells={emoteCells(OFFER_EMOTES)} />
                  <SlotsBox s={TURNIN_EMOTES} c={rc} fill={(x, k) => setInt(x, `OfferRewardEmote${k}`, 1)} cells={emoteCells(TURNIN_EMOTES)} />
                  <RowsBox
                    c={c}
                    table={EVENTS}
                    title="Only during game events"
                    help="The quest can be taken only while one of these game events runs (holidays, fairs); none = always."
                    columns={[
                      { heading: "Event", help: "A game_event id.", fill: true },
                      { heading: "From patch", help: "The first patch (0–10) the link applies from." },
                    ]}
                    fresh={{ quest: c.loaded.id, event: 0 }}
                    cells={(e, set) => [
                      <NumberBox key="e" value={int(e, "event")} min={0} max={65535} onChange={(v) => set((x) => setInt(x, "event", v))} />,
                      <NumberBox key="p" width={50} value={int(e, "patch_min")} min={0} max={10} onChange={(v) => set((x) => setInt(x, "patch_min", v))} />,
                    ]}
                  />
                </>
              );
            },
            find: ["Emotes when offered", "Emotes when turned in", "Game events"],
          },
        ],
      },
      {
        name: "Advanced",
        advanced: [{ table: T, title: "Every column (raw XP and money too)", fixed: ["entry", "patch"], money: ["RewOrReqMoney", "RewMoneyMaxLevel", "RewMailMoney"] }],
      },
    ],

    parse: (raw): Loaded<Extra> => ({ ...raw, record: fromWire(raw.record) }),
    name: (c) => text(row(c) ?? {}, "Title"),
    summary: (c) => {
      const r = row(c);
      if (!r) return [];
      const [level, min] = [int(r, "QuestLevel"), int(r, "MinLevel")];
      const out: { text: string; tab?: string; after?: ReactNode }[] = [
        { text: level <= 0 ? "Any level" : min > 0 && min !== level ? `Level ${level} (from ${min})` : `Level ${level}`, tab: "General" },
      ];
      const from = firstStarter(c, all);
      out.push(
        from
          ? { text: from.text, tab: "Start & end", after: from.go && <GoTo kind={from.go[0]} entry={from.go[1]} leaveTo={c.leaveTo} /> }
          : { text: "no starter", tab: "Start & end" },
      );
      if (int(r, "Type") === 1) out.push({ text: "Elite", tab: "General" });
      return out;
    },
    blocker,
    onChange: (before, after) => followLevel(n.rewards, before, after),
    label: (c) => `Edit quest ${text(row(c) ?? {}, "Title")} (${c.loaded.id})`,
    wizard: (p) => <NewQuest {...p} n={n} st={st} />,
    newHover: "Make a simple quest step by step",
    canDelete: "alone",
  };
}

// ── ✚ New quest ─────────────────────────────────────────────────────────────────────────

/** An entry and how many. */
type Pair = [number, number];
/** Someone who gives or takes back a quest: an NPC or a quest-giver object. */
type Who2 = { object: boolean; id: number };
const WIZARD_STEPS = ["Basics", "Giver", "Objectives", "Texts", "Rewards", "Review"];
const CODES = "\n\nCodes: $N the player's name · $C class · $R race · $G male:female; · $B line break.";

/** The quest-log line, from the objectives ("Kill 10 Kobold Vermin, then return to Marshal
 *  McBride."). */
export function suggestObjectives(kills: [string, number][], items: [string, number][], ender: string): string {
  const parts = [...kills.map(([n, k]) => `kill ${k} ${n}`), ...items.map(([n, k]) => `bring ${k} ${n}`)];
  if (parts.length === 0) return `Speak to ${ender}.`;
  let t = parts.length === 1 ? parts[0] : `${parts.slice(0, -1).join(", ")} and ${parts[parts.length - 1]}`;
  t = t[0].toUpperCase() + t.slice(1);
  return items.length > 0 ? `${t} to ${ender}.` : `${t}, then return to ${ender}.`;
}

/** Entries with a count, up to `max` (kills, items to collect, reward items). */
function PairsBox(p: {
  title: string;
  help: string;
  what: Col;
  lookup: Lookup;
  max: number;
  list: Pair[];
  set: (l: Pair[]) => void;
  /** A third column (where an item drops). */
  more?: [Col, (id: number) => ReactNode];
}) {
  const put = (i: number, k: 0 | 1, v: number) => p.set(p.list.map((x, j): Pair => (j === i ? (k === 0 ? [v, x[1]] : [x[0], v]) : x)));
  return (
    <ListBox
      title={p.title}
      help={p.help}
      columns={[p.what, { heading: "Count", help: "How many." }, ...(p.more ? [p.more[0]] : [])]}
      rows={p.list.map(([id, k], i) => [
        <IdBox key="i" value={id} lookup={p.lookup} onChange={(v) => put(i, 0, v)} />,
        <NumberBox key="n" width={70} value={k} min={1} max={255} onChange={(v) => put(i, 1, v)} />,
        ...(p.more ? [<span key="m">{p.more[1](id)}</span>] : []),
      ])}
      onAdd={() => p.set([...p.list, [0, 1]])}
      addHover="Add a row"
      addOff={p.list.length >= p.max ? `Up to ${p.max}` : undefined}
      onRemove={(picked) => p.set(p.list.filter((_, i) => !picked.includes(i)))}
    />
  );
}

/** NPC or quest-giver object, then which one. */
function WhoPick({ v, set, n, st }: { v: Who2; set: (w: Who2) => void; n: Names; st: State }) {
  return (
    <span className="row">
      <Choice width={90} value={v.object ? 1 : 0} options={opts([[0, "NPC"], [1, "Object"]])} onChange={(k) => (k === 1) !== v.object && set({ object: k === 1, id: 0 })} />
      <IdBox value={v.id} lookup={v.object ? n.givers : st.creatures} onChange={(id) => set({ ...v, id })} />
    </span>
  );
}

/** A long text with its name and ? above it. */
function Block(p: { name: string; help: string; value: string; set: (v: string) => void; rows: number; after?: ReactNode }) {
  return (
    <div className="grid-block">
      <span className="row">
        <Label name={p.name} help={p.help} />
        {p.after}
      </span>
      <TextArea value={p.value} rows={p.rows} onChange={p.set} />
    </div>
  );
}

/** A new quest in six steps (Basics, Giver, Objectives, Texts, Rewards, Review): one
 *  quest_template row (patch 0), who gives and takes it back, the quest-giver flag where it's
 *  missing. XP and money follow Blizzard's tables, as in the editor. */
function NewQuest(p: WizardProps & { n: Names; st: State }) {
  const { n, st } = p;
  const t = n.rewards;
  const sel = p.app.selection;
  const [v, setV] = useState(() => ({
    title: "",
    level: 1,
    min: 1,
    minAuto: true,
    side: 0,
    zone: 0,
    giver: (sel?.kind === "creature" ? { object: false, id: sel.entry } : sel?.kind === "gameobject" && n.givers.name(sel.entry) ? { object: true, id: sel.entry } : { object: false, id: 0 }) as Who2,
    sameEnder: true,
    ender: { object: false, id: 0 } as Who2,
    makeGiver: true,
    kills: [] as Pair[],
    items: [] as Pair[],
    details: "",
    objectives: "",
    objAuto: true,
    progress: "",
    completion: "",
    step: 5,
    money: 0,
    picked: false,
    rep: null as [number, number] | null,
    choice: [] as Pair[],
    fixed: [] as Pair[],
  }));
  type V = typeof v;
  const set = <K extends keyof V>(k: K, x: V[K]) => setV((o) => ({ ...o, [k]: x }));
  const [at, setAt] = useState(0);
  const [reached, setReached] = useState(0);
  const [id, setId] = useState<number | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [adding, setAdding] = useState(false);
  useEffect(() => {
    void call<number>("quest.next_id").then(setId, () => {});
    // It starts at the zone the camera is in.
    void call<number>("app.zone").then((z) => z > 0 && setV((o) => (o.zone === 0 ? { ...o, zone: z } : o)), () => {});
  }, []);

  // Where the items to collect drop.
  const itemIds = v.items.map((x) => x[0]).filter((x) => x > 0);
  const [drops, setDrops] = useState<Drop[] | null>(null);
  const asked = useRef("");
  useEffect(() => {
    const key = itemIds.join(",");
    if (key === asked.current) return;
    asked.current = key;
    setDrops(null);
    void call<Drop[]>("quest.drops", { items: itemIds }).then((d) => asked.current === key && setDrops(d), () => setDrops([]));
  });

  const ender = v.sameEnder ? v.giver : v.ender;
  const whoName = (w: Who2) => (w.object ? n.givers : st.creatures).name(w.id) ?? "?";
  const used = (l: Pair[]) => l.filter(([e, k]) => e > 0 && k > 0);
  const like = R.like(t, { kind: used(v.kills).length + used(v.items).length > 0 ? 2 : 0, pos: 0, typ: 0 });
  const suggested = () =>
    suggestObjectives(
      used(v.kills).map(([e, k]) => [st.creatures.name(e) ?? "?", k]),
      used(v.items).map(([e, k]) => [st.items.name(e) ?? "?", k]),
      whoName(ender),
    );
  const lacking = [...new Set([v.giver, ender].filter((w) => !w.object && w.id > 0 && !n.questgivers.has(w.id)).map(whoName))];

  const blocker = (s: number): string | null => {
    if (s === 0 && v.title.trim() === "") return "Give it a title";
    if (s === 0 && id === null) return "Waiting for a free id…";
    if (s === 0 && v.min > v.level) return "The min level is above the quest level";
    if (s === 1 && v.giver.id === 0) return "Pick who gives it";
    if (s === 1 && ender.id === 0) return "Pick who takes it back";
    if (s === 2 && [...v.kills, ...v.items].some(([e]) => e === 0)) return "An objective has no creature or item picked";
    return null;
  };
  const go = (s: number) => {
    setError(null);
    setV((o) => {
      let x = o;
      if (s === 3 && o.objAuto) x = { ...x, objectives: suggested() };
      // Until picked: what Blizzard's quests like this one mostly gave.
      if (s === 4 && !o.picked) x = { ...x, step: R.usualStep(like), money: like.money * 2 > like.quests ? 2 : 0 };
      return x;
    });
    setAt(s);
    setReached((r) => Math.max(r, s));
  };

  const xp = R.xp(t, v.level, v.step) ?? 0;
  const money = R.money(t, v.level, v.money) ?? 0;
  const zoneLookup = v.zone < 0 ? st.dbc.questSorts : st.dbc.zones;
  const create = async () => {
    setError(null);
    setAdding(true);
    try {
      const id = await call<number>("quest.add", {
        title: v.title.trim(),
        level: v.level,
        min_level: v.min,
        races: [0, ALLIANCE, HORDE][v.side],
        zone: v.zone,
        giver: v.giver,
        ender,
        make_giver: v.makeGiver,
        kills: used(v.kills),
        items: used(v.items),
        details: v.details,
        objectives: v.objectives,
        progress: v.progress,
        completion: v.completion,
        xp,
        max_money: R.maxLevelMoney(t, v.level, v.step) ?? 0,
        money,
        choice: used(v.choice),
        fixed: used(v.fixed),
        rep: v.rep && v.rep[0] > 0 ? v.rep : [0, 0],
      });
      p.onDone(id);
    } catch (e) {
      setError((e as Error).message);
      setAdding(false);
    }
  };

  const dropsOf = (item: number) => {
    if (item <= 0) return null;
    if (drops === null) return <span className="weak">…</span>;
    const from = drops.filter((d) => d[0] === item);
    if (from.length === 0) return <span className="amber">Nothing drops it yet (give it to a creature's or object's loot later)</span>;
    if (from.length > DROPS_NAMED) return <DropsCount found={from} n={n} st={st} />;
    return <span className="weak">{from.map((d) => dropLine(d, n, st)).join(", ")}</span>;
  };
  const list = (l: Pair[], lookup: Lookup) => used(l).map(([e, k]) => `${k} × ${lookup.name(e) ?? "?"} (${e})`).join(", ");

  const page = [
    // Basics
    <div className="grid" key="0">
      <FieldRow name="Title" help="The quest's name, in the quest log and over the offer.">
        <TextBox value={v.title} onChange={(x) => set("title", x)} />
      </FieldRow>
      <FieldRow name="Quest id" help="Its entry: the next free one, taken again when it's created.">
        <NextFreeId id={id} />
      </FieldRow>
      <FieldRow name="Quest level" help="The quest's level: its colour in the log and its XP.">
        <NumberBox width={70} value={v.level} min={1} max={63} onChange={(x) => setV((o) => ({ ...o, level: x, min: o.minAuto ? Math.max(1, x - 4) : o.min }))} />
      </FieldRow>
      <FieldRow name="Min level" help="The lowest level that can take it. It follows the quest level minus 4, the game's usual gap, until you change it.">
        <NumberBox width={70} value={v.min} min={1} max={63} onChange={(x) => setV((o) => ({ ...o, min: x, minAuto: false }))} />
      </FieldRow>
      <FieldRow name="Side" help="Who can take it: both sides, or only the Alliance or Horde races.">
        <Choice width={120} value={v.side} options={opts([[0, "Both"], [1, "Alliance"], [2, "Horde"]])} onChange={(x) => set("side", x)} />
      </FieldRow>
      <FieldRow name="Zone or category" help="Where the quest log files it: a zone, or a category such as a profession or class. It starts at the zone the camera is in.">
        <span className="row">
          <Choice width={110} value={v.zone < 0 ? 1 : 0} options={opts([[0, "Zone"], [1, "Category"]])} onChange={(k) => (k === 1) !== v.zone < 0 && set("zone", -v.zone)} />
          <IdBox value={Math.abs(v.zone)} lookup={zoneLookup} onChange={(x) => set("zone", v.zone < 0 ? -x : x)} />
        </span>
      </FieldRow>
    </div>,
    // Giver
    <div key="1">
      <div className="grid">
        <FieldRow name="Given by" help="Who offers it: an NPC, or a quest-giver object (type 2; the server takes no other objects). Starts at the one selected in the world.">
          <WhoPick v={v.giver} set={(w) => set("giver", w)} n={n} st={st} />
        </FieldRow>
        <FieldRow name="Taken back by" help="Who it's turned in to: the same one, or another NPC or quest-giver object.">
          <span className="row">
            <label className="row check">
              <input type="checkbox" checked={v.sameEnder} onChange={(e) => set("sameEnder", e.target.checked)} />
              The same one
            </label>
            {!v.sameEnder && <WhoPick v={v.ender} set={(w) => set("ender", w)} n={n} st={st} />}
          </span>
        </FieldRow>
      </div>
      {lacking.length > 0 && (
        <div className="pad">
          <span className="row">
            <label className="row check">
              <input type="checkbox" checked={v.makeGiver} onChange={(e) => set("makeGiver", e.target.checked)} />
              {`Make ${lacking.join(" and ")} a quest giver`}
            </label>
            <Help text="Sets the quest-giver flag on its creature template (in the same history entry). Without it the NPC offers no quests." />
          </span>
          {!v.makeGiver && <Warn>Without the flag the quest won't show.</Warn>}
        </div>
      )}
    </div>,
    // Objectives
    <div key="2">
      <PairsBox
        title="Kill"
        help="Creatures to kill, and how many (up to 4). Objects to use aren't offered here: they only count when the object itself is set up for the quest (the gameobject editor's job; add them in the quest editor afterwards)."
        what={{ heading: "Creature", help: "The creature to kill.", fill: true }}
        lookup={st.creatures}
        max={4}
        list={v.kills}
        set={(l) => set("kills", l)}
      />
      <PairsBox
        title="Collect"
        help="Items to bring back, and how many (up to 4); they're taken when it's turned in."
        what={{ heading: "Item", help: "The item to bring." }}
        lookup={st.items}
        max={4}
        list={v.items}
        set={(l) => set("items", l)}
        more={[{ heading: "Drops from", help: "Where it drops now (creatures' and objects' loot), with the chance.", fill: true }, dropsOf]}
      />
      {v.kills.length + v.items.length === 0 && <div className="weak pad">No objectives: the player just takes it to whoever takes it back.</div>}
    </div>,
    // Texts
    <div key="3">
      <Block name="Description" help={"The story shown when the quest is offered." + CODES} value={v.details} set={(x) => set("details", x)} rows={6} />
      <Block
        name="Objectives"
        help={'The short summary under "Quest Objectives" in the quest log and the offer. Suggest writes one from the objectives.' + CODES}
        value={v.objectives}
        set={(x) => setV((o) => ({ ...o, objectives: x, objAuto: false }))}
        rows={2}
        after={
          <button className="small" title="Write it from the objectives" onClick={() => setV((o) => ({ ...o, objectives: suggested(), objAuto: true }))}>
            Suggest
          </button>
        }
      />
      <Block name="Progress" help={"What the ender says when spoken to before the quest is done." + CODES} value={v.progress} set={(x) => set("progress", x)} rows={3} />
      <Block name="Completion" help={"What the ender says when the quest is turned in, above the rewards." + CODES} value={v.completion} set={(x) => set("completion", x)} rows={4} />
    </div>,
    // Rewards
    <div key="4">
      <div className="grid">
        <FieldRow name="Importance" help="How much the quest matters in its story; it sets the XP to Blizzard's amount for that step at the quest's level. Hover the box for how Blizzard rated quests like this one.">
          <span className="row" title={`Blizzard's ${like.what}: ${R.top(like)}`}>
            <Choice
              value={v.step}
              options={R.STEPS.map(([, hover], s) => ({ value: s, label: `${R.stepName(s)} · ${R.xp(t, v.level, s) ?? 0} XP`, hover }))}
              onChange={(s) => setV((o) => ({ ...o, step: s, picked: true }))}
            />
          </span>
        </FieldRow>
        <FieldRow name="Money" help="Money for turning it in, as a multiple of what Blizzard's quests of this level usually gave. Hover the box for how often Blizzard gave money for quests like this.">
          <span className="row" title={`Blizzard gave money in ${Math.round((like.money * 100) / Math.max(1, like.quests))}% of ${like.what}`}>
            <Choice
              value={v.money}
              options={R.MONEY.map(([name], k) => ({ value: k, label: k === 0 ? "None" : `${name} · ${moneyText(R.money(t, v.level, k) ?? 0)}` }))}
              onChange={(k) => setV((o) => ({ ...o, money: k, picked: true }))}
            />
          </span>
        </FieldRow>
        {v.rep ? (
          <FieldRow name="Reputation" help="Reputation with a faction for turning it in.">
            <span className="row">
              <IdBox value={v.rep[0]} lookup={st.dbc.factions} onChange={(x) => set("rep", [x, v.rep![1]])} />
              +
              <NumberBox width={80} value={v.rep[1]} min={-100000} max={100000} onChange={(x) => set("rep", [v.rep![0], x])} />
              <button className="icon" title="Remove the reputation reward" onClick={() => set("rep", null)}>
                🗑
              </button>
            </span>
          </FieldRow>
        ) : (
          <FieldRow name="Reputation" help="Reputation with a faction for turning it in.">
            <button className="small" title="Give reputation with a faction" onClick={() => set("rep", [0, 0])}>
              + Add a reputation reward
            </button>
          </FieldRow>
        )}
      </div>
      <PairsBox
        title="Choose one of"
        help="Items the player picks one of when turning it in (up to 6)."
        what={{ heading: "Item", help: "An item to choose.", fill: true }}
        lookup={st.items}
        max={6}
        list={v.choice}
        set={(l) => set("choice", l)}
      />
      <PairsBox
        title="Always given"
        help="Items every player gets for turning it in (up to 4)."
        what={{ heading: "Item", help: "The item given.", fill: true }}
        lookup={st.items}
        max={4}
        list={v.fixed}
        set={(l) => set("fixed", l)}
      />
    </div>,
    // Review
    <div key="5">
      <div className="review">
        {(
          [
            ["Quest", `${v.title.trim()} (${id ?? "?"})`],
            ["Level", `${v.level}, from level ${v.min}`],
            ["Side", ["Both", "Alliance", "Horde"][v.side]],
            ["Zone or category", zoneLookup.name(Math.abs(v.zone)) ?? "none"],
            ["Given by", `${v.giver.object ? "object" : "NPC"} ${whoName(v.giver)} (${v.giver.id})`],
            ["Taken back by", `${ender.object ? "object" : "NPC"} ${whoName(ender)} (${ender.id})`],
            ["Kill", list(v.kills, st.creatures)],
            ["Collect", list(v.items, st.items)],
            ["Objectives", v.objectives],
            ["XP and money", `${xp} XP, ${money > 0 ? moneyText(money) : "no money"}`],
            ["Choose one of", list(v.choice, st.items)],
            ["Always given", list(v.fixed, st.items)],
            ["Reputation", v.rep && v.rep[0] > 0 ? `${v.rep[1] >= 0 ? "+" : ""}${v.rep[1]} ${st.dbc.factions.name(v.rep[0]) ?? "?"}` : ""],
          ] as [string, string][]
        )
          .filter(([k, x]) => x !== "" || k === "Objectives")
          .map(([k, x]) => (
            <div className="review-line" key={k}>
              <span className="strong">{k}</span>
              <span>{x || "none"}</span>
            </div>
          ))}
      </div>
      <div className="weak pad">
        {`Written to the sandbox as one history entry, "Add quest ${v.title.trim()} (${id ?? "?"})": its quest row (patch 0, so every patch has it) and who gives and takes it${v.makeGiver && lacking.length > 0 ? ", plus the quest-giver flag where it's missing" : ""}. Undo removes all of it. The quest editor opens it afterwards.`}
      </div>
    </div>,
  ];

  const here = blocker(at);
  const last = at === WIZARD_STEPS.length - 1;
  // Create checks every step: the first one still blocked says why.
  const any = WIZARD_STEPS.map((_, s) => blocker(s)).find((b) => b) ?? null;
  return (
    <Modal title="New quest" width={720} onClose={p.onClose}>
      <div className="tabs">
        {WIZARD_STEPS.map((name, s) => (
          <button key={name} className={s === at ? "tab on" : "tab"} disabled={s > reached} title={s > reached ? "Fill in the steps before it first" : undefined} onClick={() => go(s)}>
            {`${s + 1}. ${name}`}
          </button>
        ))}
      </div>
      <div className="wizard-page scroll">{page[at]}</div>
      <div className="hline" />
      <div className="row">
        <button title="Close without adding anything" onClick={p.onClose}>
          Cancel
        </button>
        {error && <span className="red">{error}</span>}
        <span className="grow" />
        {(last ? any : here) && <span className="weak">{last ? any : here}</span>}
        {at > 0 && <button onClick={() => go(at - 1)}>⏴ Back</button>}
        {last ? (
          <button disabled={!!any || adding || !p.app.sandbox} title={adding ? "Adding…" : !p.app.sandbox ? NEEDS_SANDBOX : (any ?? "Add it to the sandbox as one history entry")} onClick={() => void create()}>
            ✚ Create quest
          </button>
        ) : (
          <button disabled={!!here} title={here ?? undefined} onClick={() => go(at + 1)}>
            Next ⏵
          </button>
        )}
      </div>
    </Modal>
  );
}

// ── The window ──────────────────────────────────────────────────────────────────────────

export const QuestEditor = defineEditor<Extra, Catalog, Names, State>({
  window: "quests",
  key: "quest",
  names,
  items: (n) => n.list,
  useState() {
    const dbc = useDbcNames();
    const creatures = useCreatureNames();
    const items = useItemNames();
    return useMemo(() => ({ dbc, creatures, items }), [dbc, creatures, items]);
  },
  spec,
});
