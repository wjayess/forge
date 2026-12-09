// What a creature sells and teaches, edited in place (the creature editor's Interactions):
// its own vendor items or trainer spells (npc_vendor / npc_trainer rows under its entry) and
// the shared list it names (npc_vendor_template / npc_trainer_template by vendor_id /
// trainer_id). Saved with the creature like its loot lists (listsAttachment).
//
//   <TradeBox h={host} t={SELLS} row={row} setRow={…} names={{ spells, skills }} />
//
// One box per trade:
// - **Custom** = its own rows; **Shared…** = a shared list, or another creature's own rows
//   (on Save those become a shared list both use: `promote`).
// - Picking Shared… sets its own rows aside (they go on Save); Custom brings them back. Custom
//   on a shared list asks: Take its N rows │ Start empty │ Cancel.
// - A change to a shared list asks first: Change it for all N │ Just for <Name> (the rows
//   become its own).
// - A creature with both gets a second box, **Also sells** / **Also teaches**: the shared
//   list, with 🗑 to stop using it.

import { ReactNode, useEffect, useMemo, useRef, useState } from "react";
import { change, int, newRow, RecordData, Row, rows, rowsMut, setInt } from "../data/record";
import { Copy, Popover } from "../kit/basics";
import { IdBox, Lookup, MoneyBox, NumberBox, SearchBox } from "../kit/boxes";
import { Col, ListBox } from "../kit/listbox";
import { ask } from "../kit/windows";
import { Att, editTop, Host, kindBlockers, ListWaiting, others, setTopChoice, shared, sideOf, Summary, update, useIndex, usersText, useTopList } from "./attached";
import { Extras } from "./loot";

export type Trade = {
  /** The kind of its own rows, and of the shared list. */
  own: string;
  shared: string;
  /** Their tables (the same columns). */
  table: string;
  sharedTable: string;
  /** The creature's column naming the shared list. */
  column: string;
  heading: string;
  also: string;
  help: string;
  alsoHelp: string;
  /** The NPC flag that makes it one. */
  flag: number;
  things: string;
  verb: string;
  who: string;
  /** The column a row must have picked. */
  pick: string;
};

export const SELLS: Trade = {
  own: "vendor",
  shared: "vendor_template",
  table: "npc_vendor",
  sharedTable: "npc_vendor_template",
  column: "vendor_id",
  heading: "Sells",
  also: "Also sells",
  help: "What it sells, in the order its window shows them. Custom = its own items (npc_vendor rows under its entry); Shared… = a list it shares with other vendors (npc_vendor_template): a change to a shared list asks whether it's for all of them or just this one. Picking another vendor's own items makes them a shared list both use, on Save.",
  alsoHelp: "A shared vendor list (npc_vendor_template) it sells after its own items. Shared… picks another; 🗑 stops using it.",
  flag: 0x4,
  things: "items",
  verb: "sell",
  who: "vendor",
  pick: "item",
};

export const TEACHES: Trade = {
  own: "trainer",
  shared: "trainer_template",
  table: "npc_trainer",
  sharedTable: "npc_trainer_template",
  column: "trainer_id",
  heading: "Teaches",
  also: "Also teaches",
  help: "The spells it teaches. Custom = its own spells (npc_trainer rows under its entry); Shared… = a list it shares with other trainers (npc_trainer_template): a change to a shared list asks whether it's for all of them or just this one. Picking another trainer's own spells makes them a shared list both use, on Save.",
  alsoHelp: "A shared trainer list (npc_trainer_template) it teaches as well as its own spells. Shared… picks another; 🗑 stops using it.",
  flag: 0x10,
  things: "spells",
  verb: "teach",
  who: "trainer",
  pick: "spell",
};

