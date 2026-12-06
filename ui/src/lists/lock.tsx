// A lock edited in place (an item's Contents › Lock now, a gameobject's next): its row of the
// client's Lock.dbc, read beside the record and saved with it (forge writes the table into its
// client patch and VMaNGOS' copy, in the record's history entry: src/lock_edit.rs).
//
//   attachments: [lockAttachment("item", "lock_id")]
//   <LockBox c={c} me={…} name={…} column="lock_id" row={row} setColumn={…} … />
//
// One list box like every other list: Custom │ Shared… in its header, a row per way to open it
// (a key item, or a lock type and the skill value it needs; up to 8). An empty Custom lock is
// no lock (the record's column 0): + on it starts a new lock; removing the last way lets go of
// the lock (the record's column back to 0; a shared lock stays as it is for the others). A lock others use says "Shared with N others"; its first change asks Change it for all
// N │ Just for <Name> (a new lock for this one alone) │ Cancel.

import { useEffect, useMemo, useRef, useState } from "react";
import { call } from "../bridge";
import { int, Row, sameRow, setInt } from "../data/record";
import { useReading } from "../editor/settle";
import type { Attachment, Ctx } from "../editor/spec";
import { Copy, EditMark, Popover } from "../kit/basics";
import { Choice, IdBox, Lookup, NumberBox, SearchBox } from "../kit/boxes";
import { ListBox } from "../kit/layout";
import { notify } from "../kit/toasts";
import { ask } from "../kit/windows";
import type { Me } from "./loot";

const WAYS = 8;
const KEY = 1;
const SKILL = 2;
const col = (name: string, k: number) => `${name}${k}`;

type LockData = { missing: boolean; row: Row | null; blank: Row; users: [string, number, string][] };
export type LockSide = {
  id: number;
  data: LockData | null;
  edit: Row | null;
  /** A lock not in Lock.dbc yet (+ on an empty Custom lock). */
  isNew: boolean;
  /** For a lock others use: true = a new lock just for this one, false = for all. */
  choice: boolean | null;
};

const rowIn = (w: [string, any][] | null): Row | null => (w ? Object.fromEntries(w) : null);
const used = (r: Row) => [...Array(WAYS).keys()].filter((k) => int(r, col("Type", k)) !== 0);
const othersOf = (s: LockSide, me: Me) => (s.data?.users ?? []).filter(([k, e]) => !(k === me.kind && e === me.id));
const edited = (s: LockSide) => !!s.edit && !!s.data?.row && !sameRow(s.edit, s.data.row);
const dirty = (s: LockSide | undefined) => !!s && (s.isNew || s.choice === true || edited(s));
const sharedChanged = (s: LockSide, me: Me) => !s.isNew && dirty(s) && othersOf(s, me).length > 0;
const othersText = (n: number) => `${n} other${n === 1 ? "" : "s"}`;

/** The spec's attachment: the lock (named by `column` of the record's row) is saved with it.
 *  `column` may follow the record (a gameobject's lock is in its type's column; null = this
 *  record has no lock). */
export function lockAttachment<X>(owner: string, column: string | ((c: Ctx<X>) => string | null)): Attachment<X> {
  const colOf = (c: Ctx<X>) => (typeof column === "string" ? column : column(c));
  return {
    key: "lock",
    dirty: (s: LockSide | undefined, c) => colOf(c) !== null && dirty(s),
    blocker: (s: LockSide | undefined, c) => {
      if (colOf(c) === null || !s || !dirty(s) || !s.edit) return null;
      const ways = used(s.edit);
      if (ways.length === 0) return "Its lock needs a way to open it";
      if (ways.some((k) => int(s.edit!, col("Type", k)) === KEY && int(s.edit!, col("Index", k)) === 0)) return "Pick the lock's key item";
      if (sharedChanged(s, { kind: owner, id: c.loaded.id }) && s.choice === null) return "Pick whether the lock changes for everything using it";
      return null;
    },
    args: (s: LockSide | undefined, c) => {
      const cl = colOf(c);
      return cl !== null && dirty(s) && s!.edit ? { lock: { row: Object.entries(s!.edit), copy: s!.isNew || s!.choice === true, column: cl } } : {};
    },
  };
}

