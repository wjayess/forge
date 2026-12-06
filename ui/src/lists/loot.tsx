// Loot lists edited in place, for any editor (an item's contents and disenchant table now; a
// chest's loot and a creature's drops next): the list is read beside the record, edited in
// its box, and saved with the record as one history entry (src/web/lists.rs).
//
//   attachments: [listsAttachment("item")]            in the spec: saves the lists with it
//   <LootBox h={host} kind="disenchant" column="disenchant_id" … />   in a section
//
// What a box does:
// - Custom (its own list) │ Shared… (another's; searchable by who uses it); a list
//   only it uses (by its entry) has neither, just its id.
// - The first change to a list others use asks: Change it for all N (white) │ Just for <Name>
//   (a copy of its own, made on Save) │ Cancel (the change isn't made).
// - Rows: Item │ Chance (+ Suggest) │ Quest │ Count │ Group; + adds an item, an item in a group,
//   or a shared drop list; ⏵ on a shared drop list's row opens it under the box, edited in place
//   too (up to 4 deep), with its name (Name… / Rename…).

import { ReactNode, useEffect, useMemo, useRef, useState } from "react";
import { call } from "../bridge";
import { change, float, fromWire, int, newRow, RecordData, Row, rows, rowsMut, same, setFloat, setInt, toWire, trim, WireRecord } from "../data/record";
import { useReading } from "../editor/settle";
import type { Attachment, Ctx } from "../editor/spec";
import { Copy, Cut, EditMark, Popover } from "../kit/basics";
import { Check, IdBox, Lookup, NumberBox, SearchBox, TextBox } from "../kit/boxes";
import { Col, ListBox } from "../kit/layout";
import { notify } from "../kit/toasts";
import { ask } from "../kit/windows";

// ── The lists' state (in the editor's `side`, key "lists") ──────────────────────────────

export type User = { kind: string; id: number; name: string; text: string };
/** What an AI events list reads besides its rows: what its conditions check, and ids free for
 *  new events. */
export type AiInfo = { conditions: Record<string, string>; free_ids: number[] };
/** `gossip`: a gossip menu's extras (lists/gossip.tsx). `scripts`: the steps of the scripts a
 *  spell list or AI events run, by script id (read only). `ai`: AI events' extras. */
export type ListData = {
  kind: string;
  id: number;
  record: RecordData;
  users: User[];
  refs: Map<number, [number, number][]>;
  gossip: any | null;
  scripts: Record<string, string[]>;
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
  /** The next npc_text and broadcast_text ids handed to new gossip texts before Save (one
   *  counter for every menu of the save). */
  alloc: { text: number; broadcast: number } | null;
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
  /** ✏ beside an item. */
  openItem(id: number): void;
  listNames: Map<string, string>;
  /** The dropping creature's rank, for Suggest (kill loot only). */
  rank?: number;
};

