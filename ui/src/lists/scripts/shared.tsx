// What every part of the script box uses: what forge says a step can do (the commands, who a
// step acts on, the step flags, the option lists: `script.commands`, read once), a script as
// the record's side keeps it, reading one, handing out ids for new ones, and the attachment
// that saves them with the record.
//
// A script is the steps of one `*_scripts` table that share an id (src/records/scripts/). The
// record names it by id in a column (an AI event's action, a quest's StartScript…); the box
// edits its steps and Save writes them with the record. The record's side keeps every script
// read for it under "scripts", by table and id.

import { useEffect, useMemo, useState } from "react";
import { call } from "../../bridge";
import { fromWire, int, RecordData, rows, same, toWire, WireRecord } from "../../data/record";
import { useCreatureDisplayNames, useCreatureNames, useDbcNames, useFactionNames, useItemNames, useQuestNames, useWorldNames } from "../../data/names";
import { TARGETS } from "../../data/targets";
import { AppState, useTopic } from "../../bridge";
import { useConditions } from "../../data/conditions";
import type { Attachment, Ctx } from "../../editor/spec";
import { Lookup } from "../../kit/boxes";
import type { Target as Opens } from "../../kit/opener";
import { notify } from "../../kit/toasts";
import { type Me, useListLookup } from "../attached";

/** The Say command: its text values are broadcast texts, picked as its Lines. */
export const SAY = 0;
/** The columns a Say step's lines are in. */
export const SAY_LINES = ["dataint", "dataint2", "dataint3", "dataint4"];

// ── What a step can do ─────────────────────────────────────────────────────────────────────

/** One value a command reads: its column, label, kind (src/records/scripts/commands.rs) and ?. */
export type Field = [column: string, label: string, kind: string, help: string];
/** Up to four ids of one kind, each with its chance ([id column, chance column] per slot, in
 *  order): one of them is picked by chance. Shown as a list box of the slots in use. */
export type Slots = { kind: string; help: string; columns: [string, string][] };
export type Command = { id: number; name: string; help: string; target: boolean; fields: Field[]; slots: Slots | null };
/** Who a step acts on: its value, name, and what its two values mean ([label, kind], "" = unused). */
export type Target = { id: number; name: string; params: [[string, string], [string, string]] };
/** A script table: its name, what it is called, its ?, whether its steps can wait. */
export type Table = { table: string; title: string; help: string; delays: boolean };
export type Commands = {
  commands: Command[];
  targets: Target[];
  flags: [number, string][];
  options: Record<string, [number, string][]>;
  tables: Table[];
};

type RawCommands = {
  commands: [number, string, string, boolean, Field[], Slots | null][];
  targets: [number, string, [string, string], [string, string]][];
  flags: [number, string][];
  options: Record<string, [number, string][]>;
  tables: [string, string, string, boolean][];
};

/** Read once, kept for every box (and the attachment's blocker). */
let commands: Commands | null = null;
let reading: Promise<Commands> | null = null;

/** What a step can do, read from forge once (null until it has come). */
export function useCommands(): Commands | null {
  const [got, setGot] = useState(commands);
  useEffect(() => {
    if (got) return;
    reading ??= call<RawCommands>("script.commands", {}).then((r) => {
      commands = {
        commands: r.commands.map(([id, name, help, target, fields, slots]) => ({ id, name, help, target, fields, slots })),
        targets: r.targets.map(([id, name, a, b]) => ({ id, name, params: [a, b] })),
        flags: r.flags,
        options: r.options,
        tables: r.tables.map(([table, title, help, delays]) => ({ table, title, help, delays })),
      };
      return commands;
    });
    reading.then(setGot, (e: Error) => notify(`Reading what script steps can do: ${e.message}`));
  }, [got]);
  return got;
}

/** Every broadcast text: the lookup a Say step's lines pick from (✏ and "✚ New text…" open
 *  the Texts editor), and how each is said (its `chat_type`). */
export type Texts = { lookup: Lookup; chat: Map<number, number> };

/** The texts as last read (`script.texts`), and the history they were read at. */
let texts: { at: number; read: Promise<Texts> } | null = null;

/** Every broadcast text (null until read), read again when the history moves (the Texts
 *  editor changes them). Every box shares one read. */
