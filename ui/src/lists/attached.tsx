// Lists edited in place, beside a record: what every list box shares, whatever its rows are
// (loot.tsx, weapons.tsx, suffixes.tsx, trade.tsx, spells.tsx, ai.tsx, gossip/ draw the rows). A list is
// read beside the record, edited in its box, and saved with the record as one history entry
// (src/web/lists.rs).
//
//   attachments: [listsAttachment("item")]            in the spec: saves the lists with it
//
// What it holds:
// - The lists' state, kept in the editor's `side` (reset when the record is read again): each
//   list as read and as edited, and what was answered about sharing it.
// - Reading a record's own list (`useTopList`) and one opened inside another (`loadNested`).
// - Editing (`editTop`, `editNested`): the first change to a list others use asks: Change it
//   for all N (Submit) │ Just for <Name> (a copy of its own, made on Save) │ Cancel (the
//   change isn't made).
// - A list box's header: Custom (its own list) │ Shared… (another's; searchable by who uses
//   it), "Shared with N others" (`SourceHeader`).

import { useEffect, useMemo, useRef, useState } from "react";
import { call, useTopic, type AppState } from "../bridge";
import { change, fromWire, int, RecordData, Row, rows, same, toWire, WireRecord } from "../data/record";
import { useReading } from "../editor/settle";
import type { Attachment, Ctx } from "../editor/spec";
import { Copy, Popover } from "../kit/basics";
import { Lookup, SearchBox } from "../kit/boxes";
import type { Target } from "../kit/opener";
import { notify } from "../kit/toasts";
import { ask } from "../kit/windows";

// ── The lists' state (in the editor's `side`, key "lists") ──────────────────────────────────────

export type User = { kind: string; id: number; name: string; text: string };
/** What an AI events list reads besides its rows: ids free for new events. */
export type AiInfo = { free_ids: number[] };
/** `gossip`: a gossip menu's extras (lists/gossip/). `ai`: AI events' extras. */
export type ListData = {
  kind: string;
  id: number;
  /** The patch the server runs: of rows limited to patches, the ones it reads. */
  patch: number;
  record: RecordData;
  users: User[];
  refs: Map<number, [number, number][]>;
  gossip: any | null;
  ai: AiInfo | null;
};
export type Choice = "undecided" | "all" | "own";
export type Att = { loaded: ListData; edit: RecordData; choice: Choice };
/** A list opened inside another (a shared drop list a loot row rolls). */
export type Nest = Att & { parent: [string, number] };
export type ListsSide = {
  lists: Att[];
  nested: Nest[];
  /** Shared drop lists shown open: "parentKind/parentId>id". */
  open: string[];
  /** Reads under way ("t:kind/id", "n:kind/id"), or failed ("x:…"). */
  reading: string[];
  /** The gossip menus stepped into from the record's own (⏵ on an option), in order. */
  trail: number[];
  /** The next npc_text id handed to a new gossip text before Save (one counter for every
   *  menu of the save; broadcast texts: lists/text/rows.ts). */
  alloc: { text: number } | null;
  /** The record's own lists, as edited, set aside when it picked a shared one instead
   *  (Shared…): Custom puts them back as they were. Gone when the record is read again. */
  kept: Att[];
  /** Another creature's own vendor items or trainer spells picked under Shared…
   *  (lists/trade.tsx): on Save they become a shared list both use. */
  promote: Promote[];
};
/** `shared`: the shared kind they become; `from`: whose own rows; `before`: the shared list
 *  the record named until then; `who` and `rows`: for the box's note. */
export type Promote = { shared: string; from: number; before: number; who: string; rows: number };
const EMPTY: ListsSide = { lists: [], nested: [], open: [], reading: [], trail: [], alloc: null, kept: [], promote: [] };

/** Whose lists they are: the record's kind as forge's users name it ("item", "creature",
 *  "object") and its id. */
export type Me = { kind: string; id: number };

/** What a list box needs from its editor. */
export type Host = {
  c: Ctx<any>;
  me: Me;
  /** The record's name ("Just for <Name>"). */
  name: string;
  /** "item": "only this item uses it". */
  noun: string;
  items: Lookup;
  listNames: Map<string, string>;
  /** The dropping creature's rank, for Suggest (kill loot only). */
  rank?: number;
};

