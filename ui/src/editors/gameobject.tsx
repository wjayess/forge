// Gameobjects (the bar): a gameobject (its gameobject_template patch rows and its translated
// name), with its loot table, gossip menu and lock edited in place, and the quests it starts
// and ends (read only). What data0 … data23 mean depends on its type: forge sends every
// type's settings (src/go_types.rs), and Interactions draws the type's from that data. forge's
// side is src/web/gameobject.rs.

import { ReactNode, useEffect, useMemo, useState } from "react";
import { call } from "../bridge";
import { float, fromWire, int, Row, rows, rowsMut, setInt, text } from "../data/record";
import {
  DbcNames,
  FactionNames,
  LockNames,
  useCreatureNames,
  useDbcNames,
  useFactionNames,
  useGoDisplayNames,
  useItemNames,
  useListNames,
  useLockNames,
  useQuestNames,
} from "../data/names";
import { defineEditor } from "../editor/define";
import { Translations } from "../editor/translations";
import type { Ctx, EditorSpec, FieldSpec, Loaded, RowCtx, SectionSpec, WizardProps } from "../editor/spec";
import { Copy, EditMark } from "../kit/basics";
import { Check, Choice, IdBox, Lookup, MoneyBox, NextFreeId, NumberBox, Option, Tags, TextBox } from "../kit/boxes";
import { FieldRow, ListItem } from "../kit/layout";
import { ask, Modal, openWindow } from "../kit/windows";
import { GossipBox } from "../lists/gossip";
import { lockAttachment, LockBox } from "../lists/lock";
import { Host, listsAttachment, LootBox } from "../lists/loot";

const T = "gameobject_template";
const LOCALES = "locales_gameobject";
const QUEST_ONLY = 0x4;

// ── What forge sends ────────────────────────────────────────────────────────────────────

/** One of a type's settings: [data column number, label, kind, help, rare]. */
type TypeField = [number, string, string, string, boolean];
type TypeInfo = { type: number; name: string; about: string; fields: TypeField[]; loot: string | null; gossip: string | null };
type Catalog = {
  /** entry, name, type, model */
  objects: [number, string, number, number][];
  types: { types: TypeInfo[]; flags: [number, string][]; flag_help: string };
};
type Extra = {
  patch: number;
  effective: number | null;
  starts: number[];
  ends: number[];
  /** event_scripts steps by id (read only). */
  scripts: Record<string, string[]>;
  /** What makes a "Quest only" object usable: its loot tables' quest drops, the quests with it
   *  as a "use object" objective. */
  quest_use: { loot: Record<string, [number, string][]>; objective_of: number[] };
};
type C = Ctx<Extra>;

function names(cat: Catalog | undefined) {
  const types = cat?.types.types ?? [];
  const byType = new Map(types.map((t) => [t.type, t]));
  const typeName = (t: number) => byType.get(t)?.name ?? `type ${t}`;
  const objects = cat?.objects ?? [];
  const list: ListItem[] = objects.map(([id, n, t]) => ({ id, text: n || "(unnamed)", lc: n.toLowerCase(), more: typeName(t) }));
  return {
    types,
    byType,
    typeName,
    typeOptions: types.map((t) => ({ value: t.type, label: t.name, hover: t.about })) as Option[],
    flags: cat?.types.flags ?? [],
    flagHelp: cat?.types.flag_help ?? "",
    list,
    objects: new Lookup(objects.map(([id, n]) => [id, n])),
  };
}
type Names = ReturnType<typeof names>;

/** The names the editor shows besides its own catalog. */
type State = {
  dbc: DbcNames;
  quests: Lookup;
  creatures: Lookup;
  items: Lookup;
  locks: LockNames;
  factions: FactionNames;
  displays: Lookup;
  listNames: Map<string, string>;
};

// ── Rules ───────────────────────────────────────────────────────────────────────────────

const row = (c: C) => c.rowOf(T)?.row ?? null;
const typeOf = (c: C) => int(row(c) ?? {}, "type");
const setRow = (c: C, fn: (r: Row) => void) =>
  c.change((d) => {
    const r = rowsMut(d, T)[c.at];
    if (r) fn(r);
  });
const data = (k: number) => `data${k}`;