export function useTexts(history: number): Texts | null {
  const [got, setGot] = useState<{ at: number; all: Texts } | null>(null);
  useEffect(() => {
    if (got?.at === history) return;
    if (texts?.at !== history)
      texts = {
        at: history,
        read: call<[number, string, number][]>("script.texts", {}).then((all) => ({
          lookup: new Lookup(all.map(([id, words]) => [id, words]), TARGETS.text),
          chat: new Map(all.map(([id, , chat]) => [id, chat])),
        })),
      };
    let live = true;
    texts.read.then(
      (all) => live && setGot({ at: history, all }),
      (e: Error) => notify(`Reading the texts: ${e.message}`),
    );
    return () => void (live = false);
  }, [history, got]);
  return got?.all ?? null;
}

/** The names a step's id values are looked up in, by kind. */
export type ScriptNames = Record<string, Lookup>;

const GENERIC = "generic_scripts";

/** The generic scripts (`script.index`), read again when the history moves: [id, name]. */
function useGenericScripts(history: number): [number, string][] {
  const [got, setGot] = useState<{ at: number; all: [number, string][] } | null>(null);
  useEffect(() => {
    if (got?.at === history) return;
    let live = true;
    call<[number, number, string, number, string][]>("script.index", { table: GENERIC }).then(
      (all) => live && setGot({ at: history, all: all.map(([id, , note, , first]) => [id, note || first || "(no note)"]) }),
      (e: Error) => notify(`Reading the generic scripts: ${e.message}`),
    );
    return () => void (live = false);
  }, [history, got]);
  return got?.all ?? [];
}

/** A generic script id's ✏ opens it in the Scripts window (its key: the table's place in
 *  forge's list of tables, then the id) and ✚ New makes one there. */
function genericTarget(cmds: Commands | null): Opens {
  const at = cmds?.tables.findIndex((t) => t.table === GENERIC) ?? -1;
  if (at < 0) return { thing: "script" };
  return { window: "scripts", thing: "script", props: (id) => ({ id: (at + 1) * 100_000_000 + id }) };
}

/** Every name a step may show (each topic is followed while a script box is open). */
export function useScriptNames(): ScriptNames {
  const dbc = useDbcNames();
  const creatures = useCreatureNames();
  const quests = useQuestNames();
  const items = useItemNames();
  const factions = useFactionNames();
  const displays = useCreatureDisplayNames();
  const objects = useTopic<[number, string][]>("names.objects");
  const history = useTopic<AppState>("app")?.history ?? 0;
  const cmds = useCommands();
  const generic = useGenericScripts(history);
  const spellLists = useListLookup("spells", TARGETS.spellList, (l) => `${l.rows} spells`);
  const texts = useTexts(history);
  const conds = useConditions();
  const world = useWorldNames();
  const menus = useListLookup("gossip", TARGETS.gossipMenu, (m) => `Menu ${m.id}`);
  return useMemo(
    () => ({
      spell: dbc.spells,
      creature: creatures,
      quest: quests,
      item: items,
      faction: factions.lookup,
      display: displays.lookup,
      emote: dbc.emotes,
      object: new Lookup(objects ?? [], TARGETS.gameobject),
      script: new Lookup(generic, genericTarget(cmds)),
      area: dbc.zones,
      map: dbc.maps,
      sound: dbc.sounds,
      taxi_path: dbc.taxiPaths,
      game_event: world.events,
      gossip_menu: menus,
      spell_list: spellLists,
      text: texts?.lookup ?? new Lookup([], TARGETS.text),
      condition: conds?.lookup ?? new Lookup([], TARGETS.condition),
    }),
    [dbc, creatures, quests, items, factions, displays, objects, generic, cmds, spellLists, texts, conds, world, menus],
  );
}

// ── A script in the record's side ──────────────────────────────────────────────────────────

/** A script as forge reads it (`script.read`). */
type Raw = { table: string; id: number; record: WireRecord; users: [string, number, string][] };

/** One script read for the record: as read, as edited, who runs it. */
export type Script = {
  table: string;
  id: number;
  read: RecordData;
  edit: RecordData;
  /** What runs it: [what, id, a line naming it]. */
  users: [string, number, string][];
  /** Not saved yet: an id handed out for a new script, or a copy just for this record. */
  isNew: boolean;
  /** One others run too: true = change it for all of them (asked once). */
  forAll: boolean;
};