const REF = "reference";
export const key = (kind: string, id: number) => `${kind}/${id}`;
const parse = (raw: any): ListData => ({
  kind: raw.kind,
  id: raw.id,
  record: fromWire(raw.record as WireRecord),
  users: raw.users,
  refs: new Map(raw.references),
  gossip: raw.gossip ?? null,
  scripts: raw.scripts ?? {},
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
  // Just how many (Jacob's rule: "Shared with 3 others"); who they are is in the hover.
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

function depth(s: ListsSide, n: Nest): number {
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

/** Why a list of another kind can't be saved (a gossip menu: lists/gossip.tsx registers its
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

// ── Reading ─────────────────────────────────────────────────────────────────────────────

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

/** Blizzard's usual chance for an item (Suggest), asked once per item, rank and grouping. */
type Suggestion = { chance: number; why: string };
const suggestions = new Map<string, Promise<Suggestion | null>>();
function suggestion(item: number, rank: number | undefined, grouped: boolean): Promise<Suggestion | null> {
  const k = `${item}/${rank ?? ""}/${grouped}`;
  let p = suggestions.get(k);
  if (!p) suggestions.set(k, (p = call<Suggestion | null>("loot.suggest", { item, rank: rank ?? null, grouped }).catch(() => null)));
  return p;
}
function useSuggestion(item: number, rank: number | undefined, grouped: boolean) {
  const k = `${item}/${rank ?? ""}/${grouped}`;
  const [got, setGot] = useState<{ k: string; s: Suggestion | null } | null>(null);
  useEffect(() => {
    if (!item) return;
    let live = true;
    void suggestion(item, rank, grouped).then((s) => live && setGot({ k, s }));
    return () => {
      live = false;
    };
  }, [k]); // eslint-disable-line react-hooks/exhaustive-deps
  return { ready: got?.k === k, s: got?.k === k ? got.s : null };
}

// ── Editing (asks first when the change reaches others) ─────────────────────────────────

const NOUN: Record<string, string> = { reference: "list", gossip: "menu" };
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
        { key: "all", label: `Change it for all ${n + 1}`, white: true },
        { key: "own", label: `Just for ${h.name}`, hover: `Save makes a copy under a new id that only this ${h.noun} uses` },
        { key: "cancel", label: "Cancel", hover: "Put the change back" },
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
        { key: "all", label: "Change it for all", white: true },
        ...(canOwn ? [{ key: "own", label: `Just for ${h.name}`, hover: "Save makes a copy under a new id, used only from here" }] : []),
        { key: "cancel", label: "Cancel", hover: "Put the change back" },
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

// ── The rows ────────────────────────────────────────────────────────────────────────────

const COLUMNS: Col[] = [
  { heading: "Item", help: "The item that drops (✏ opens it in the item editor). A shared drop list's row rolls that whole list instead (⏵ opens it under the box; its items show on hover).", fill: true },
  { heading: "Chance", help: "Its chance to drop, in percent, rolled on its own for each kill or opening. In a group: its share of the group's one drop (0 = an equal share of what the others leave). Suggest puts in what Blizzard's loot usually gives an item like it (hover it for where the number comes from)." },
  { heading: "Quest", help: "On: it only drops for players on a quest that needs it (and only while they still need some)." },
  { heading: "Count", help: "How many drop at once: a random number in this range. For a shared drop list: how many times the list is rolled." },
  { heading: "Group", help: "0 = it drops on its own chance. 1 and up: exactly one item of that group drops each time (picked by the group's chances); past 100% the later ones never drop. + makes a new group." },
];

const isRef = (r: Row) => int(r, "mincountOrRef") < 0;

function Suggest(p: { item: number; rank?: number; grouped: boolean; onPick(chance: number): void }) {
  const { ready, s } = useSuggestion(p.item, p.rank, p.grouped);
  const why = p.item === 0 ? "Pick the item first" : !ready ? "Reading Blizzard's loot chances…" : "Nothing like it drops in Blizzard's loot";
  return (
    <button className="small" disabled={!s} title={s ? `${trim(s.chance)}%: ${s.why}` : why} onClick={() => s && p.onPick(s.chance)}>
      Suggest
    </button>
  );
}

/** A row's patch range when it's limited (a trainer's spell: `builds`, the client builds),
 *  and its condition (read only). */
export function Extras({ r, set, builds }: { r: Row; set: (fn: (r: Row) => void) => void; builds?: boolean }) {
  const [min, max, top, word] = builds ? ["build_min", "build_max", 5875, "builds"] : ["patch_min", "patch_max", 10, "patches"];
  const limited = min in r && (int(r, min) !== 0 || int(r, max) !== top);
  const cond = int(r, "condition_id");
  if (!limited && cond === 0) return null;
  return (
    <span className="row">
      {limited && (
        <>
          <span className="weak">{word}</span>
          <NumberBox width={builds ? 55 : 40} value={int(r, min)} min={0} max={top} onChange={(v) => set((x) => setInt(x, min, v))} />
          –
          <NumberBox width={builds ? 55 : 40} value={int(r, max)} min={0} max={top} onChange={(v) => set((x) => setInt(x, max, v))} />
        </>
      )}
      {cond !== 0 && <span className="weak">condition {cond}</span>}
    </span>
  );
}

/** + : an item, an item in a group, an item in a new group, or a shared drop list. */
function AddMenu(p: { groups: number[]; taken: Set<number>; names: Map<string, string>; history: number; close(): void; add(group: number): void; addRef(id: number): void }) {
  const [refs, setRefs] = useState(false);
  const [q, setQ] = useState("");
  const all = useIndex(REF, p.history, refs);
  const next = Math.max(0, ...p.groups) + 1;
  const found = useMemo(() => {
    if (!all) return [];
    const t = q.trim().toLowerCase();
    const n = Number(t);
    const out: Summary[] = [];
    for (const s of all) {
      const named = p.names.get(key(REF, s.id));
      if (t && !(s.id === n || s.lc.includes(t) || named?.toLowerCase().includes(t))) continue;
      out.push(s);
      if (out.length >= 60) break;
    }
    return out;
  }, [all, q, p.names]);
  if (refs) {
    return (
      <div style={{ width: 340 }}>
        <SearchBox autoFocus value={q} onChange={setQ} />
        <div className="menu-list scroll">
          {!all && <div className="weak menu-note">Reading the lists…</div>}
          {found.map((s) => {
            const named = p.names.get(key(REF, s.id));
            const taken = p.taken.has(s.id);
            return (
              <div
                key={s.id}
                className={"menu-item" + (taken ? " off" : "")}
                title={taken ? "Already in this table" : undefined}
                onClick={() => {
                  if (taken) return;
                  p.addRef(s.id);
                  p.close();
                }}
              >
                {named ? `${named} (${s.id})` : s.id} · {s.rows} items · used by {s.users}
              </div>
            );
          })}
          {all && found.length === 0 && <div className="weak menu-note">None found</div>}
        </div>
      </div>
    );
  }
  const item = (label: string, hover: string, g: number) => (
    <div
      key={label}
      className="menu-item"
      title={hover}
      onClick={() => {
        p.add(g);
        p.close();
      }}
    >
      {label}
    </div>
  );
  return (
    <div className="menu-list">
      {item("Item", "Drops on its own chance", 0)}
      {p.groups.filter((g) => g > 0).map((g) => item(`Item in group ${g}`, "Exactly one item of a group drops", g))}
      {next <= 255 && item("Item in a new group", "A set of items of which exactly one drops (a boss's weapons, say)", next)}
      <div className="menu-item" title="Roll a list other tables share (world drops, a set of recipes …)" onClick={() => setRefs(true)}>
        Shared drop list ⏵
      </div>
    </div>
  );
}

/** One loot list's box (a record's own, or a nested shared drop list), and the shared drop
 *  lists open under it. */
function LootRows(p: {
  h: Host;
  a: Att;
  title: string;
  help: string;
  header: ReactNode;
  /** Change the list (asks first when it reaches others); resolves with whether it changed. */
  edit(fn: (d: RecordData) => void): Promise<boolean>;
  rank?: number;
  depth: number;
}) {
  const { h, a } = p;
  const s = sideOf(h.c);
  const t = tableOf(a);
  const rs = rows(a.edit, t);
  const id = a.loaded.id;
  const groups = [...new Set(rs.filter((r) => !isRef(r)).map((r) => int(r, "groupid")))].sort((x, y) => x - y);
  const taken = new Set(rs.filter(isRef).map((r) => -int(r, "mincountOrRef")));
  const setRow = (i: number, fn: (r: Row) => void) =>
    p.edit((d) => {
      const r = rowsMut(d, t)[i];
      if (r) fn(r);
    });
  const add = (set: Record<string, number>, chance: number) =>
    p.edit((d) => {
      const r = newRow(d, t, { entry: id, maxcount: 1, ...set });
      if (!r) return;
      setFloat(r, "ChanceOrQuestChance", chance);
      rowsMut(d, t).push(r);
    });
  const openKey = (rid: number) => `${key(a.loaded.kind, id)}>${rid}`;
  const toggle = (rid: number) =>
    update(h.c.setSide, (st) => ({
      ...st,
      open: st.open.includes(openKey(rid)) ? st.open.filter((o) => o !== openKey(rid)) : [...st.open, openKey(rid)],
    }));

  const cells = rs.map((r, i): ReactNode[] => {
    const chance = float(r, "ChanceOrQuestChance");
    const group = (
      <NumberBox width={48} value={int(r, "groupid")} min={0} max={255} onChange={(v) => setRow(i, (x) => setInt(x, "groupid", v))} />
    );
    if (isRef(r)) {
      const rid = -int(r, "mincountOrRef");
      const items = a.loaded.refs.get(rid) ?? [];
      const lines = items.slice(0, 30).map(([it, ch]) => `${h.items.name(it) ?? "?"} (${it}): ${trim(Math.abs(ch))}%`);
      if (items.length > 30) lines.push(`… and ${items.length - 30} more`);
      const shown = s.open.includes(openKey(rid));
      return [
        <span className="row" key="i">
          <button className="small" title={shown ? "Hide its items" : "Show and edit its items, under this box"} onClick={() => toggle(rid)}>
            {shown ? "⏷" : "⏵"}
          </button>
          <Cut>{listTitle(h.listNames, REF, rid)}</Cut>
          <Copy text={String(rid)} />
          <span className="weak nowrap" title={items.length === 0 ? "Its items show after Save" : lines.join("\n")}>
            {items.length} items
          </span>
        </span>,
        <span className="row" key="c">
          <NumberBox width={60} decimal value={Math.abs(chance)} min={0} max={100} onChange={(v) => setRow(i, (x) => setFloat(x, "ChanceOrQuestChance", v))} />
          <span>%</span>
        </span>,
        <span key="q" />,
        <span className="row" key="n">
          ×
          <NumberBox width={48} value={int(r, "maxcount")} min={1} max={255} onChange={(v) => setRow(i, (x) => setInt(x, "maxcount", v))} />
        </span>,
        group,
      ];
    }
    const item = int(r, "item");
    const grouped = int(r, "groupid") > 0;
    const quest = chance < 0;
    const setChance = (x: Row, v: number) => setFloat(x, "ChanceOrQuestChance", float(x, "ChanceOrQuestChance") < 0 ? -v : v);
    return [
      <span className="col" key="i">
        <span className="row">
          <IdBox
            value={item}
            min={0}
            lookup={h.items}
            onChange={(v) => {
              const was = item;
              void setRow(i, (x) => setInt(x, "item", v)).then((done) => {
                // A new row's item just picked: it starts at the suggested chance.
                if (done && was === 0 && v !== 0) {
                  void suggestion(v, p.rank, grouped).then((sg) => sg && setRow(i, (x) => setChance(x, sg.chance)));
                }
              });
            }}
          />
          {item > 0 && <EditMark hover="Open it in the item editor" onClick={() => h.openItem(item)} />}
        </span>
        <Extras r={r} set={(fn) => void setRow(i, fn)} />
      </span>,
      <span className="row" key="c">
        <NumberBox width={60} decimal value={Math.abs(chance)} min={0} max={100} onChange={(v) => setRow(i, (x) => setChance(x, v))} />
        <span>%</span>
        <Suggest item={item} rank={p.rank} grouped={grouped} onPick={(v) => void setRow(i, (x) => setChance(x, v))} />
      </span>,
      <Check key="q" value={quest} onChange={(on) => setRow(i, (x) => setFloat(x, "ChanceOrQuestChance", on ? -Math.abs(chance) : Math.abs(chance)))} />,
      <span className="row" key="n">
        <NumberBox
          width={48}
          value={int(r, "mincountOrRef")}
          min={1}
          max={255}
          onChange={(v) =>
            setRow(i, (x) => {
              setInt(x, "mincountOrRef", v);
              if (int(x, "maxcount") < v) setInt(x, "maxcount", v);
            })
          }
        />
        –
        <NumberBox width={48} value={int(r, "maxcount")} min={Math.max(1, int(r, "mincountOrRef"))} max={255} onChange={(v) => setRow(i, (x) => setInt(x, "maxcount", v))} />
      </span>,
      group,
    ];
  });

  const sums = groups
    .filter((g) => g > 0)
    .map((g) => {
      const sum = rs.filter((r) => !isRef(r) && int(r, "groupid") === g).reduce((x, r) => x + Math.abs(float(r, "ChanceOrQuestChance")), 0);
      return sum > 100 + 1e-6 ? (
        <div key={g} className="red">{`Group ${g}: chances add to ${trim(sum)}%; past 100% the later ones never drop`}</div>
      ) : (
        <div key={g} className="weak">{`Group ${g}: chances add to ${trim(sum)}%`}</div>
      );
    });
  const empty = rs.some((r) => int(r, "item") === 0 && !isRef(r));
  return (
    <>
      <ListBox
        title={p.title}
        help={p.help}
        header={p.header}
        columns={COLUMNS}
        rows={cells}
        empty="Nothing: it gives nothing"
        note={sums.length > 0 ? <>{sums}</> : undefined}
        addOff={empty ? "Pick the item in the empty row first" : undefined}
        addMenu={(close) => (
          <AddMenu
            groups={groups}
            taken={taken}
            names={h.listNames}
            history={h.c.app.history}
            close={close}
            add={(g) => void add({ mincountOrRef: 1, groupid: g }, g === 0 ? 100 : 0)}
            addRef={(rid) => void add({ item: rid, mincountOrRef: -rid, groupid: 0 }, 100)}
          />
        )}
        onRemove={(is) => void p.edit((d) => is.forEach((i) => rowsMut(d, t).splice(i, 1)))}
      />
      {p.depth <= 4 &&
        s.open
          .filter((o) => o.startsWith(`${key(a.loaded.kind, id)}>`))
          .map((o) => {
            const rid = Number(o.split(">")[1]);
            return <RefBox key={o} h={h} rid={rid} parent={[a.loaded.kind, id]} depth={p.depth} />;
          })}
    </>
  );
}

/** "Name…" / "Rename…": a name for a shared drop list (only forge shows it). */
function NameButton(p: { id: number; now?: string; suggest: string }) {
  const [open, setOpen] = useState(false);
  const [text, setText] = useState("");
  const ref = useRef<HTMLButtonElement>(null);
  const save = () => {
    void call("list.name", { kind: REF, id: p.id, name: text }).catch((e: Error) => notify(`Naming the list: ${e.message}`));
    setOpen(false);
  };
  return (
    <>
      <button
        ref={ref}
        className="small"
        onClick={() => {
          setText(p.now ?? p.suggest);
          setOpen((o) => !o);
        }}
      >
        {p.now ? "Rename…" : "Name…"}
      </button>
      {open && (
        <Popover anchor={ref} onClose={() => setOpen(false)} className="menu" width={300}>
          <div className="pad">A name for this shared drop list (only forge shows it):</div>
          <div className="row pad" onKeyDown={(e) => e.key === "Enter" && save()}>
            <TextBox value={text} placeholder={p.suggest || "Murloc drops"} onChange={setText} />
            <button onClick={save}>Save name</button>
          </div>
        </Popover>
      )}
    </>
  );
}

/** A shared drop list opened under a loot row: edited in place, saved with the record. */
function RefBox(p: { h: Host; rid: number; parent: [string, number]; depth: number }) {
  const { h, rid } = p;
  const s = sideOf(h.c);
  const n = s.nested.find((x) => x.loaded.kind === REF && x.loaded.id === rid);
  const reading = s.reading.some((r) => r.slice(2) === key(REF, rid));
  useEffect(() => {
    if (!n && !reading) loadNested(h.c.setSide, REF, rid, p.parent);
  }, [n, reading]); // eslint-disable-line react-hooks/exhaustive-deps
  useReading(!n && !s.reading.includes(`x:${key(REF, rid)}`));
  const title = listTitle(h.listNames, REF, rid);
  if (!n) {
    return (
      <div className="indent listbox">
        <span className="weak">{s.reading.includes(`x:${key(REF, rid)}`) ? `${title}: couldn't be read` : `${title}: reading…`}</span>
      </div>
    );
  }
  const o = nestOthers(n);
  const [short, hover] = usersText(o);
  const copying = n.choice === "own";
  const firstUser = n.loaded.users.find((u) => u.kind !== "list");
  const header = (
    <span className="row">
      <span className="mono weak">#{rid}</span>
      <Copy text={String(rid)} />
      {!copying && <NameButton id={rid} now={h.listNames.get(key(REF, rid))} suggest={firstUser ? `${firstUser.name} drops` : ""} />}
      {copying ? (
        <>
          <span className="weak">{`a copy just for ${h.name} is made on Save`}</span>
          <button
            className="small"
            onClick={() =>
              update(h.c.setSide, (st) => ({
                ...st,
                nested: st.nested.map((x) => (x === n ? { ...x, choice: changed(x) ? "all" : "undecided" } : x)),
              }))
            }
          >
            Keep sharing
          </button>
        </>
      ) : (
        o.length > 0 && (
          <span className={changed(n) ? "amber" : "weak"} title={hover}>
            {changed(n) ? `Changes it for ${short} too` : `Shared with ${short}`}
          </span>
        )
      )}
    </span>
  );
  return (
    <div className="indent">
      <LootRows
        h={h}
        a={n}
        title={title}
        help="A shared drop list (reference_loot_template): a set of items other loot lists roll as one row, so many creatures can drop the same things (the world drops of a level band, say)."
        header={header}
        edit={(fn) => editNested(h, REF, rid, title, fn)}
        depth={p.depth + 1}
      />
    </div>
  );
}

// ── A record's own list ─────────────────────────────────────────────────────────────────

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
      { key: "copy", label: n === 1 ? "Take its row" : `Take its ${n} rows`, white: true, hover: `Save makes a copy just for ${h.name}; the others keep using the shared one` },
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

/** While the record's own list of `kind` is read (or couldn't be). */
export function ListWaiting(p: { title: string; failed: boolean }) {
  return (
    <div className="listbox">
      <span className="weak lb-empty">{p.failed ? `${p.title}: couldn't be read` : `${p.title}: reading…`}</span>
    </div>
  );
}

/** A record's loot list, edited in place: `column` = the record's column naming it ("entry"
 *  for a list kept under the record's own id, which has no Custom │ Shared…). `row` = the
 *  record's row naming it; `setColumn` points that row at another list. */
export function LootBox(p: {
  h: Host;
  kind: string;
  column: string;
  title: string;
  help: string;
  row: Row;
  setColumn(id: number): void;
}) {
  const { h, kind } = p;
  const current = Math.max(0, int(p.row, p.column));
  const { a, failed } = useTopList(h, kind, current);
  if (!a) return <ListWaiting title={p.title} failed={failed} />;
  const header =
    p.column === "entry" ? (
      current !== 0 && (
        <span className="row">
          <span className="mono weak">#{current}</span>
          <Copy text={String(current)} />
        </span>
      )
    ) : (
      <SourceHeader
        h={h}
        kind={kind}
        a={a}
        current={current}
        what="list"
        onPick={(id) => {
          update(h.c.setSide, (st) => ({ ...st, lists: st.lists.filter((x) => x.loaded.kind !== kind) }));
          p.setColumn(id);
        }}
      />
    );
  return (
    <LootRows
      h={h}
      a={a}
      title={p.title}
      help={p.help}
      header={header}
      edit={(fn) => editTop(h, kind, p.title, fn)}
      rank={h.rank}
      depth={1}
    />
  );
}

/** How many rows a record's own list of `kind` has, as edited (0 while it's read). */
export function rowCount(c: Ctx<any>, kind: string): number {
  const a = sideOf(c).lists.find((x) => x.loaded.kind === kind);
  return a ? listRows(a).length : 0;
}
