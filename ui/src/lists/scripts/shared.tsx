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
import { useCreatureDisplayNames, useCreatureNames, useDbcNames, useFactionNames, useItemNames, useQuestNames } from "../../data/names";
import { TARGETS } from "../../data/targets";
import { useTopic } from "../../bridge";
import type { Attachment, Ctx } from "../../editor/spec";
import { Lookup } from "../../kit/boxes";
import { notify } from "../../kit/toasts";
import type { Me } from "../attached";

export const BROADCAST = "broadcast_text";
export const BROADCAST_LOCALES = "locales_broadcast_text";
/** The Say command: its text values are broadcast texts, edited in place. */
export const SAY = 0;

// ── What a step can do ─────────────────────────────────────────────────────────────────────

/** One value a command reads: its column, label, kind (src/records/scripts/commands.rs) and ?. */
export type Field = [column: string, label: string, kind: string, help: string];
export type Command = { id: number; name: string; help: string; target: boolean; fields: Field[] };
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
  commands: [number, string, string, boolean, Field[]][];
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
        commands: r.commands.map(([id, name, help, target, fields]) => ({ id, name, help, target, fields })),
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

/** The names a step's id values are looked up in, by kind. */
export type ScriptNames = Record<string, Lookup>;

/** Every name a step may show (each topic is followed while a script box is open). */
export function useScriptNames(): ScriptNames {
  const dbc = useDbcNames();
  const creatures = useCreatureNames();
  const quests = useQuestNames();
  const items = useItemNames();
  const factions = useFactionNames();
  const displays = useCreatureDisplayNames();
  const objects = useTopic<[number, string][]>("names.objects");
  return useMemo(
    () => ({
      spell: dbc.spells,
      creature: creatures,
      quest: quests,
      item: items,
      faction: factions.lookup,
      display: displays.lookup,
      emote: new Lookup(dbc.emotes),
      object: new Lookup(objects ?? [], TARGETS.gameobject),
    }),
    [dbc, creatures, quests, items, factions, displays, objects],
  );
}

// ── A script in the record's side ──────────────────────────────────────────────────────────

/** A script as forge reads it (`script.read`). */
type Raw = { table: string; id: number; record: WireRecord; users: [string, number, string][]; elsewhere: [number, number][]; next_broadcast: number };

/** One script read for the record: as read, as edited, who runs it. */
export type Script = {
  table: string;
  id: number;
  read: RecordData;
  edit: RecordData;
  /** What runs it: [what, id, a line naming it]. */
  users: [string, number, string][];
  /** How many places outside it show each of its texts. */
  elsewhere: Map<number, number>;
  nextBroadcast: number;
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
    elsewhere: new Map(raw.elsewhere),
    nextBroadcast: raw.next_broadcast,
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
  for (const r of rows(d, table)) {
    if (int(r, "command") === SAY && ["dataint", "dataint2", "dataint3", "dataint4"].every((x) => int(r, x) === 0)) {
      return `A Say step of ${tableTitle(commands, table).toLowerCase()} ${id} has no words`;
    }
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