export type ScriptsSide = {
  scripts: Record<string, Script>;
  /** A box's own script, set aside when it picked a shared one (Custom puts it back), by the
   *  box's slot. */
  kept: Record<string, number>;
};

export const SIDE = "scripts";
export const keyOf = (table: string, id: number) => `${table}/${id}`;
const EMPTY: ScriptsSide = { scripts: {}, kept: {} };

export const sideOf = (c: Ctx<any>): ScriptsSide => ({ ...EMPTY, ...c.side[SIDE] });
export const update = (c: Ctx<any>, fn: (s: ScriptsSide) => ScriptsSide) => c.setSide(SIDE, (old?: ScriptsSide) => fn({ ...EMPTY, ...old }));

/** The steps of a script (as edited). */
export const steps = (s: Script) => rows(s.edit, s.table);
/** Others run it besides `me`. */
export const others = (s: Script, me: Me) => s.users.filter(([w, id]) => !(w === me.kind && id === me.id));
export const edited = (s: Script) => !same(s.read, s.edit);
/** Save writes it: changed, or new with steps. */
const pending = (s: Script) => (s.isNew ? steps(s).length > 0 : edited(s));

/** Read script `id` of `table` into the side (an id nothing has: an empty one). */
export async function readScript(c: Ctx<any>, table: string, id: number, isNew = false): Promise<Script> {
  const raw = await call<Raw>("script.read", { table, id });
  const read = fromWire(raw.record);
  const s: Script = {
    table,
    id,
    read,
    edit: structuredClone(read),
    users: raw.users,
    isNew,
    forAll: false,
  };
  update(c, (st) => ({ ...st, scripts: { ...st.scripts, [keyOf(table, id)]: s } }));
  return s;
}

/** A new script of `table`: an id no script has and none handed out for this save (`prefer`
 *  when free: VMaNGOS' habit, an AI event's first script takes the event's id), read empty. */
export async function newScript(c: Ctx<any>, table: string, prefer: number): Promise<Script> {
  const avoid = Object.values(sideOf(c).scripts)
    .filter((s) => s.table === table && s.isNew)
    .map((s) => s.id);
  const id = await call<number>("script.free", { table, prefer, avoid });
  return readScript(c, table, id, true);
}

/** Change a script in the side. */
export function setScript(c: Ctx<any>, table: string, id: number, fn: (s: Script) => Script) {
  update(c, (st) => {
    const k = keyOf(table, id);
    const s = st.scripts[k];
    return s ? { ...st, scripts: { ...st.scripts, [k]: fn(s) } } : st;
  });
}

/** Why script `id` of `table` (its rows as edited: `d`) can't be saved. */
export function stepsBlocker(table: string, id: number, d: RecordData): string | null {
  // "quest start script 176", "AI event script 44802" (an acronym keeps its capitals).
  const what = () => `${tableTitle(commands, table).replace(/^[A-Z](?=[a-z])/, (x) => x.toLowerCase())} ${id}`;
  for (const r of rows(d, table)) {
    if (int(r, "command") !== SAY) continue;
    const lines = SAY_LINES.map((x) => int(r, x));
    if (lines.every((b) => b === 0)) return `A Say step of ${what()} has no line`;
    // A line with nothing picked before one with a text.
    if (lines.some((b, k) => b === 0 && lines.slice(k + 1).some((x) => x !== 0))) return `A Say step of ${what()} has an empty line`;
  }
  return null;
}

export const tableTitle = (cmds: Commands | null, table: string) => cmds?.tables.find((t) => t.table === table)?.title ?? table;

/** The spec's attachment: the scripts edited beside the record are saved with it. */
export function scriptsAttachment<X>(): Attachment<X> {
  return {
    key: SIDE,
    dirty: (s: ScriptsSide | undefined) => !!s && Object.values(s.scripts).some(pending),
    blocker: (s: ScriptsSide | undefined) => {
      for (const x of Object.values(s?.scripts ?? {})) if (pending(x)) {
        const b = stepsBlocker(x.table, x.id, x.edit);
        if (b) return b;
      }
      return null;
    },
    args: (s: ScriptsSide | undefined) => ({
      scripts: Object.values(s?.scripts ?? {})
        .filter(pending)
        .map((x) => ({ table: x.table, id: x.id, before: toWire(x.read), after: toWire(x.edit) })),
    }),
  };
}