for (const t of [SELLS, TEACHES]) {
  for (const [kind, table] of [[t.own, t.table], [t.shared, t.sharedTable]]) {
    kindBlockers.set(kind, (d: RecordData) => {
      const rs = rows(d, table);
      if (rs.some((r) => int(r, t.pick) === 0)) return `Pick the ${t.pick} in the empty row (Interactions › ${t.heading})`;
      const keys = rs.map((r) => (t.pick === "spell" ? `${int(r, "spell")}/${int(r, "build_max")}` : String(int(r, "item"))));
      return new Set(keys).size < keys.length ? `The same ${t.pick} is in ${t.heading} twice` : null;
    });
  }
}

/** "1 item", "3 spells". */
const count = (t: Trade, n: number) => (n === 1 ? `1 ${t.pick}` : `${n} ${t.things}`);

export type TradeNames = { spells: Lookup; skills: Lookup };

/** Whether the creature has anything to do with the trade: the flag, a shared list, rows of
 *  its own (once read), or another's rows picked. */
export function trades(h: Host, t: Trade, row: Row): boolean {
  const s = sideOf(h.c);
  const own = s.lists.find((x) => x.loaded.kind === t.own);
  return (int(row, "npc_flags") & t.flag) !== 0 || int(row, t.column) > 0 || (!!own && rows(own.edit, t.table).length > 0) || s.promote.some((p) => p.shared === t.shared);
}

// ── The rows ────────────────────────────────────────────────────────────────────────────

const VENDOR_COLUMNS: Col[] = [
  { heading: "Item", help: "The item sold (✏ opens it in the item editor). \"only if\" under it: sold only while that condition holds (✏ opens it in the Conditions editor).", fill: true },
  { heading: "Stock", help: "How many it has; 0 = unlimited." },
  { heading: "Restock", help: "Seconds until a sold-out limited item comes back." },
  { heading: "Order", help: "Move it up or down the vendor's window." },
];
const TRAINER_COLUMNS: Col[] = [
  { heading: "Spell", help: "The spell taught. \"builds a–b\" under it: taught only on those client builds; \"only if\": taught only while that condition holds (✏ opens it in the Conditions editor).", fill: true },
  { heading: "Cost", help: "What the player pays to learn it." },
  { heading: "Level", help: "The level needed to learn it." },
  { heading: "Needs skill", help: "A profession or other skill, and how high, needed to learn it. 0 = none." },
];

/** A vendor's or trainer's rows as a list box. `table` = the list's table; `id` = its id (the
 *  creature's entry for its own rows); `edit` changes its rows. */
