// The list box of a script's steps: a line per step saying what it does (step.tsx's
// `sentence`), and beside the list the inspector of the step marked (the last one picked; the
// first when the box opens), with every value of it. + = a menu of every command (the step is
// added at the end and marked), - = the picked steps go. What the steps are in and how a
// change reaches them is the caller's: a script beside a record (index.tsx's ScriptBox, its
// header Custom │ Shared…), or the Scripts window's own record.

import { ReactNode, useState } from "react";
import { int, newRow, RecordData, Row, rows, rowsMut } from "../../data/record";
import type { Ctx } from "../../editor/spec";
import { SearchBox } from "../../kit/boxes";
import { Cut } from "../../kit/basics";
import { Col, ListBox } from "../../kit/listbox";
import { reserveBroadcasts } from "../broadcast";
import { Commands, SAY, useCommands, useScriptNames } from "./shared";
import { Inspector, sentence, StepHost, Steps } from "./step";

/** + : a menu of every command; the step picked is added at the end. */
function CommandMenu(p: { cmds: Commands; onPick(command: number): void; onClose(): void }) {
  const [q, setQ] = useState("");
  const found = p.cmds.commands.filter((c) => c.name.toLowerCase().includes(q.trim().toLowerCase()));
  return (
    <>
      <SearchBox autoFocus value={q} onChange={setQ} />
      <div className="menu-list scroll">
        {found.map((c) => (
          <div
            key={c.id}
            className="menu-item"
            title={c.help}
            onClick={() => {
              p.onPick(c.id);
              p.onClose();
            }}
          >
            {c.name}
          </div>
        ))}
        {found.length === 0 && <div className="weak menu-note">Nothing found</div>}
      </div>
    </>
  );
}

const SAY_TEXTS = ["dataint", "dataint2", "dataint3", "dataint4"];

export function StepsBox(p: {
  c: Ctx<any>;
  table: string;
  /** The script (null: none yet; a change makes one). */
  s: Steps | null;
  reading: boolean;
  title: string;
  help?: string;
  header?: ReactNode;
  /** Change the script's rows (`id`: its id); resolves with whether it was changed. */
  edit(fn: (d: RecordData, id: number) => void): Promise<boolean>;
  /** Every step was removed. */
  onRemoveAll(): void;
}) {
  const { s, table } = p;
  const cmds = useCommands();
  const names = useScriptNames();
  const delays = cmds?.tables.find((t) => t.table === table)?.delays ?? true;
  const list = s ? rows(s.edit, table) : [];
  // The step the inspector shows, and shared words already answered "Change it for all".
  const [marked, setMarked] = useState(0);
  const [forAll, setForAll] = useState<Set<number>>(new Set());
  const at = Math.max(0, Math.min(marked, list.length - 1));

  const setStep = (i: number, fn: (r: Row) => void) =>
    void p.edit((d) => {
      const r = rowsMut(d, table)[i];
      if (r) fn(r);
    });
  const add = (command: number) =>
    void p
      .edit((d, id) => {
        const all = rowsMut(d, table);
        const last = all[all.length - 1];
        const r = newRow(d, table, { id, command, delay: last ? int(last, "delay") : 0 });
        if (r) all.push(r);
      })
      .then((done) => done && setMarked(list.length));
  /** How many other places show broadcast text `b` (elsewhere, or twice here). */
  const textOthers = (b: number) => {
    let here = 0;
    for (const r of list) if (int(r, "command") === SAY) here += SAY_TEXTS.filter((col) => int(r, col) === b).length;
    return (s?.elsewhere.get(b) ?? 0) + Math.max(0, here - 1);
  };
  const host: StepHost | null =
    s && cmds
      ? {
          s,
          cmds,
          names,
          edit: p.edit,
          setStep,
          textOthers,
          newText: () => reserveBroadcasts(p.c, s.nextBroadcast, 1),
          forAll,
          setForAll: (b) => setForAll(new Set(forAll).add(b)),
        }
      : null;
  const busy = p.reading || !cmds;

  const columns: Col[] = [
    ...(delays ? [{ heading: "When", help: "Seconds after the script starts. Steps run in order of this, then of their place in the list." }] : []),
    { heading: "Step", help: "What each step does. Click one to see and change all of it beside the list.", fill: true },
  ];
  const line = (r: Row, h: StepHost) => {
    const said = sentence(h, r);
    return delays ? [<span key="when">{`${int(r, "delay")} s`}</span>, <Cut key="step">{said}</Cut>] : [<Cut key="step">{said}</Cut>];
  };

  return (
    <ListBox
      title={p.title}
      help={p.help}
      header={p.header}
      columns={columns}
      rows={host ? list.map((r) => line(r, host)) : []}
      aside={host && list[at] && <Inspector h={host} r={list[at]} i={at} delays={delays} />}
      marked={at}
      onPicked={(picked) => picked.length > 0 && setMarked(picked[picked.length - 1])}
      empty={busy ? "Reading the script…" : "Does nothing"}
      addHover="Add a step at the end"
      addOff={busy ? "Reading the script…" : undefined}
      addMenu={cmds ? (close) => <CommandMenu cmds={cmds} onPick={add} onClose={close} /> : undefined}
      onRemove={(is) => {
        if (is.length >= list.length) return p.onRemoveAll();
        void p.edit((d) => {
          const all = rowsMut(d, table);
          for (const i of is) all.splice(i, 1);
        });
      }}
    />
  );
}
