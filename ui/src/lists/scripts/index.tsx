// A script edited in place, beside whatever runs it (an AI event's action, a quest's start or
// end, a gossip greeting or option, a spell list's spell, an object's event): a list box of its
// steps, saved with the record (scriptsAttachment in the spec).
//
//   attachments: [scriptsAttachment()]
//   <ScriptBox c={c} me={…} name={…} table="quest_start_scripts" slot="start"
//              current={int(row, "StartScript")} setColumn={…} />
//
// Custom │ Shared… in the header, as every list others can use: Custom = its own script (none
// yet: + makes a new one, its id handed out at once and the record pointed at it); Shared… =
// one others run too, whose first change asks Change it for all N │ Just for <Name> (a copy
// under a new id) │ Cancel. Removing every step stops running it (its own script's steps go on
// Save; a shared one stays for the others). The script's id is in the header with 📋 only.
//
//   shared.tsx   what a step can do, a script in the record's side, the attachment
//   steps.tsx    the list box of a script's steps (the Scripts window uses it on its own)
//   step.tsx     one step's cells

import { ReactNode, useEffect, useMemo, useRef, useState } from "react";
import { call } from "../../bridge";
import { int, RecordData, rowsMut, setInt } from "../../data/record";
import { useReading } from "../../editor/settle";
import type { Ctx } from "../../editor/spec";
import { Copy, Cut } from "../../kit/basics";
import { Lookup } from "../../kit/boxes";
import { notify } from "../../kit/toasts";
import { ask } from "../../kit/windows";
import type { Me } from "../attached";
import { SharedPicker } from "../source";
import { Commands, keyOf, newScript, others, readScript, Script, setScript, sideOf, steps, tableTitle, update, useCommands } from "./shared";
import { StepsBox } from "./steps";

export { scriptsAttachment } from "./shared";

const othersText = (n: number) => `${n} other${n === 1 ? "" : "s"}`;

/** "Say, Cast spell (3 steps)": what a script does, in a line (an AI event's actions). */
export function scriptLine(s: Script | undefined, cmds: Commands | null): string {
  if (!s) return "reading…";
  const all = steps(s);
  if (all.length === 0) return "no steps";
  const names = all.slice(0, 3).map((r) => cmds?.commands.find((c) => c.id === int(r, "command"))?.name ?? `command ${int(r, "command")}`);
  return `${names.join(", ")}${all.length > 3 ? ", …" : ""} (${all.length === 1 ? "1 step" : `${all.length} steps`})`;
}

/** Read every script of `table` that `ids` names and the side doesn't have yet (for their
 *  lines, before one is opened). */
export function useScriptsRead(c: Ctx<any>, table: string, ids: number[]) {
  const have = sideOf(c).scripts;
  const unread = [...new Set(ids.filter((x) => x > 0))].filter((x) => !have[keyOf(table, x)]).join(",");
  useEffect(() => {
    for (const x of unread ? unread.split(",") : []) readScript(c, table, Number(x)).catch(() => {});
  }, [table, unread]); // eslint-disable-line react-hooks/exhaustive-deps
}

/** A script named on a line, by what it does: ⏵ opens its box (where the caller draws it),
 *  ⏷ closes it. `id` 0: "+ Script" makes one in the box. */
export function ScriptLink(p: { c: Ctx<any>; table: string; id: number; on: boolean; onToggle(): void; add?: string }) {
  const cmds = useCommands();
  if (p.id === 0)
    return (
      <span className="row">
        <button className="small" title="Steps of its own, in a box opened under this" onClick={p.onToggle}>
          {p.add ?? "+ Script"}
        </button>
      </span>
    );
  return (
    <span className="row nowrap">
      <button className="icon" title={p.on ? "Close its steps" : "Open its steps"} onClick={p.onToggle}>
        {p.on ? "⏷" : "⏵"}
      </button>
      <Cut className={p.on ? "strong" : ""}>{scriptLine(sideOf(p.c).scripts[keyOf(p.table, p.id)], cmds)}</Cut>
    </span>
  );
}