const openQuest = (c: C, id: number) => c.leaveTo(() => void openWindow("quests", { id }));
const openItem = (c: C, id: number) => c.leaveTo(() => void openWindow("items", { id }));

/** What the loot and gossip boxes need from this editor. */
function host(c: C, st: State): Host {
  return {
    c,
    me: { kind: "object", id: c.loaded.id },
    name: text(row(c) ?? {}, "name") || `gameobject ${c.loaded.id}`,
    noun: "object",
    items: st.items,
    openItem: (id) => openItem(c, id),
    listNames: st.listNames,
  };
}

/** The column its type keeps its lock in, if it has one. */
const lockColumn = (n: Names) => (c: C) => {
  const f = n.byType.get(typeOf(c))?.fields.find((x) => x[2] === "lock");
  return f ? data(f[0]) : null;
};

/** A new type with settings set: they're cleared, after asking (they'd mean something else). */
async function changeType(c: C, n: Names, to: number) {
  const r = row(c);
  if (!r || to === int(r, "type")) return;
  const now = n.byType.get(int(r, "type"));
  const set = [...Array(24).keys()].filter((k) => int(r, data(k)) !== 0);
  if (set.length > 0) {
    const lines = set.map((k) => `${now?.fields.find((f) => f[0] === k)?.[1] ?? data(k)}: ${int(r, data(k))}`);
    const pick = await ask({
      title: "Change the type?",
      body: (
        <span title={lines.join("\n")}>
          {`Its ${set.length} type value${set.length === 1 ? "" : "s"} will be cleared: for a ${n.typeName(to)} they mean something else.`}
        </span>
      ),
      esc: "keep",
      buttons: [
        { key: "make", label: `Make it a ${n.typeName(to)}`, white: true },
        { key: "keep", label: "Keep the type" },
      ],
    });
    if (pick !== "make") return;
  }
  // Its loot, gossip and lock were the old type's: the new type's are read afresh.
  c.setSide("lists", () => undefined);
  c.setSide("lock", () => undefined);
  setRow(c, (x) => {
    setInt(x, "type", to);
    for (let k = 0; k < 24; k++) setInt(x, data(k), 0);
  });
}

// ── General ─────────────────────────────────────────────────────────────────────────────

function Faction({ c, st }: { c: RowCtx<Extra>; st: State }) {
  const f = int(c.row, "faction");
  const [word, color] = st.factions.reaction.get(f) ?? ["Friendly", undefined];
  return (
    <span className="row">
      <IdBox value={f} lookup={st.factions.lookup} onChange={(v) => c.setRow((r) => setInt(r, "faction", v))} />
      {f === 0 ? <span className="weak">• A wild object</span> : <span style={{ color }}>{`• ${word}`}</span>}
    </span>
  );
}

// ── Interactions ────────────────────────────────────────────────────────────────────────

/** Kept in their own boxes: the loot table (the Loot tab), the gossip menu and the lock (under
 *  the settings). */
const OWN_BOX = new Set(["loot", "gossip", "lock"]);
const I32: [number, number] = [-2147483648, 2147483647];
const U31: [number, number] = [0, 2147483647];