export const REF = "reference";
export const key = (kind: string, id: number) => `${kind}/${id}`;
const parse = (raw: any): ListData => ({
  kind: raw.kind,
  id: raw.id,
  patch: raw.patch ?? 0,
  record: fromWire(raw.record as WireRecord),
  users: raw.users,
  refs: new Map(raw.references),
  gossip: raw.gossip ?? null,
  ai: raw.ai ?? null,
});
export const tableOf = (a: { loaded: ListData }) => a.loaded.record.parts[0]?.table ?? "";
export const listRows = (a: Att) => rows(a.edit, tableOf(a));
export const changed = (a: Att) => !same(a.edit, a.loaded.record);
const fresh = (a: Att) => a.loaded.id === 0;
export const others = (a: Att, me: Me) => a.loaded.users.filter((u) => !(u.kind === me.kind && u.id === me.id));
export const shared = (a: Att, me: Me) => !fresh(a) && others(a, me).length > 0;
const pending = (a: Att, me: Me) => (fresh(a) ? listRows(a).length > 0 : changed(a) || (a.choice === "own" && shared(a, me)));
const ownCopy = (a: Att, me: Me) => fresh(a) || (a.choice === "own" && shared(a, me));
/** Who else uses a nested list, besides the list it's inside. */
export const nestOthers = (n: Nest) => n.loaded.users.filter((u) => !(u.kind === "list" && u.name === n.parent[0] && u.id === n.parent[1]));
const nestPending = (n: Nest) => changed(n) || n.choice === "own";

export const sideOf = (c: Ctx<any>): ListsSide => ({ ...EMPTY, ...c.side.lists });
export type SetSide = Ctx<any>["setSide"];
export const update = (set: SetSide, fn: (s: ListsSide) => ListsSide) => set("lists", (old?: ListsSide) => fn({ ...EMPTY, ...old }));

/** "A", "A and B", "A, B and 3 more"; the hover lists up to 40. */
export function usersText(users: User[]): [string, string] {
  // Just how many (rule: "Shared with 3 others"); who they are is in the hover.
  const short = `${users.length} other${users.length === 1 ? "" : "s"}`;
  const hover = users.slice(0, 40).map((u) => u.text);
  if (users.length > 40) hover.push(`… and ${users.length - 40} more`);
  return [short, hover.join("\n")];
}

/** Whether a change to the list `p` (or one inside it) reaches other records. */
export function reachesOthers(s: ListsSide, me: Me, p: [string, number]): boolean {
  let at = p;
  for (let i = 0; i < 16; i++) {
    const a = s.lists.find((x) => x.loaded.kind === at[0] && x.loaded.id === at[1]);
    if (a) return shared(a, me) && a.choice !== "own";
    const n = s.nested.find((x) => x.loaded.kind === at[0] && x.loaded.id === at[1]);
    if (!n || n.choice === "own") return false;
    if (nestOthers(n).length > 0) return true;
    at = n.parent;
  }
  return false;
}

export function depth(s: ListsSide, n: Nest): number {
  let d = 1;
  let at = n.parent;
  for (;;) {
    const p = s.nested.find((x) => x.loaded.kind === at[0] && x.loaded.id === at[1]);
    if (!p || d > 16) return d;
    d++;
    at = p.parent;
  }
}

/** What Save sends: nested lists deepest first (a copy is made before the list pointing at
 *  it), then the record's own. */
export function saves(s: ListsSide, me: Me) {
  const copies = new Set(s.nested.filter((n) => n.choice === "own").map((n) => key(...n.parent)));
  const nested = s.nested
    .filter((n) => nestPending(n) || copies.has(key(n.loaded.kind, n.loaded.id)))
    .sort((a, b) => depth(s, b) - depth(s, a));
  const out: { kind: string; id: number; record: unknown; own: boolean; parent: [string, number] | null }[] = nested.map((n) => ({
    kind: n.loaded.kind,
    id: n.loaded.id,
    record: toWire(n.edit),
    own: n.choice === "own",
    parent: n.parent,
  }));
  for (const a of s.lists) {
    if (pending(a, me) || copies.has(key(a.loaded.kind, a.loaded.id))) {
      out.push({ kind: a.loaded.kind, id: a.loaded.id, record: toWire(a.edit), own: ownCopy(a, me), parent: null });
    }
  }
  return out;
}