function setLock(c: Ctx<any>, fn: (s: LockSide | undefined) => LockSide | undefined) {
  c.setSide("lock", fn);
}

/** "Shared…": every lock by what opens it; picking one points the record at it. */
function SharedLocks(p: { locks: Lookup; current: number; on: boolean; onPick(id: number): void }) {
  const [open, setOpen] = useState(false);
  const [q, setQ] = useState("");
  const ref = useRef<HTMLButtonElement>(null);
  const found = useMemo(() => (open ? p.locks.search(q, 80).filter(([id]) => id !== p.current) : []), [open, q, p.locks, p.current]);
  return (
    <>
      <button ref={ref} className={"tab" + (p.on ? " on" : "")} title="Use a lock others use too (a change to it reaches them all)" onClick={() => setOpen((x) => !x)}>
        Shared… ⏷
      </button>
      {open && (
        <Popover anchor={ref} onClose={() => setOpen(false)} className="menu" width={340}>
          <SearchBox autoFocus value={q} onChange={setQ} />
          <div className="menu-list scroll">
            {found.map(([id, text]) => (
              <div
                key={id}
                className="menu-item"
                onClick={() => {
                  p.onPick(id);
                  setOpen(false);
                }}
              >
                {`${text} · #${id}`}
              </div>
            ))}
            {found.length === 0 && <div className="weak menu-note">None found</div>}
          </div>
        </Popover>
      )}
    </>
  );
}

