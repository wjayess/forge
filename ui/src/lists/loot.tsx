// Loot lists edited in place, for any editor (a creature's drops, a chest's loot, an item's
// contents and disenchant table). attached.tsx holds what every kind of list shares (reading,
// the shared question, Custom │ Shared…, the save); this file is the loot rows.
//
//   <LootBox h={host} kind="disenchant" column="disenchant_id" … />   in a section
//
// Rows: Item │ Chance (+ Suggest) │ Quest │ Count │ Group; + adds an item, an item in a group,
// or a shared drop list; ⏵ on a shared drop list's row opens it under the box, edited in place
// too (up to 4 deep), with its name (Name… / Rename…). A list only the record uses (by its
// entry) has no Custom │ Shared…, just its id.

import { ReactNode, useEffect, useMemo, useRef, useState } from "react";
import { call } from "../bridge";
import { float, int, newRow, RecordData, Row, rows, rowsMut, setFloat, setInt, trim } from "../data/record";
import { ConditionBox, conditionFrom } from "../editor/condition";
import { useReading } from "../editor/settle";
import { Copy, Cut, Popover } from "../kit/basics";
import { Check, IdBox, NumberBox, SearchBox, TextBox } from "../kit/boxes";
import { Col, ListBox } from "../kit/listbox";
import { notify } from "../kit/toasts";
import { Att, changed, editNested, editTop, Host, key, listTitle, ListWaiting, loadNested, nestOthers, REF, sideOf, SourceHeader, Summary, tableOf, update, useIndex, usersText, useTopList } from "./attached";

// ── Suggest ─────────────────────────────────────────────────────────────────────────────────────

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

// ── The rows ────────────────────────────────────────────────────────────────────────────────────

const COLUMNS: Col[] = [
  { heading: "Item", help: "The item that drops (✏ opens it in the item editor). A shared drop list's row rolls that whole list instead (⏵ opens it under the box; its items show on hover). \"only if\" under it: it drops only while that condition holds (✏ opens it in the Conditions editor).", fill: true },
  { heading: "Chance", help: "Its chance to drop, in percent, rolled on its own for each kill or opening. In a group: its share of the group's one drop (0 = an equal share of what the others leave). Suggest puts in what Blizzard's loot usually gives an item like it (hover it for where the number comes from)." },
  { heading: "Quest", help: "On: it only drops for players on a quest that needs it (and only while they still need some)." },
  { heading: "Count", help: "How many drop at once: a random number in this range. For a shared drop list: how many times the list is rolled." },
  { heading: "Group", help: "0 = it drops on its own chance. 1 and up: exactly one item of that group drops each time (picked by the group's chances); past 100% the later ones never drop. + makes a new group." },
];

const isRef = (r: Row) => int(r, "mincountOrRef") < 0;

export function Suggest(p: { item: number; rank?: number; grouped: boolean; onPick(chance: number): void }) {
  const { ready, s } = useSuggestion(p.item, p.rank, p.grouped);
  const why = p.item === 0 ? "Pick the item first" : !ready ? "Reading Blizzard's loot chances…" : "Nothing like it drops in Blizzard's loot";
  return (
    <button className="small" disabled={!s} title={s ? `${trim(s.chance)}%: ${s.why}` : why} onClick={() => s && p.onPick(s.chance)}>
      Suggest
    </button>
  );
}

/** A row's patch range when it's limited (a trainer's spell: `builds`, the client builds),
 *  and its condition when it has one (`from`: the row's table and whose list it is, for the
 *  Conditions editor's "Just for"). */
export function Extras({ r, set, builds, from }: { r: Row; set: (fn: (r: Row) => void) => void; builds?: boolean; from: { table: string; name: string } }) {
  const [min, max, top, word] = builds ? ["build_min", "build_max", 5875, "builds"] : ["patch_min", "patch_max", 10, "patches"];
  const limited = min in r && (int(r, min) !== 0 || int(r, max) !== top);
  const cond = int(r, "condition_id");
  if (!limited && cond === 0) return null;
  return (
    <span className="row">
      {limited && (
        <>
          <span className="weak">{word}</span>
          <NumberBox value={int(r, min)} min={0} max={top} onChange={(v) => set((x) => setInt(x, min, v))} />
          –
          <NumberBox value={int(r, max)} min={0} max={top} onChange={(v) => set((x) => setInt(x, max, v))} />
        </>
      )}
      {cond !== 0 && (
        <>
          <span className="weak">only if</span>
          <ConditionBox value={cond} from={conditionFrom(from.table, r, "condition_id", from.name)} onChange={(v) => set((x) => setInt(x, "condition_id", v))} />
        </>
      )}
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
      <NumberBox value={int(r, "groupid")} min={0} max={255} onChange={(v) => setRow(i, (x) => setInt(x, "groupid", v))} />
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
          <NumberBox decimal value={Math.abs(chance)} min={0} max={100} onChange={(v) => setRow(i, (x) => setFloat(x, "ChanceOrQuestChance", v))} />
          <span>%</span>
        </span>,
        <span key="q" />,
        <span className="row" key="n">
          ×
          <NumberBox value={int(r, "maxcount")} min={1} max={255} onChange={(v) => setRow(i, (x) => setInt(x, "maxcount", v))} />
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
        </span>
        <Extras r={r} set={(fn) => void setRow(i, fn)} from={{ table: t, name: h.name }} />
      </span>,
      <span className="row" key="c">
        <NumberBox decimal value={Math.abs(chance)} min={0} max={100} onChange={(v) => setRow(i, (x) => setChance(x, v))} />
        <span>%</span>
        <Suggest item={item} rank={p.rank} grouped={grouped} onPick={(v) => void setRow(i, (x) => setChance(x, v))} />
      </span>,
      <Check key="q" value={quest} onChange={(on) => setRow(i, (x) => setFloat(x, "ChanceOrQuestChance", on ? -Math.abs(chance) : Math.abs(chance)))} />,
      <span className="row" key="n">
        <NumberBox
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
        <NumberBox value={int(r, "maxcount")} min={Math.max(1, int(r, "mincountOrRef"))} max={255} onChange={(v) => setRow(i, (x) => setInt(x, "maxcount", v))} />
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

// ── The box ─────────────────────────────────────────────────────────────────────────────────────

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