/** Why a list of another kind can't be saved (a gossip menu: lists/gossip/ registers its
 *  own); loot lists use `lootBlocker`. */
export const kindBlockers = new Map<string, (edit: RecordData) => string | null>();
const blockerOf = (a: Att) => (kindBlockers.get(a.loaded.kind) ?? ((d: RecordData) => lootBlocker(rows(d, tableOf(a)))))(a.edit);

/** Why a loot list's rows can't be saved. */
function lootBlocker(rs: Row[]): string | null {
  if (rs.some((r) => int(r, "item") === 0 && int(r, "mincountOrRef") >= 0)) return "Pick the item in the empty row";
  const seen = new Set<string>();
  for (const r of rs) {
    const k = ["item", "groupid", "patch_min", "patch_max"].map((c) => int(r, c)).join("/");
    if (seen.has(k)) return "The same item is in one group twice";
    seen.add(k);
  }
  return null;
}

/** The spec's attachment: its lists are saved with the record. `owner` = the record's kind as
 *  forge names list users ("item", "creature", "object"). */
export function listsAttachment<X>(owner: string): Attachment<X> {
  const me = (c: Ctx<X>): Me => ({ kind: owner, id: c.loaded.id });
  return {
    key: "lists",
    dirty: (s: ListsSide | undefined, c) => !!s && (saves(s, me(c)).length > 0 || (s.promote ?? []).length > 0),
    blocker: (s: ListsSide | undefined, c) => {
      if (!s) return null;
      const m = me(c);
      for (const a of s.lists) if (pending(a, m)) {
        const b = blockerOf(a);
        if (b) return b;
      }
      for (const n of s.nested) if (nestPending(n)) {
        const b = blockerOf(n);
        if (b) return b;
      }
      return null;
    },
    args: (s: ListsSide | undefined, c) => ({
      lists: s ? saves(s, me(c)) : [],
      promote: (s?.promote ?? []).map((p) => ({ shared: p.shared, from: p.from })),
    }),
  };
}

// ── Reading ─────────────────────────────────────────────────────────────────────────────────────

export function loadTop(set: SetSide, kind: string, id: number) {
  const tag = `t:${kind}/${id}`;
  update(set, (s) => ({
    ...s,
    lists: s.lists.filter((a) => a.loaded.kind !== kind),
    reading: [...s.reading.filter((r) => !r.slice(2).startsWith(`${kind}/`) || r[0] === "n"), tag],
  }));
  call("list.load", { kind, id }).then(
    (raw) => {
      const l = parse(raw);
      update(set, (s) =>
        s.reading.includes(tag)
          ? {
              ...s,
              reading: s.reading.filter((r) => r !== tag),
              lists: [...s.lists.filter((a) => a.loaded.kind !== kind), { loaded: l, edit: l.record, choice: l.id === 0 ? "own" : "undecided" }],
            }
          : s,
      );
    },
    (e: Error) => {
      notify(`Reading ${kind} ${id}: ${e.message}`);
      update(set, (s) => ({ ...s, reading: s.reading.map((r) => (r === tag ? `x:${kind}/${id}` : r)) }));
    },
  );
}

export function loadNested(set: SetSide, kind: string, id: number, parent: [string, number]) {
  const tag = `n:${kind}/${id}`;
  update(set, (s) => ({ ...s, reading: [...s.reading, tag] }));
  call("list.load", { kind, id }).then(
    (raw) => {
      const l = parse(raw);
      update(set, (s) =>
        s.reading.includes(tag)
          ? {
              ...s,
              reading: s.reading.filter((r) => r !== tag),
              nested: s.nested.some((n) => n.loaded.kind === kind && n.loaded.id === id)
                ? s.nested
                : [...s.nested, { loaded: l, edit: l.record, choice: "undecided", parent }],
            }
          : s,
      );
    },
    (e: Error) => {
      notify(`Reading ${kind === REF ? "shared drop list" : kind} ${id}: ${e.message}`);
      update(set, (s) => ({ ...s, reading: s.reading.map((r) => (r === tag ? `x:${kind}/${id}` : r)) }));
    },
  );
}

/** Every list of a kind (for Shared… and the shared drop lists a row can roll), read once
 *  per history state. */