/** One of a type's settings, drawn by its kind. */
function setting([k, label, kind, help, rare]: TypeField, st: State, n: Names): FieldSpec<Extra> {
  const col = data(k);
  const draw = (c: RowCtx<Extra>): ReactNode => {
    const v = int(c.row, col);
    const set = (x: number) => c.setRow((r) => setInt(r, col, x));
    switch (kind) {
      case "bool":
        return <Check value={v !== 0} onChange={(on) => set(on ? 1 : 0)} />;
      case "spell":
        return <IdBox value={v} lookup={st.dbc.spells} onChange={set} />;
      case "quest":
        return (
          <span className="row">
            <IdBox value={v} lookup={st.quests} onChange={set} />
            {v > 0 && <EditMark hover="Open it in the quest editor" onClick={() => openQuest(c, v)} />}
          </span>
        );
      case "object":
        return (
          <span className="row">
            <IdBox value={v} lookup={n.objects} onChange={set} />
            {v > 0 && <EditMark hover="Open it in the gameobject editor" onClick={() => c.open(v)} />}
          </span>
        );
      case "creature":
        return (
          <span className="row">
            <IdBox value={v} lookup={st.creatures} onChange={set} />
            {v > 0 && <EditMark hover="Open it in the creature editor" onClick={() => c.leaveTo(() => void openWindow("creatures", { id: v }))} />}
          </span>
        );
      case "autoclose":
        // Stored as seconds × 0x10000.
        return (
          <span className="row">
            <NumberBox decimal value={Math.round((v / 65536) * 10) / 10} min={0} max={32767} onChange={(s) => set(Math.round(s * 65536))} />
            <span>s</span>
          </span>
        );
      case "event": {
        const steps = c.loaded.scripts[v];
        return (
          <span className="row">
            <NumberBox value={v} min={U31[0]} max={U31[1]} onChange={set} />
            {v > 0 &&
              (steps ? (
                <span className="weak" title={`event_scripts ${v} (read only):\n${steps.join("\n")}`}>
                  {steps.length === 1 ? "1 step" : `${steps.length} steps`}
                </span>
              ) : (
                <span className="weak">no steps read</span>
              ))}
          </span>
        );
      }
      case "secs":
      case "yd":
        return (
          <span className="row">
            <NumberBox value={v} min={U31[0]} max={U31[1]} onChange={set} />
            <span>{kind === "secs" ? "s" : "yd"}</span>
          </span>
        );
      default:
        return (
          <span className="row">
            <NumberBox value={v} min={I32[0]} max={I32[1]} onChange={set} />
            {kind !== "num" && v !== 0 && <Copy text={String(v)} />}
          </span>
        );
    }
  };
  return { kind: "custom", label, help: `${help}\n\nStored in ${col}.`, rare, draw };
}

/** Interactions: one section per type (shown for the record's), its settings as fields; its
 *  lock and gossip menu as boxes under them. */
function interactions(n: Names, st: State): SectionSpec<Extra>[] {
  const help = "The type's own settings (data0 … data23 in the table: what each means depends on the type).";
  const out: SectionSpec<Extra>[] = n.types.map((t) => {
    const fields = t.fields.filter((f) => !OWN_BOX.has(f[2]));
    const lock = t.fields.find((f) => f[2] === "lock");
    const lockHelp = lock ? `${lock[3]}. Custom = a lock only it uses (empty = no lock); Shared… = a lock other objects or items use too (a change asks whether it's for all of them). Stored in ${data(lock[0])}.` : "";
    return {
      title: "Interactions",
      help,
      table: T,
      when: (c) => typeOf(c) === t.type,
      fields: fields.map((f) => setting(f, st, n)),
      before: fields.length === 0 && !lock && !t.gossip ? () => <div className="weak">{`A ${t.name.toLowerCase()} has no settings of its own.`}</div> : undefined,
      after: (c) => {
        const ref = c.rowOf(T);
        if (!ref) return null;
        return (
          <>
            {lock && (
              <LockBox
                c={c}
                me={{ kind: "object", id: c.loaded.id }}
                name={text(ref.row, "name")}
                row={ref.row}
                column={data(lock[0])}
                setColumn={(id) => setRow(c, (r) => setInt(r, data(lock[0]), id))}
                types={st.locks.types}
                locks={st.locks.locks}
                items={st.items}
                openItem={(id) => openItem(c, id)}
                help={lockHelp}
              />
            )}
            {t.gossip && <GossipBox h={host(c, st)} column={t.gossip} row={ref.row} setColumn={(id) => setRow(c, (r) => setInt(r, t.gossip!, id))} />}
          </>
        );
      },
      find: [...(lock ? ["Lock"] : []), ...(t.gossip ? ["Gossip"] : [])],
    };
  });
  out.push({
    title: "Interactions",
    help,
    when: (c) => !n.byType.has(typeOf(c)),
    before: (c) => <div className="weak">{`forge doesn't know what a type ${typeOf(c)} object's settings mean (Advanced has them).`}</div>,
  });
  return out;
}

// ── Loot ────────────────────────────────────────────────────────────────────────────────