/** The lock's list box. */
export function LockBox(p: {
  c: Ctx<any>;
  me: Me;
  name: string;
  /** The record's row and the column naming the lock; `setColumn` points it at another. */
  row: Row;
  column: string;
  setColumn(id: number): void;
  types: [number, string][];
  locks: Lookup;
  items: Lookup;
  openItem(id: number): void;
  help: string;
}) {
  const { c } = p;
  const s: LockSide | undefined = c.side.lock;
  const current = Math.max(0, int(p.row, p.column));
  const wantLoad = current !== 0 && !(s && !s.isNew && s.id === current);
  const reset = s && (s.isNew ? current !== 0 : current === 0 && s.id !== 0);
  useEffect(() => {
    if (reset) setLock(c, () => undefined);
    else if (wantLoad) {
      setLock(c, () => ({ id: current, data: null, edit: null, isNew: false, choice: null }));
      call<{ missing: boolean; row: [string, any][] | null; blank: [string, any][]; users: [string, number, string][] }>("lock.load", { id: current }).then(
        (d) => {
          const data: LockData = { missing: d.missing, row: rowIn(d.row), blank: rowIn(d.blank) ?? {}, users: d.users };
          setLock(c, (old) => (old && old.id === current && !old.isNew && !old.data ? { ...old, data, edit: data.row } : old));
        },
        (e: Error) => notify(`Reading lock ${current}: ${e.message}`),
      );
    }
  }, [wantLoad, reset, current]); // eslint-disable-line react-hooks/exhaustive-deps
  useReading(wantLoad || (!!s && !s.isNew && s.id === current && !s.data));

  const firstType = p.types[0]?.[0] ?? 0;
  const none = current === 0 && !s?.isNew;
  const reading = !none && (!s || (!s.isNew && !s.data));
  const edit = none || reading ? null : s?.edit ?? null;
  const o = s && !none ? othersOf(s, p.me) : [];
  const names = o.slice(0, 12).map(([k, e, n]) => `${n} (${k} ${e})`);
  if (o.length > 12) names.push(`and ${o.length - 12} more`);
  const isShared = !!s && !s.isNew && o.length > 0 && s.choice !== true;

  /** Asks first when the lock is shared and nothing was picked yet; false = cancelled. */
  const mayChange = async () => {
    if (!s || s.isNew || o.length === 0 || s.choice !== null) return true;
    const pick = await ask({
      title: "Change a shared lock?",
      body: <span title={names.join("\n")}>{`Lock ${s.id} is shared with ${othersText(o.length)}. A change here changes it for ${o.length === 1 ? "it" : "all of them"} too.`}</span>,
      esc: "cancel",
      buttons: [
        { key: "all", label: `Change it for all ${o.length + 1}`, white: true },
        { key: "own", label: `Just for ${p.name}`, hover: "Save makes a new lock that only this one uses" },
        { key: "cancel", label: "Cancel", hover: "Put the change back" },
      ],
    });
    if (pick === "cancel") return false;
    setLock(c, (old) => old && { ...old, choice: pick === "own" });
    return true;
  };
  const change = async (fn: (r: Row) => void) => {
    if (!(await mayChange())) return;
    setLock(c, (old) => {
      if (!old?.edit) return old;
      const r = structuredClone(old.edit);
      fn(r);
      return { ...old, edit: r };
    });
  };

  const wayOptions = [{ value: -1, label: "Key item" }, ...p.types.map(([id, n]) => ({ value: id, label: n }))];
  const ways = edit ? used(edit) : [];
  const free = edit ? [...Array(WAYS).keys()].find((k) => int(edit, col("Type", k)) === 0) : 0;
  const rows = edit
    ? ways.map((k) => {
        const type = int(edit, col("Type", k));
        const index = int(edit, col("Index", k));
        return [
          <Choice
            key="w"
            value={type === KEY ? -1 : type === SKILL ? index : -1000 - type}
            options={type === KEY || type === SKILL ? wayOptions : [...wayOptions, { value: -1000 - type, label: `Lock type ${type}` }]}
            onChange={(v) =>
              void change((r) => {
                if (v === -1) {
                  setInt(r, col("Type", k), KEY);
                  setInt(r, col("Index", k), 0);
                } else {
                  setInt(r, col("Type", k), SKILL);
                  setInt(r, col("Index", k), v);
                }
                setInt(r, col("Skill", k), 0);
              })
            }
          />,
          type === KEY ? (
            <span className="row" key="n">
              <IdBox value={index} lookup={p.items} onChange={(v) => void change((r) => setInt(r, col("Index", k), v))} />
              {index > 0 && <EditMark hover="Open the key in the item editor" onClick={() => p.openItem(index)} />}
            </span>
          ) : type === SKILL ? (
            <span className="row" key="n">
              <span>skill</span>
              <NumberBox value={int(edit, col("Skill", k))} min={0} max={450} onChange={(v) => void change((r) => setInt(r, col("Skill", k), v))} />
            </span>
          ) : (
            <span key="n" className="weak">
              index {index}
            </span>
          ),
        ];
      })
    : [];

  const newLock = () =>
    void call<{ blank: [string, any][] }>("lock.load", { id: 0 }).then((d) => {
      const row = rowIn(d.blank) ?? {};
      setInt(row, "Type0", SKILL);
      setInt(row, "Index0", firstType);
      setLock(c, () => ({ id: 0, data: null, edit: row, isNew: true, choice: null }));
    });
  const letGo = () => {
    setLock(c, () => undefined);
    p.setColumn(0);
  };
  // Shared… picked another lock: its own (with ways or edits) is set aside for Custom.
  const pickShared = (id: number) => {
    if (s && !isShared && (s.isNew || (s.edit && used(s.edit).length > 0) || edited(s))) c.setSide("lockKept", () => s);
    p.setColumn(id);
  };
  // Custom on a shared lock: its own from before, as it was; else take the shared one's ways
  // along (a new lock on Save) or start with none.
  const toCustom = async () => {
    const kept: LockSide | undefined = c.side.lockKept;
    if (kept) {
      p.setColumn(kept.isNew ? 0 : kept.id);
      setLock(c, () => kept);
      c.setSide("lockKept", () => undefined);
      return;
    }
    const n = edit ? used(edit).length : 0;
    if (n === 0) return setLock(c, (old) => old && { ...old, choice: true });
    const pick = await ask({
      title: "Its own lock",
      body: `${p.name} shares lock ${current} with ${othersText(o.length)}. Take its ${n === 1 ? "way" : `${n} ways`} to open it along?`,
      esc: "cancel",
      buttons: [
        { key: "copy", label: n === 1 ? "Take its way" : `Take its ${n} ways`, white: true, hover: `Save makes a new lock just for ${p.name}; the others keep the shared one` },
        { key: "empty", label: "Start empty", hover: `${p.name} gets no lock` },
        { key: "cancel", label: "Cancel", hover: "Keep sharing" },
      ],
    });
    if (pick === "copy") setLock(c, (old) => old && { ...old, choice: true });
    else if (pick === "empty") letGo();
  };

  const header = (
    <span className="row">
      <button
        className={"tab" + (isShared ? "" : " on")}
        title="Its own lock: only this one uses it"
        onClick={() => isShared && void toCustom()}
      >
        Custom
      </button>
      <SharedLocks locks={p.locks} current={current} on={isShared} onPick={pickShared} />
      {s && !s.isNew && o.length > 0 && s.choice === true && (
        <>
          <span className="weak">{`a new lock just for ${p.name} is made on Save`}</span>
          <button className="small" title={`Keep using the lock shared with ${othersText(o.length)}`} onClick={() => setLock(c, (old) => old && { ...old, choice: edited(old) ? false : null })}>
            Keep sharing
          </button>
        </>
      )}
      {isShared &&
        (s!.choice === false && edited(s!) ? (
          <span className="amber" title={names.join("\n")}>{`Changes it for ${othersText(o.length)} too`}</span>
        ) : (
          <span className="weak" title={names.join("\n")}>{`Shared with ${othersText(o.length)}`}</span>
        ))}
      {s?.isNew && <span className="weak">a new lock, made on Save</span>}
      {current !== 0 && (
        <>
          <span className="mono weak">#{current}</span>
          <Copy text={String(current)} />
        </>
      )}
      {s?.data?.missing && <span className="amber">not in Lock.dbc</span>}
    </span>
  );

  return (
    <ListBox
      title="Lock"
      help={p.help}
      header={header}
      columns={[
        { heading: "Way", help: "A key item, or a lock type (the skill that opens it)." },
        { heading: "Needs", help: "The key item, or the skill value the lock type needs (0 = anyone with the skill).", fill: true },
      ]}
      rows={rows}
      empty={reading ? "Reading the lock…" : none ? "No lock" : "No way to open it"}
      addHover={none ? "Give it a lock (Lockpicking to start with); it's made on Save" : "Add a way to open it"}
      addOff={reading ? "Reading the lock…" : !none && free === undefined ? "A lock has at most 8 ways to open it" : undefined}
      onAdd={() => {
        if (none) return newLock();
        if (free === undefined || free === null) return;
        void change((r) => {
          setInt(r, col("Type", free), SKILL);
          setInt(r, col("Index", free), firstType);
          setInt(r, col("Skill", free), 0);
        });
      }}
      onRemove={(is) => {
        if (is.length >= ways.length) return letGo();
        void change((r) => {
          for (const i of is) {
            const k = ways[i];
            for (let j = k; j < WAYS; j++) {
              for (const n of ["Type", "Index", "Skill", "Action"]) {
                if (!(col(n, j) in r)) continue;
                setInt(r, col(n, j), j + 1 < WAYS ? int(r, col(n, j + 1)) : 0);
              }
            }
          }
        });
      }}
    />
  );
}