export type Summary = { id: number; rows: number; users: number; first: string; lc: string };
const indexes = new Map<string, { at: number; p: Promise<Summary[]> }>();
export function useIndex(kind: string, history: number, wanted: boolean): Summary[] | null {
  const [got, setGot] = useState<{ k: string; v: Summary[] } | null>(null);
  const k = `${kind}@${history}`;
  useEffect(() => {
    if (!wanted) return;
    let have = indexes.get(kind);
    if (!have || have.at !== history) {
      const p = call<[number, number, number, string, string][]>("list.index", { kind }).then((all) =>
        all.map(([id, rows, users, first, lc]) => ({ id, rows, users, first, lc })),
      );
      indexes.set(kind, (have = { at: history, p }));
      p.catch(() => indexes.delete(kind));
    }
    let live = true;
    have.p.then((v) => live && setGot({ k, v }), () => {});
    return () => {
      live = false;
    };
  }, [k, wanted]); // eslint-disable-line react-hooks/exhaustive-deps
  return got?.k === k ? got.v : null;
}

/** The lists of a kind as an IdBox's lookup: each named by what the index says first (its
 *  first user), else by `unnamed` ("Menu 7"); read again when the history moves. */
export function useListLookup(kind: string, target: Target, unnamed: (s: Summary) => string): Lookup {
  const history = useTopic<AppState>("app")?.history ?? 0;
  const all = useIndex(kind, history, true);
  return useMemo(() => new Lookup((all ?? []).map((s) => [s.id, s.first || unnamed(s)]), target), [all]); // eslint-disable-line react-hooks/exhaustive-deps
}

// ── Editing (asks first when the change reaches others) ─────────────────────────────────────────

const NOUN: Record<string, string> = { reference: "list", gossip: "menu", suffixes: "list" };
const nounOf = (kind: string) => NOUN[kind] ?? "table";

export function listTitle(names: Map<string, string>, kind: string, id: number) {
  return names.get(key(kind, id)) ?? (kind === REF ? `Shared drop list ${id}` : `${kind} ${id}`);
}

/** Change a record's own list (the one of `kind`); resolves with whether it was changed. */
export async function editTop(h: Host, kind: string, boxTitle: string, fn: (d: RecordData) => void): Promise<boolean> {
  const a = sideOf(h.c).lists.find((x) => x.loaded.kind === kind);
  if (!a) return false;
  const next = change(a.edit, fn);
  let choice = a.choice;
  if (choice === "undecided" && shared(a, h.me) && !same(next, a.loaded.record)) {
    const o = others(a, h.me);
    const n = o.length;
    const [short, hover] = usersText(o);
    const pick = await ask({
      title: `Change a shared ${nounOf(kind)}?`,
      body: (
        <span title={hover}>
          {`${boxTitle} ${a.loaded.id} is shared with ${short}. A change here changes it for ${n === 1 ? "it" : "all of them"} too.`}
        </span>
      ),
      esc: "cancel",
      buttons: [
        { key: "all", label: `Change it for all ${n + 1}`, submit: true },
        { key: "own", label: `Just for ${h.name}`, hover: `Save makes a copy under a new id that only this ${h.noun} uses` },
        { key: "cancel", label: "Cancel", hover: "The change isn't made" },
      ],
    });
    if (pick === "cancel") return false;
    choice = pick as Choice;
  }
  update(h.c.setSide, (s) => ({
    ...s,
    lists: s.lists.map((x) => (x.loaded.kind === kind && x.loaded.id === a.loaded.id ? { ...x, choice, edit: change(x.edit, fn) } : x)),
  }));
  return true;
}