function TradeRows(p: {
  h: Host;
  t: Trade;
  names: TradeNames;
  a: Att;
  table: string;
  title: string;
  help: string;
  header: ReactNode;
  note?: ReactNode;
  edit(fn: (list: Row[]) => void): void;
}) {
  const { h, t, a, edit } = p;
  const list = rows(a.edit, p.table);
  const waiting = list.some((r) => int(r, t.pick) === 0);
  const set = (i: number) => (fn: (r: Row) => void) => edit((l) => fn(l[i]));
  const vendor = t.pick === "item";
  const cells = (r: Row, i: number): ReactNode[] => {
    if (vendor) {
      const item = int(r, "item");
      const stock = int(r, "maxcount");
      return [
        <span className="lb-sub" key="item">
          <span className="row nowrap">
            <IdBox value={item} lookup={h.items} onChange={(v) => set(i)((x) => setInt(x, "item", v))} />
          </span>
          <Extras r={r} set={set(i)} from={{ table: p.table, name: h.name }} />
        </span>,
        <span className="row nowrap" key="stock">
          <NumberBox value={stock} min={0} max={255} onChange={(v) => set(i)((x) => setInt(x, "maxcount", v))} />
          {stock === 0 && <span className="weak">unlimited</span>}
        </span>,
        stock > 0 ? (
          <span className="row nowrap" key="restock">
            <NumberBox value={int(r, "incrtime")} min={0} max={4294967295} onChange={(v) => set(i)((x) => setInt(x, "incrtime", v))} />s
          </span>
        ) : (
          <span className="weak" key="restock">—</span>
        ),
        <span className="row nowrap" key="order">
          <button className="icon" disabled={i === 0} title="Move up" onClick={() => edit((l) => swap(l, i - 1, i))}>
            ⏶
          </button>
          <button className="icon" disabled={i + 1 >= list.length} title="Move down" onClick={() => edit((l) => swap(l, i, i + 1))}>
            ⏷
          </button>
        </span>,
      ];
    }
    const skill = int(r, "reqskill");
    return [
      <span className="lb-sub" key="spell">
        <IdBox value={int(r, "spell")} lookup={p.names.spells} onChange={(v) => set(i)((x) => setInt(x, "spell", v))} />
        <Extras r={r} set={set(i)} builds from={{ table: p.table, name: h.name }} />
      </span>,
      <MoneyBox key="cost" value={int(r, "spellcost")} max={4294967295} onChange={(v) => set(i)((x) => setInt(x, "spellcost", v))} />,
      <NumberBox key="level" value={int(r, "reqlevel")} min={0} max={255} onChange={(v) => set(i)((x) => setInt(x, "reqlevel", v))} />,
      <span className="row nowrap" key="skill">
        <IdBox value={skill} lookup={p.names.skills} onChange={(v) => set(i)((x) => setInt(x, "reqskill", v))} />
        {skill !== 0 && (
          <>
            at
            <NumberBox value={int(r, "reqskillvalue")} min={0} max={65535} onChange={(v) => set(i)((x) => setInt(x, "reqskillvalue", v))} />
          </>
        )}
      </span>,
    ];
  };
  return (
    <ListBox
      title={p.title}
      help={p.help}
      header={p.header}
      columns={vendor ? VENDOR_COLUMNS : TRAINER_COLUMNS}
      rows={list.map(cells)}
      empty={vendor ? "Sells nothing" : "Teaches nothing"}
      note={p.note}
      addHover={`Add ${vendor ? "an item" : "a spell"}`}
      addOff={waiting ? `Pick the ${t.pick} in the empty row first` : undefined}
      onAdd={() =>
        edit((l) => {
          const fresh = newRow(a.edit, p.table, { entry: a.loaded.id, ...(vendor ? { slot: Math.max(-1, ...l.map((r) => int(r, "slot"))) + 1 } : {}) });
          if (fresh) l.push(fresh);
        })
      }
      onRemove={(is) =>
        edit((l) => {
          is.forEach((i) => l.splice(i, 1));
          if (vendor) renumber(l);
        })
      }
    />
  );
}

/** The window shows a vendor's items by slot: they follow the order shown. */
const renumber = (l: Row[]) => l.forEach((r, i) => int(r, "slot") !== i && setInt(r, "slot", i));
function swap(l: Row[], a: number, b: number) {
  [l[a], l[b]] = [l[b], l[a]];
  renumber(l);
}

// ── Custom │ Shared… ────────────────────────────────────────────────────────────────────

type Pick = { to: "custom" } | { to: "shared"; id: number } | { to: "theirs"; from: number; who: string; rows: number } | { to: "drop" };

