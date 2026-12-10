// A lock edited in place (an item's Contents › Lock, a gameobject's lock field): its row of the
// client's Lock.dbc, read beside the record and saved with it (forge writes the table into its
// client patch and VMaNGOS' copy, in the record's change: src/records/locks.rs).
//
//   attachments: [lockAttachment("item", "lock_id")]
//   <LockBox c={c} me={…} name={…} column="lock_id" row={row} setColumn={…} … />
//
// A list box with a row per way to open it (a key item, or a lock type and the skill value it
// needs; up to 8). Custom │ Shared… and the question before changing a lock others use are
// source.tsx's. An empty Custom lock is no lock (the record's column 0): + on it starts a new
// lock; removing the last way lets go of the lock (a shared lock stays as it is for the others).

import { call } from "../bridge";
import { int, Row, sameRow, setInt } from "../data/record";
import type { Attachment, Ctx } from "../editor/spec";
import { Choice, IdBox, Lookup, NumberBox } from "../kit/boxes";
import { ListBox } from "../kit/listbox";
import type { Me } from "./attached";
import { Source, SourceKind, sourceState, useSource, Users } from "./source";

const WAYS = 8;
const KEY = 1;
const SKILL = 2;
const col = (name: string, k: number) => `${name}${k}`;

type LockData = { missing: boolean; row: Row | null; blank: Row; users: Users };
export type LockSide = Source<LockData, Row>;

const rowIn = (w: [string, any][] | null): Row | null => (w ? Object.fromEntries(w) : null);
const used = (r: Row) => [...Array(WAYS).keys()].filter((k) => int(r, col("Type", k)) !== 0);

const LOCK: SourceKind<LockData, Row> = {
  side: "lock",
  noun: "lock",
  part: ["way", "ways"],
  load: (id) =>
    call<{ missing: boolean; row: [string, any][] | null; blank: [string, any][]; users: Users }>("lock.load", { id }).then((d) => ({
      missing: d.missing,
      row: rowIn(d.row),
      blank: rowIn(d.blank) ?? {},
      users: d.users,
    })),
  editOf: (d) => d.row,
  users: (d) => d.users,
  count: (r) => used(r).length,
  same: sameRow,
};
const state = sourceState(LOCK);

/** A lock's row as stored (null: the client has no such lock), for what only shows it. */
export const readLock = (id: number): Promise<Row | null> => LOCK.load(id).then((d) => d.row);

/** The spec's attachment: the lock (named by `column` of the record's row) is saved with it.
 *  `column` may follow the record (a gameobject's lock is in its type's column; null = this
 *  record has no lock). */
export function lockAttachment<X>(owner: string, column: string | ((c: Ctx<X>) => string | null)): Attachment<X> {
  const colOf = (c: Ctx<X>) => (typeof column === "string" ? column : column(c));
  return {
    key: LOCK.side,
    dirty: (s: LockSide | undefined, c) => colOf(c) !== null && state.dirty(s),
    blocker: (s: LockSide | undefined, c) => {
      if (colOf(c) === null || !state.dirty(s) || !s.edit) return null;
      const ways = used(s.edit);
      if (ways.length === 0) return "Its lock needs a way to open it";
      if (ways.some((k) => int(s.edit!, col("Type", k)) === KEY && int(s.edit!, col("Index", k)) === 0)) return "Pick the lock's key item";
      if (state.sharedChanged(s, { kind: owner, id: c.loaded.id }) && s.choice === null) return "Pick whether the lock changes for everything using it";
      return null;
    },
    args: (s: LockSide | undefined, c) => {
      const cl = colOf(c);
      return cl !== null && state.dirty(s) && s.edit ? { lock: { row: Object.entries(s.edit), copy: state.copy(s), column: cl } } : {};
    },
  };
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
  help: string;
}) {
  const current = Math.max(0, int(p.row, p.column));
  const src = useSource(LOCK, { c: p.c, me: p.me, name: p.name, current, setColumn: p.setColumn });
  const { edit, none, reading, change } = src;
  const firstType = p.types[0]?.[0] ?? 0;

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
      src.start(row);
    });
  const header = src.header({ lookup: p.locks }, src.s?.data?.missing && <span className="amber">not in Lock.dbc</span>);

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
        if (is.length >= ways.length) return src.letGo();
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