/** Change a nested list. */
export async function editNested(h: Host, kind: string, id: number, title: string, fn: (d: RecordData) => void): Promise<boolean> {
  const s = sideOf(h.c);
  const n = s.nested.find((x) => x.loaded.kind === kind && x.loaded.id === id);
  if (!n) return false;
  const next = change(n.edit, fn);
  let choice = n.choice;
  const o = nestOthers(n);
  if (choice === "undecided" && !same(next, n.loaded.record) && (o.length > 0 || reachesOthers(s, h.me, n.parent))) {
    const canOwn = !reachesOthers(s, h.me, n.parent);
    const [short, hover] = usersText(o);
    const pick = await ask({
      title: `Change a shared ${nounOf(kind)}?`,
      body: (
        <>
          <div title={hover}>
            {o.length === 0
              ? `${title} sits inside a list other ${h.noun}s use too: a change here reaches them.`
              : `${title} is shared with ${short}. A change here changes it for them too.`}
          </div>
          {!canOwn && <div className="weak">{`To change it just for ${h.name}, first make the list it's in its own (Custom).`}</div>}
        </>
      ),
      esc: "cancel",
      buttons: [
        { key: "all", label: "Change it for all", submit: true },
        ...(canOwn ? [{ key: "own", label: `Just for ${h.name}`, hover: "Save makes a copy under a new id, used only from here" }] : []),
        { key: "cancel", label: "Cancel", hover: "The change isn't made" },
      ],
    });
    if (pick === "cancel") return false;
    choice = pick as Choice;
  }
  update(h.c.setSide, (st) => ({
    ...st,
    nested: st.nested.map((x) => (x.loaded.kind === kind && x.loaded.id === id ? { ...x, choice, edit: change(x.edit, fn) } : x)),
  }));
  return true;
}

// ── A record's own list ─────────────────────────────────────────────────────────────────────────

/** "Shared…": a searchable menu of the kind's lists by who uses them. */
export function SharedMenu(p: { kind: string; current: number; label: string; on?: boolean; history: number; onPick(id: number): void }) {
  const [open, setOpen] = useState(false);
  const [q, setQ] = useState("");
  const ref = useRef<HTMLButtonElement>(null);
  const all = useIndex(p.kind, p.history, open);
  const found = useMemo(() => {
    if (!all) return [];
    const t = q.trim().toLowerCase();
    const n = Number(t);
    return all.filter((s) => s.id !== p.current && (!t || s.id === n || s.lc.includes(t))).slice(0, 60);
  }, [all, q, p.current]);
  const text = (s: Summary) =>
    `${s.users === 0 ? "unused" : s.users === 1 ? s.first : `${s.first} +${s.users - 1}`} · ${s.rows === 1 ? "1 row" : `${s.rows} rows`} · #${s.id}`;
  return (
    <>
      <button ref={ref} className={"tab" + (p.on ? " on" : "")} title="Use a list others use too (a change to it reaches them all)" onClick={() => setOpen((x) => !x)}>
        {p.label}
      </button>
      {open && (
        <Popover anchor={ref} onClose={() => setOpen(false)} className="menu" width={340}>
          <SearchBox autoFocus value={q} onChange={setQ} />
          <div className="menu-list scroll">
            {!all && <div className="weak menu-note">Reading the lists…</div>}
            {found.map((s) => (
              <div
                key={s.id}
                className="menu-item"
                onClick={() => {
                  p.onPick(s.id);
                  setOpen(false);
                }}
              >
                {text(s)}
              </div>
            ))}
            {all && found.length === 0 && <div className="weak menu-note">None found</div>}
          </div>
        </Popover>
      )}
    </>
  );
}

/** A record's own list of `kind` (named by `current`), read beside it when it changes: the
 *  side's state, the list once read (`a`), and whether it's still to come or failed. */
export function useTopList(h: Host, kind: string, current: number, alsoWaiting = false) {
  const s = sideOf(h.c);
  const a = s.lists.find((x) => x.loaded.kind === kind);
  const stale = !a || (a.loaded.id === 0 ? current !== 0 : a.loaded.id !== current);
  const failed = s.reading.includes(`x:${kind}/${current}`);
  const tagged = failed || s.reading.includes(`t:${kind}/${current}`);
  useEffect(() => {
    if (stale && !tagged) loadTop(h.c.setSide, kind, current);
  }, [stale, tagged, kind, current]); // eslint-disable-line react-hooks/exhaustive-deps
  useReading((stale && !failed) || alsoWaiting);
  return { s, a: stale ? undefined : a, failed };
}

/** Sets how a change to the record's own list of `kind` is saved. */
export function setTopChoice(h: Host, kind: string, choice: Choice) {
  update(h.c.setSide, (st) => ({ ...st, lists: st.lists.map((x) => (x.loaded.kind === kind ? { ...x, choice } : x)) }));
}

/** Custom on a shared list: take its rows along (a copy made on Save) or start an empty one of
 *  its own (the record's column goes to 0 until something is added). An empty shared list
 *  needs no question. */