function Loot({ c, n, st }: { c: C; n: Names; st: State }) {
  const ref = c.rowOf(T);
  if (!ref) return null;
  const r = ref.row;
  const t = n.byType.get(int(r, "type"));
  if (!t?.loot) {
    return <div className="weak">{`A ${n.typeName(int(r, "type")).toLowerCase()} has no loot (only chests, fishing nodes and fishing holes do).`}</div>;
  }
  const col = t.loot;
  const max = (k: string) => c.loaded.record.limits[`${T}.${k}`]?.[1];
  return (
    <>
      <LootBox
        h={host(c, st)}
        kind="go_loot"
        column={col}
        title="Loot table"
        help="What opening it gives (gameobject_loot_template): a chest's, a node's or a fishing pool's contents. Custom = its own table; Shared… = a table other objects use too (a change asks whether it's for all of them)."
        row={r}
        setColumn={(id) => setRow(c, (x) => setInt(x, col, id))}
      />
      {t.type === 3 && (
        <div className="grid">
          <FieldRow name="Gold" help="Money in the chest, picked at random between the two amounts each time it fills.">
            <span className="row wrap">
              <MoneyBox value={int(r, "mingold")} max={max("mingold")} onChange={(v) => setRow(c, (x) => setInt(x, "mingold", v))} />
              to
              <MoneyBox value={int(r, "maxgold")} max={max("maxgold")} onChange={(v) => setRow(c, (x) => setInt(x, "maxgold", Math.max(v, int(x, "mingold"))))} />
            </span>
          </FieldRow>
        </div>
      )}
    </>
  );
}

// ── Quests ──────────────────────────────────────────────────────────────────────────────

/** What makes a "Quest only" object usable for a player, as the server decides it
 *  (`GameObject::ActivateToQuest`), or a warning when nothing does. */
function QuestOnly({ c, n, st }: { c: C; n: Names; st: State }) {
  const r = row(c);
  if (!r) return null;
  const t = int(r, "type");
  const quest = (id: number) => (st.quests.name(id) ? `${st.quests.name(id)} (${id})` : `quest ${id}`);
  if (![2, 3, 5, 8, 10].includes(t)) {
    return <div className="amber">{`The server never makes a ${n.typeName(t).toLowerCase()} usable for a quest: only a script can.`}</div>;
  }
  const why: string[] = [];
  let drops: [number, string][] = [];
  if (t === 3) {
    const needs = int(r, "data8");
    if (needs > 0) why.push(`on ${quest(needs)} (its Needs quest)`);
    const loot = int(r, "data1");
    if (loot > 0) {
      const items = c.loaded.quest_use.loot[loot];
      if (items) {
        why.push(...items.map(([i, nm]) => `${nm} (${i}), a quest drop in its loot`));
        drops = items;
      } else why.push(`a quest drop in loot table ${loot}, if it has one (checked when it's saved)`);
    }
  }
  if (t === 2 && (c.loaded.starts.length > 0 || c.loaded.ends.length > 0)) why.push("to take or turn in its quests");
  why.push(...c.loaded.quest_use.objective_of.map((id) => `for ${quest(id)}'s objective`));
  if (why.length === 0) {
    const script = text(r, "script_name").trim() !== "";
    return <div className="amber">{script ? "Nothing makes it usable: no player can use it, unless its script does." : "Nothing makes it usable: no player can use it."}</div>;
  }
  return (
    <>
      <div className="weak">{`Usable by players who need it: ${why.join("; ")}`}</div>
      {drops.length > 0 && (
        <span className="row wrap">
          {drops.map(([i, nm]) => (
            <span key={i} className="row nowrap">
              {nm}
              <EditMark hover="Open it in the item editor" onClick={() => openItem(c, i)} />
            </span>
          ))}
        </span>
      )}
    </>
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
      {starts.map((q) => line("Starts", "A quest players pick up by using this object.", q))}
      {ends.map((q) => line("Ends", "A quest players turn in at this object.", q))}
    </div>
  );
}

// ── The spec ────────────────────────────────────────────────────────────────────────────