/** "Shared…" for vendors and trainers: the shared lists, then other creatures' own rows. */
function TradeMenu(p: { h: Host; t: Trade; current: number; label: string; on: boolean; onPick(pick: Pick): void }) {
  const { h, t } = p;
  const [open, setOpen] = useState(false);
  const [q, setQ] = useState("");
  const ref = useRef<HTMLButtonElement>(null);
  const sharedLists = useIndex(t.shared, h.c.app.history, open);
  const owns = useIndex(t.own, h.c.app.history, open);
  const found = useMemo(() => {
    if (!sharedLists || !owns) return null;
    const text = q.trim().toLowerCase();
    const n = Number(text);
    const fits = (s: Summary) => !text || s.id === n || s.lc.includes(text);
    return {
      lists: sharedLists.filter((s) => s.id !== p.current && fits(s)).slice(0, 40),
      theirs: owns.filter((s) => s.id !== h.me.id && s.rows > 0 && fits(s)).slice(0, 40),
    };
  }, [sharedLists, owns, q, p.current, h.me.id]);
  const pick = (x: Pick) => {
    p.onPick(x);
    setOpen(false);
  };
  return (
    <>
      <button ref={ref} className={"tab" + (p.on ? " on" : "")} title={`${t.verb === "sell" ? "Sell" : "Teach"} what another ${t.who} does (a change to it reaches both)`} onClick={() => setOpen((x) => !x)}>
        {p.label}
      </button>
      {open && (
        <Popover anchor={ref} onClose={() => setOpen(false)} className="menu" width={360}>
          <SearchBox autoFocus value={q} onChange={setQ} />
          <div className="menu-list scroll">
            {!found && <div className="weak menu-note">Reading the lists…</div>}
            {found?.lists.map((s) => (
              <div key={`s${s.id}`} className="menu-item" title="A shared list" onClick={() => pick({ to: "shared", id: s.id })}>
                {`${s.users === 0 ? "unused" : s.users === 1 ? s.first : `${s.first} +${s.users - 1}`} · ${count(t, s.rows)} · #${s.id}`}
              </div>
            ))}
            {found?.theirs.map((s) => (
              <div
                key={`o${s.id}`}
                className="menu-item"
                title={`On Save its ${t.things} become a shared list that both ${t.verb}`}
                onClick={() => pick({ to: "theirs", from: s.id, who: s.first || `creature ${s.id}`, rows: s.rows })}
              >
                {`${s.first || `creature ${s.id}`} · ${count(t, s.rows)} · its own`}
              </div>
            ))}
            {found && found.lists.length + found.theirs.length === 0 && <div className="weak menu-note">None found</div>}
          </div>
        </Popover>
      )}
    </>
  );
}

/** A box's header: Custom │ Shared… (the second box: Shared… and 🗑), who else uses the list,
 *  its id. `sharing`: the box shows a list others may use. */
function Header(p: { h: Host; t: Trade; id: number; sharing: boolean; label?: string; also?: boolean; a?: Att; onPick(pick: Pick): void }) {
  const { h, t, a } = p;
  const usedByOthers = !!a && shared(a, h.me);
  const [short, hover] = a ? usersText(others(a, h.me)) : ["", ""];
  return (
    <span className="row">
      {!p.also && (
        <button className={"tab" + (p.sharing ? "" : " on")} title={`Its own ${t.things}: only this creature ${t.verb}s them`} onClick={() => p.sharing && p.onPick({ to: "custom" })}>
          Custom
        </button>
      )}
      <TradeMenu h={h} t={t} current={p.sharing ? p.id : 0} label={p.label ?? "Shared… ⏷"} on={p.sharing} onPick={p.onPick} />
      {a && usedByOthers && a.choice === "own" && (
        <>
          <span className="weak">{`a copy just for ${h.name} is made on Save`}</span>
          <button className="small" title={`Keep using the list shared with ${short}`} onClick={() => setTopChoice(h, t.shared, "undecided")}>
            Keep sharing
          </button>
        </>
      )}
      {a && usedByOthers && a.choice !== "own" && (
        <span className={a.choice === "all" ? "amber" : "weak"} title={hover}>
          {a.choice === "all" ? `Changes it for ${short} too` : `Shared with ${short}`}
        </span>
      )}
      {p.id !== 0 && (
        <>
          <span className="mono weak">#{p.id}</span>
          <Copy text={String(p.id)} />
        </>
      )}
      {p.also && (
        <button className="icon" title="Stop using this shared list" onClick={() => p.onPick({ to: "drop" })}>
          🗑
        </button>
      )}
    </span>
  );
}