/** Every script of a table, by note and who runs it, read when "Shared…" opens. */
function useIndex(table: string) {
  const [all, setAll] = useState<[number, number, string, number, string][]>([]);
  const lookup = useMemo(
    () => new Lookup(all.map(([id, n, note, users, first]) => [id, `${note || first || "(no note)"} · ${n === 1 ? "1 step" : `${n} steps`}${users > 1 ? ` · run by ${users}` : ""}`])),
    [all],
  );
  const read = () => void call<[number, number, string, number, string][]>("script.index", { table }).then(setAll, () => {});
  return { lookup, read };
}

export function ScriptBox(p: {
  c: Ctx<any>;
  /** Who runs it, as forge names a script's users ("creature" and its entry…). */
  me: Me;
  /** The record's name ("Just for <Name>"). */
  name: string;
  table: string;
  /** Which of the record's scripts this is ("event 12 action 1"): Custom puts back its own. */
  slot: string;
  /** The script the record names now (0: none). */
  current: number;
  /** Point the record at another script (0: none); false = it wasn't (a question cancelled). */
  setColumn(id: number): void | Promise<boolean>;
  /** The id a new script would rather have (VMaNGOS' habit; 0: the next free). */
  prefer?: number;
  title?: string;
  help?: string;
  /** Drawn at the end of the header (⏷ to close it…). */
  notes?: ReactNode;
}) {
  const { c, me, table, current } = p;
  const cmds = useCommands();
  const shared = useIndex(table);
  const tableInfo = cmds?.tables.find((t) => t.table === table);
  const st = sideOf(c);
  const s = current !== 0 ? st.scripts[keyOf(table, current)] : undefined;
  const asked = useRef("");

  // Read the script the record names, whenever that changes.
  const want = current !== 0 && !s;
  useEffect(() => {
    const k = keyOf(table, current);
    if (!want || asked.current === k) return;
    asked.current = k;
    readScript(c, table, current).catch((e: Error) => notify(`Reading ${tableTitle(cmds, table).toLowerCase()} ${current}: ${e.message}`));
  }, [want, table, current]); // eslint-disable-line react-hooks/exhaustive-deps
  useReading(want);

  const o = s && !s.isNew ? others(s, me) : [];
  const isShared = o.length > 0;
  const who = o.slice(0, 12).map(([, , line]) => line);
  if (o.length > 12) who.push(`and ${o.length - 12} more`);

  /** Forget new script `id` (never saved). */
  const drop = (id: number) => update(c, (x) => ({ ...x, scripts: Object.fromEntries(Object.entries(x.scripts).filter(([k]) => k !== keyOf(table, id))) }));

  /** A copy of `from` under a new id, with its steps and the texts they show; the record
   *  points at it (null: the record refused). */
  const copy = async (from: Script): Promise<Script | null> => {
    const fresh = await newScript(c, table, 0);
    const edit = structuredClone(from.edit);
    for (const r of rowsMut(edit, table)) setInt(r, "id", fresh.id);
    // The texts are there already (the shared script shows them): read as they are.
    const read = structuredClone(fresh.read);
    for (const part of from.read.parts) if (part.table !== table) rowsMut(read, part.table).push(...structuredClone(part.rows));
    const out: Script = { ...fresh, read, edit, elsewhere: new Map([...from.elsewhere].map(([b, n]) => [b, n + 1])) };
    update(c, (x) => ({ ...x, scripts: { ...x.scripts, [keyOf(table, fresh.id)]: out } }));
    if ((await p.setColumn(fresh.id)) !== false) return out;
    drop(fresh.id);
    return null;
  };

  /** Change the script's rows (`id`: its id): a new one is made first (none yet), a shared
   *  one asks first. Resolves with whether it was changed. */
  const edit = async (fn: (d: RecordData, id: number) => void): Promise<boolean> => {
    let target = s;
    if (!target) {
      target = await newScript(c, table, p.prefer ?? 0);
      if ((await p.setColumn(target.id)) === false) {
        drop(target.id);
        return false;
      }
    } else if (isShared && !target.forAll) {
      const pick = await ask({
        title: `Change a shared ${tableTitle(cmds, table).toLowerCase()}?`,
        body: <span title={who.join("\n")}>{`It runs for ${othersText(o.length)} too. A change here changes it for ${o.length === 1 ? "it" : "all of them"} too.`}</span>,
        esc: "cancel",
        buttons: [
          { key: "all", label: `Change it for all ${o.length + 1}`, submit: true },
          { key: "own", label: `Just for ${p.name}`, hover: "Save makes a copy of it that only this one runs" },
          { key: "cancel", label: "Cancel", hover: "The change isn't made" },
        ],
      });
      if (pick === "cancel") return false;
      if (pick === "all") setScript(c, table, target.id, (x) => ({ ...x, forAll: true }));
      else {
        const own = await copy(target);
        if (!own) return false;
        target = own;
      }
    }
    setScript(c, table, target.id, (x) => {
      const d = structuredClone(x.edit);
      fn(d, x.id);
      return { ...x, edit: d };
    });
    return true;
  };

  /** The record runs no script here any more: its own script's steps go on Save. */
  const letGo = () => {
    if (s && !isShared) {
      if (s.isNew) drop(s.id);
      else setScript(c, table, s.id, (x) => ({ ...x, edit: { ...x.edit, parts: x.edit.parts.map((part) => (part.table === table ? { ...part, rows: [] } : part)) } }));
    }
    p.setColumn(0);
  };

  // Shared… picked one: its own (with steps) is set aside for Custom.
  const pickShared = (id: number) => {
    if (s && !isShared && (s.isNew || steps(s).length > 0)) update(c, (x) => ({ ...x, kept: { ...x.kept, [p.slot]: s.id } }));
    p.setColumn(id);
  };
  // Custom on a shared one: its own from before; else a copy of the shared one's steps, or none.
  const toCustom = async () => {
    const kept = st.kept[p.slot];
    if (kept !== undefined) {
      update(c, (x) => ({ ...x, kept: Object.fromEntries(Object.entries(x.kept).filter(([k]) => k !== p.slot)) }));
      p.setColumn(kept);
      return;
    }
    if (!s) return;
    const n = steps(s).length;
    const pick = await ask({
      title: "Its own script",
      body: `${p.name} shares ${tableTitle(cmds, table).toLowerCase()} ${current} with ${othersText(o.length)}. Take its ${n === 1 ? "step" : `${n} steps`} along?`,
      esc: "cancel",
      buttons: [
        { key: "copy", label: `Take its ${n === 1 ? "step" : `${n} steps`}`, submit: true, hover: `Save makes a copy just for ${p.name}; the others keep the shared one` },
        { key: "empty", label: "Start empty", hover: `${p.name} runs no script here` },
        { key: "cancel", label: "Cancel", hover: "Keep sharing" },
      ],
    });
    if (pick === "copy") await copy(s);
    else if (pick === "empty") p.setColumn(0);
  };

  const header = (
    <span className="row">
      <button className={"tab" + (isShared ? "" : " on")} title="Its own script: only this one runs it" onClick={() => isShared && void toCustom()}>
        Custom
      </button>
      <SharedPicker noun="script" lookup={shared.lookup} current={current} on={isShared} onOpen={shared.read} onPick={pickShared} />
      {isShared &&
        (s!.forAll ? (
          <span className="amber" title={who.join("\n")}>{`Changes it for ${othersText(o.length)} too`}</span>
        ) : (
          <span className="weak" title={who.join("\n")}>{`Shared with ${othersText(o.length)}`}</span>
        ))}
      {s?.isNew && <span className="weak">a new script, made on Save</span>}
      {current !== 0 && (
        <>
          <span className="mono weak">#{current}</span>
          <Copy text={String(current)} />
        </>
      )}
      {p.notes}
    </span>
  );

  return (
    <StepsBox
      c={c}
      table={table}
      s={s ?? null}
      reading={want}
      title={p.title ?? tableInfo?.title ?? "Script"}
      help={p.help ?? tableInfo?.help}
      header={header}
      edit={edit}
      onRemoveAll={letGo}
    />
  );
}