function spec(n: Names, st: State): Omit<EditorSpec<Extra>, "key"> {
  return {
    title: "Gameobject editor",
    noun: "gameobject",
    plural: "gameobjects",
    patches: { table: T, effective: (l) => l.effective ?? 0 },
    attachments: [listsAttachment<Extra>("object"), lockAttachment<Extra>("object", lockColumn(n))],
    canDelete: true,
    spawns: "gameobject",
    newHover: "Make a gameobject step by step",
    tabs: [
      {
        name: "General",
        sections: [
          {
            title: "General",
            table: T,
            fields: [
              { kind: "text", col: "name", label: "Name", help: "What players see over it and in its tooltip." },
              {
                kind: "custom",
                label: "Type",
                help: "What kind of object it is. The type decides what it does when used and what its settings (Interactions) mean: a Door opens, a Chest is looted, a Goober casts a spell or starts an event, a Trap fires at whoever comes near. Changing it clears the settings (after asking).\n\nHover a type in the list for a line on it.",
                draw: (c) => <Choice value={int(c.row, "type")} options={n.typeOptions} onChange={(v) => void changeType(c, n, v)} />,
              },
              {
                kind: "id",
                col: "displayId",
                label: "Model",
                help: "Its model: a GameObjectDisplayInfo.dbc id, shown as the model file and the first object using it.",
                lookup: st.displays,
              },
              { kind: "decimal", col: "size", label: "Size", help: "How big it's drawn: 1 = the model's own size, 2 = twice as big." },
              {
                kind: "custom",
                label: "Faction",
                help: "Whose side it's on (a faction template). Mostly matters for traps and battleground objects: 0 is a wild object, hostile to everyone, so its traps hit anyone. Chests, herbs, doors and quest objects are used the same either way.",
                draw: (c) => <Faction c={c} st={st} />,
              },
              {
                kind: "custom",
                label: "Flags",
                help: n.flagHelp,
                draw: (c) => <Tags value={int(c.row, "flags")} bits={n.flags} onChange={(v) => c.setRow((r) => setInt(r, "flags", v))} />,
              },
              { kind: "text", col: "icon", rare: true, label: "Cursor", help: 'The cursor shown when hovering it (e.g. "Point", "Pickup", "Gunner"); empty = the type\'s own.' },
              { kind: "text", col: "script_name", rare: true, label: "Script", help: "A C++ script in the server that runs it (ScriptName); empty = none. Only names the server knows do anything." },
            ],
          },
          {
            title: "Translations",
            help: "Its name in the other clients' languages",
            before: (c) => <Translations c={c} table={LOCALES} fields={[["name", "Name", "Its name in the picked language, for players whose client uses it. Empty = the English name."]]} />,
            find: ["Translations"],
          },
        ],
      },
      { name: "Interactions", sections: interactions(n, st) },
      {
        name: "Loot",
        sections: [{ title: "Loot", before: (c) => <Loot c={c} n={n} st={st} />, find: ["Loot", "Gold"] }],
      },
      {
        name: "Quests",
        sections: [
          {
            title: "Quest only",
            help: "Its Quest only flag (General › Flags): players can use it only while a quest needs it.",
            when: (c) => (int(row(c) ?? {}, "flags") & QUEST_ONLY) !== 0,
            before: (c) => <QuestOnly c={c} n={n} st={st} />,
            find: ["Quest only"],
          },
          {
            title: "Quests",
            help: "Change who starts and ends a quest in the quest editor.",
            before: (c) => <Quests c={c} st={st} />,
            find: ["Starts quests", "Ends quests"],
          },
        ],
      },
      {
        name: "Advanced",
        advanced: [{ table: T, title: "Every column", fixed: ["entry", "patch"], money: ["mingold", "maxgold"] }],
      },
    ],

    parse: (raw): Loaded<Extra> => ({ ...raw, record: fromWire(raw.record) }),
    name: (c) => text(row(c) ?? {}, "name"),
    summary: (c) => {
      const r = row(c);
      if (!r) return [];
      const out = [{ text: n.typeName(int(r, "type")), tab: "Interactions" }];
      if ((int(r, "flags") & QUEST_ONLY) !== 0) out.push({ text: "Quest only", tab: "Quests" });
      return out;
    },
    blocker: (c) => {
      const r = row(c);
      if (!r) return null;
      if (text(r, "name").trim() === "") return "It needs a name";
      if (int(r, "displayId") === 0) return "It needs a model (a display under General)";
      return null;
    },
    label: (c) => `Edit gameobject ${text(row(c) ?? {}, "name")} (${c.loaded.id})`,
    wizard: (p) => <NewGameobject {...p} n={n} st={st} />,
  };
}