async function toCustom(h: Host, kind: string, a: Att, what: string, onPick: (id: number) => void) {
  // Its own list from before Shared… was picked: back as it was, edits and all.
  const own = sideOf(h.c).kept.find((x) => x.loaded.kind === kind);
  if (own) {
    onPick(own.loaded.id);
    update(h.c.setSide, (st) => ({ ...st, lists: [...st.lists.filter((x) => x.loaded.kind !== kind), own], kept: st.kept.filter((x) => x !== own) }));
    return;
  }
  const n = listRows(a).length;
  if (n === 0) return setTopChoice(h, kind, "own");
  const [short, hover] = usersText(others(a, h.me));
  const pick = await ask({
    title: `Its own ${what}`,
    body: <span title={hover}>{`${h.name} shares ${what} ${a.loaded.id} with ${short}. Take its ${n === 1 ? "row" : `${n} rows`} along?`}</span>,
    esc: "cancel",
    buttons: [
      { key: "copy", label: n === 1 ? "Take its row" : `Take its ${n} rows`, submit: true, hover: `Save makes a copy just for ${h.name}; the others keep using the shared one` },
      { key: "empty", label: "Start empty", hover: `${h.name} stops using it and gets an empty ${what} of its own` },
      { key: "cancel", label: "Cancel", hover: "Keep sharing" },
    ],
  });
  if (pick === "copy") setTopChoice(h, kind, "own");
  else if (pick === "empty") onPick(0);
}

/** Shared… picked another list: the record's own one (if that's what it had, with rows or
 *  edits) is set aside for Custom to bring back. */
function pickShared(h: Host, kind: string, a: Att, id: number, onPick: (id: number) => void) {
  const own = !shared(a, h.me) || a.choice === "own";
  const worth = listRows(a).length > 0 || changed(a);
  onPick(id);
  if (own && worth) update(h.c.setSide, (st) => ({ ...st, kept: [...st.kept.filter((x) => x.loaded.kind !== kind), a] }));
}

/** A list box's header controls for the record's own list: Custom │ Shared…, who else uses it
 *  (amber once changed for them too), "a copy just for <Name>" + Keep sharing, and its id.
 *  `what` = what the list is called ("list", "menu", "weapon set"); `onPick`: another list
 *  was picked under Shared…. */
export function SourceHeader(p: { h: Host; kind: string; a: Att; current: number; what: string; onPick(id: number): void }) {
  const { h, a, kind } = p;
  const isShared = shared(a, h.me) && a.choice !== "own";
  const [short, hover] = usersText(others(a, h.me));
  return (
    <span className="row">
      <button className={"tab" + (isShared ? "" : " on")} title={`Its own ${p.what}: only this ${h.noun} uses it`} onClick={() => isShared && void toCustom(h, kind, a, p.what, p.onPick)}>
        Custom
      </button>
      <SharedMenu kind={kind} current={p.current} history={h.c.app.history} label="Shared… ⏷" on={isShared} onPick={(id) => pickShared(h, kind, a, id, p.onPick)} />
      {shared(a, h.me) && a.choice === "own" && (
        <>
          <span className="weak">{`a copy just for ${h.name} is made on Save`}</span>
          <button className="small" title={`Keep using the ${p.what} shared with ${short}`} onClick={() => setTopChoice(h, kind, changed(a) ? "all" : "undecided")}>
            Keep sharing
          </button>
        </>
      )}
      {isShared &&
        (a.choice === "all" && changed(a) ? (
          <span className="amber" title={hover}>{`Changes it for ${short} too`}</span>
        ) : (
          <span className="weak" title={hover}>{`Shared with ${short}`}</span>
        ))}
      {p.current !== 0 && (
        <>
          <span className="mono weak">#{p.current}</span>
          <Copy text={String(p.current)} />
        </>
      )}
    </span>
  );
}

/** How many rows a record's own list of `kind` has, as edited (0 while it's read). */
export function rowCount(c: Ctx<any>, kind: string): number {
  const a = sideOf(c).lists.find((x) => x.loaded.kind === kind);
  return a ? listRows(a).length : 0;
}

/** While the record's own list of `kind` is read (or couldn't be). */
export function ListWaiting(p: { title: string; failed: boolean }) {
  return (
    <div className="listbox">
      <span className="weak lb-empty">{p.failed ? `${p.title}: couldn't be read` : `${p.title}: reading…`}</span>
    </div>
  );
}