/** Sells or Teaches: nothing unless the creature is one or has something to sell or teach. */
export function TradeBox(p: { h: Host; t: Trade; row: Row; setRow(fn: (r: Row) => void): void; names: TradeNames; top?: ReactNode }) {
  const { h, t } = p;
  const sharedId = Math.max(0, int(p.row, t.column));
  const { s, a: own, failed } = useTopList(h, t.own, h.me.id);
  const promote = s.promote.find((x) => x.shared === t.shared);
  const ownRows = own ? rows(own.edit, t.table).length : 0;
  const lone = sharedId !== 0 && ownRows === 0 && !promote;
  const theirs = s.lists.find((x) => x.loaded.kind === t.shared && x.loaded.id === sharedId);

  const setColumn = (id: number) => p.setRow((r) => setInt(r, t.column, id));
  const dropShared = (st: ReturnType<typeof sideOf>) => st.lists.filter((x) => x.loaded.kind !== t.shared);
  /** Its own rows as they are, set aside (they go on Save) for Custom to bring back. */
  const aside = (st: ReturnType<typeof sideOf>) => {
    const mine = st.lists.find((x) => x.loaded.kind === t.own);
    if (!mine || rows(mine.edit, t.table).length === 0) return st;
    return {
      ...st,
      kept: [...st.kept.filter((x) => x.loaded.kind !== t.own), mine],
      lists: st.lists.map((x) => (x === mine ? { ...x, edit: change(x.edit, (d) => void rowsMut(d, t.table).splice(0)) } : x)),
    };
  };
  /** Custom: its own rows back from where they were set aside, or `take` (a shared list's
   *  rows, made its own). */
  const toOwn = (st: ReturnType<typeof sideOf>, take?: Row[]) => {
    const kept = st.kept.find((x) => x.loaded.kind === t.own);
    return {
      ...st,
      kept: st.kept.filter((x) => x.loaded.kind !== t.own),
      promote: st.promote.filter((x) => x.shared !== t.shared),
      lists: dropShared(st).map((x) => {
        if (x.loaded.kind !== t.own) return x;
        if (kept) return kept;
        if (!take) return x;
        return {
          ...x,
          edit: change(x.edit, (d) => {
            const mine = rowsMut(d, t.table);
            const blank = newRow(x.edit, t.table, { entry: h.me.id });
            // The shared table has the same columns; a row keeps only the ones this one has.
            for (const r of take) {
              const copy: Row = { ...(blank ?? r) };
              for (const k of Object.keys(copy)) if (k in r && k !== "entry") copy[k] = r[k];
              mine.push(copy);
            }
          }),
        };
      }),
    };
  };

  const apply = async (pick: Pick) => {
    if (pick.to === "shared") {
      update(h.c.setSide, (st) => ({ ...aside(st), promote: st.promote.filter((x) => x.shared !== t.shared) }));
      update(h.c.setSide, (st) => ({ ...st, lists: dropShared(st) }));
      setColumn(pick.id);
    } else if (pick.to === "theirs") {
      update(h.c.setSide, (st) => {
        const next = aside(st);
        return {
          ...next,
          lists: dropShared(next),
          promote: [...st.promote.filter((x) => x.shared !== t.shared), { shared: t.shared, from: pick.from, before: promote?.before ?? sharedId, who: pick.who, rows: pick.rows }],
        };
      });
      setColumn(0);
    } else if (pick.to === "drop") {
      update(h.c.setSide, (st) => ({ ...st, lists: dropShared(st) }));
      setColumn(0);
    } else if (promote) {
      // Back to what it had.
      update(h.c.setSide, (st) => toOwn(st));
      setColumn(promote.before);
    } else {
      const kept = s.kept.some((x) => x.loaded.kind === t.own);
      const theirRows = theirs ? rows(theirs.edit, t.sharedTable) : [];
      let take: Row[] | undefined;
      if (!kept && theirRows.length > 0) {
        const n = theirRows.length;
        const [short, hover] = usersText(theirs ? others(theirs, h.me) : []);
        const answer = await ask({
          title: `Its own ${t.things}`,
          body: <span title={hover}>{`${h.name} ${t.verb}s list ${sharedId}, shared with ${short}. Take its ${n === 1 ? t.pick : `${n} ${t.things}`} along?`}</span>,
          esc: "cancel",
          buttons: [
            { key: "copy", label: n === 1 ? `Take its ${t.pick}` : `Take its ${n} ${t.things}`, submit: true, hover: `They become ${h.name}'s own; the others keep the shared list` },
            { key: "empty", label: "Start empty", hover: `${h.name} stops using the list and starts with nothing of its own` },
            { key: "cancel", label: "Cancel", hover: "Keep sharing" },
          ],
        });
        if (answer === "cancel") return;
        if (answer === "copy") take = theirRows;
      }
      update(h.c.setSide, (st) => toOwn(st, take));
      setColumn(0);
    }
  };

  // "Just for <Name>" on the one box showing a shared list: its rows (as edited) become the
  // creature's own.
  const justForMe = lone && !!theirs && theirs.choice === "own" && shared(theirs, h.me);
  useEffect(() => {
    if (!justForMe || !theirs) return;
    update(h.c.setSide, (st) => toOwn(st, rows(theirs.edit, t.sharedTable)));
    setColumn(0);
  }, [justForMe]); // eslint-disable-line react-hooks/exhaustive-deps

  if (!trades(h, t, p.row)) return null;
  if (!own) {
    return (
      <>
        {p.top}
        <ListWaiting title={t.heading} failed={failed} />
      </>
    );
  }
  const ownBox = (
    <TradeRows
      h={h}
      t={t}
      names={p.names}
      a={own}
      table={t.table}
      title={t.heading}
      help={t.help}
      header={<Header h={h} t={t} id={ownRows > 0 ? h.me.id : 0} sharing={false} onPick={(x) => void apply(x)} />}
      edit={(fn) => void editTop(h, t.own, t.heading, (d) => fn(rowsMut(d, t.table)))}
    />
  );
  return (
    <>
      {p.top}
      {promote ? (
        <ListBox
          title={t.heading}
          help={t.help}
          header={<Header h={h} t={t} id={0} sharing label={`Shared: ${promote.who} ⏷`} onPick={(x) => void apply(x)} />}
          columns={[]}
          rows={[]}
          empty={`On Save, ${promote.who}'s ${count(t, promote.rows)} become a shared list that both ${t.verb}.`}
        />
      ) : lone ? (
        <SharedBox h={h} t={t} names={p.names} id={sharedId} title={t.heading} help={t.help} onPick={(x) => void apply(x)} />
      ) : (
        <>
          {ownBox}
          {sharedId !== 0 && <SharedBox h={h} t={t} names={p.names} id={sharedId} title={t.also} help={t.alsoHelp} also onPick={(x) => void apply(x)} />}
        </>
      )}
    </>
  );
}

/** The shared list's box: the only one, or (`also`) the second. */
function SharedBox(p: { h: Host; t: Trade; names: TradeNames; id: number; title: string; help: string; also?: boolean; onPick(pick: Pick): void }) {
  const { h, t } = p;
  const { a, failed } = useTopList(h, t.shared, p.id);
  if (!a) return <ListWaiting title={p.title} failed={failed} />;
  return (
    <TradeRows
      h={h}
      t={t}
      names={p.names}
      a={a}
      table={t.sharedTable}
      title={p.title}
      help={p.help}
      header={<Header h={h} t={t} id={p.id} sharing also={p.also} a={a} onPick={p.onPick} />}
      edit={(fn) => void editTop(h, t.shared, p.title, (d) => fn(rowsMut(d, t.sharedTable)))}
    />
  );
}