// ── ✚ New gameobject ────────────────────────────────────────────────────────────────────

/** A new gameobject: name, type, model, size, faction; starts from the open object's type,
 *  model, size and faction (else the selected gameobject's model). */
function NewGameobject(p: WizardProps & { n: Names; st: State }) {
  const { n, st } = p;
  const from = p.open as Loaded<Extra> | null;
  const src = from ? rows(from.record, T)[from.effective ?? 0] : undefined;
  const picked = p.app.selection?.kind === "gameobject" ? p.app.selection : null;
  const [v, setV] = useState(() => ({
    name: "",
    type: src ? int(src, "type") : 5,
    display: src ? int(src, "displayId") : (picked?.display ?? 0),
    size: src ? float(src, "size") : 1,
    faction: src ? int(src, "faction") : 0,
  }));
  const [id, setId] = useState<number | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [adding, setAdding] = useState(false);
  useEffect(() => {
    void call<number>("gameobject.next_id").then(setId, () => {});
  }, []);
  const set = (k: keyof typeof v, x: number | string) => setV((o) => ({ ...o, [k]: x }));
  const blocker = v.name.trim() === "" ? "Give it a name" : v.display === 0 ? "Pick its model" : v.size <= 0 ? "Its size must be more than 0" : id === null ? "Waiting for a free id…" : null;
  const create = async () => {
    setError(null);
    setAdding(true);
    try {
      p.onDone(await call<number>("gameobject.add", v));
    } catch (e) {
      setError((e as Error).message);
      setAdding(false);
    }
  };
  const started = src ? `Started from ${text(src, "name")} (${p.openId}): its type, model, size and faction` : picked ? `Model from ${picked.name}, selected in the world` : null;
  return (
    <Modal title="New gameobject" width={640} onClose={p.onClose}>
      <div className="hline" />
      <div className="grid">
        <FieldRow name="Name" help="What players see over it and in its tooltip.">
          <TextBox value={v.name} onChange={(x) => set("name", x)} />
        </FieldRow>
        <FieldRow name="Type" help="What kind of object it is: a chest is looted, a door opens, a goober casts a spell. Its settings are set in the editor afterwards.">
          <Choice value={v.type} options={n.typeOptions} onChange={(x) => set("type", x)} />
        </FieldRow>
        <FieldRow name="Model" help="How it looks: a GameObjectDisplayInfo.dbc id." under={started ? <span className="weak">{started}</span> : undefined}>
          <IdBox value={v.display} lookup={st.displays} onChange={(x) => set("display", x)} />
        </FieldRow>
        <FieldRow name="Size" help="How big it's drawn: 1 = the model's own size.">
          <NumberBox decimal value={v.size} min={0} max={100} onChange={(x) => set("size", x)} />
        </FieldRow>
        <FieldRow name="Faction" help="Whose side it's on; 0 = a wild object (hostile to everyone: its traps hit anyone).">
          <IdBox value={v.faction} lookup={st.factions.lookup} onChange={(x) => set("faction", x)} />
        </FieldRow>
        <FieldRow name="Id" help="Its entry: the next free one, taken again when it's created.">
          <NextFreeId id={id} />
        </FieldRow>
      </div>
      <div className="weak pad">What it does (its type's settings), loot and quests are set in the editor afterwards.</div>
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
          ✚ Create gameobject
        </button>
      </div>
    </Modal>
  );
}

// ── The window ──────────────────────────────────────────────────────────────────────────

export const GameobjectEditor = defineEditor<Extra, Catalog, Names, State>({
  window: "gameobjects",
  key: "gameobject",
  names,
  items: (n) => n.list,
  useState() {
    const dbc = useDbcNames();
    const quests = useQuestNames();
    const creatures = useCreatureNames();
    const items = useItemNames();
    const locks = useLockNames();
    const factions = useFactionNames();
    const displays = useGoDisplayNames();
    const listNames = useListNames();
    return useMemo(
      () => ({ dbc, quests, creatures, items, locks, factions, displays, listNames }),
      [dbc, quests, creatures, items, locks, factions, displays, listNames],
    );
  },
  spec,
});
