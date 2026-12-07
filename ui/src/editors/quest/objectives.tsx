// The quest editor's Objectives tab: kill or use, collect (with where each item drops),
// carry, explore, and the game events it runs in.

import { ReactNode, useEffect, useMemo, useState } from "react";
import { call, useTopic, type AppState } from "../../bridge";
import { int, newRow, Row, rows, rowsMut, setInt } from "../../data/record";
import { markSlot, Slots, SlotsBox, slotMarked } from "../../editor/slots";
import { openRecord } from "../../editor/links";
import { EditMark } from "../../kit/basics";
import { Choice, IdBox, NumberBox, options } from "../../kit/boxes";
import { Col, ListBox } from "../../kit/listbox";
import { All, C, Drop, Id, Names, NpcGoTo, Num, row, rowCtx, setRow, State, T, TRIGGERS } from "./shared";

const KILL: Slots = {
  title: "Kill or use",
  help: 'Creatures to kill, or objects to use, and how many. "With spell": the kill or use counts only when done with that spell (a quest item\'s spell on the target, say).',
  n: 4,
  cols: ["ReqCreatureOrGOId", "ReqCreatureOrGOCount", "ReqSpellCast", "ObjectiveText"],
  used: 3,
  full: "A quest has at most 4 kill or use objectives",
  columns: [
    { heading: "Does", help: "Kill a creature, or use an object." },
    { heading: "What", help: "The creature or object.", fill: true },
    { heading: "Count", help: "How many." },
    { heading: "With spell", help: "Counts only when done with this spell; none = any way." },
  ],
};
const COLLECT: Slots = {
  title: "Collect",
  help: "Items to bring to the ender; they're taken when it's turned in.",
  n: 4,
  cols: ["ReqItemId", "ReqItemCount"],
  used: 2,
  full: "A quest has at most 4 items to collect",
  columns: [
    { heading: "Item", help: "The item.", fill: true },
    { heading: "Count", help: "How many." },
    { heading: "Drops from", help: "Where it drops now (read only; loot is edited with its creature or object)." },
  ],
};
const CARRY: Slots = {
  title: "Carry",
  help: "Items the player must have in their bags (often one given at the start); taken when it's turned in.",
  n: 4,
  cols: ["ReqSourceId", "ReqSourceCount"],
  used: 2,
  full: "A quest has at most 4 carried items",
  columns: [
    { heading: "Item", help: "The item.", fill: true },
    { heading: "Count", help: "How many." },
  ],
};

/** An item and its count, the cells of a slot. */
export function itemCells(c: C, all: All, id: string, count: string): ReactNode[] {
  const r = row(c)!;
  const item = int(r, id);
  return [
    <span className="row nowrap" key="i">
      <IdBox value={item} lookup={all.st.items} onChange={(v) => setRow(c, (x) => setInt(x, id, v))} />
    </span>,
    <Num key="n" c={c} col={count} width={70} />,
  ];
}

/** Where items drop, read once per history (the loaded quest's own items come with it). */
const dropCache = new Map<string, Drop[]>();
function useDrops(c: C, item: number): Drop[] | null {
  const app = useTopic<AppState>("app");
  const loadedItems = useMemo(() => {
    const r = rows(c.loaded.record, T)[c.loaded.effective ?? 0];
    return r ? [1, 2, 3, 4].map((i) => int(r, `ReqItemId${i}`)) : [];
  }, [c.loaded]);
  const own = loadedItems.includes(item);
  const key = `${app?.history ?? 0}/${item}`;
  const [, redraw] = useState(0);
  useEffect(() => {
    if (own || item <= 0 || dropCache.has(key)) return;
    let live = true;
    call<Drop[]>("quest.drops", { items: [item] }).then(
      (d) => {
        dropCache.set(key, d);
        if (live) redraw((x) => x + 1);
      },
      () => {
        // It couldn't be read: nothing to show, rather than "…" for good.
        dropCache.set(key, []);
        if (live) redraw((x) => x + 1);
      },
    );
    return () => {
      live = false;
    };
  }, [key, own]); // eslint-disable-line react-hooks/exhaustive-deps
  if (item <= 0) return [];
  return own ? c.loaded.drops.filter((d) => d[0] === item) : (dropCache.get(key) ?? null);
}

/** Past this many, an item's sources are counted instead of named. */
export const DROPS_NAMED = 2;

/** "Hogger (4.2%)": one source of an item. */
export const dropLine = (d: Drop, n: Names, st: State) =>
  `${(d[1] ? n.objects : st.creatures).name(d[2]) ?? "?"} (${Math.round(d[3] * 100) / 100}%${d[4] ? ", quest only" : ""})`;

/** "12 creatures, 2 objects": an item's many sources counted, each named on hover (the
 *  likeliest first). */
export function DropsCount({ found, n, st }: { found: Drop[]; n: Names; st: State }) {
  const by = [...found].sort((x, y) => y[3] - x[3]);
  const count = (k: number, one: string) => (k === 0 ? null : `${k} ${one}${k === 1 ? "" : "s"}`);
  const objects = found.filter((d) => d[1]).length;
  const text = [count(found.length - objects, "creature"), count(objects, "object")].filter(Boolean).join(", ");
  const more = by.length > 20 ? `\n…and ${by.length - 20} more` : "";
  return (
    <span className="weak" title={by.slice(0, 20).map((d) => dropLine(d, n, st)).join("\n") + more}>
      {text}
    </span>
  );
}

function DropsFrom({ c, all, item }: { c: C; all: All; item: number }) {
  const found = useDrops(c, item);
  if (item <= 0) return <span />;
  if (found === null) return <span className="weak">…</span>;
  if (found.length === 0) return <span className="weak">nothing (no loot has it)</span>;
  if (found.length > DROPS_NAMED) return <DropsCount found={found} n={all.n} st={all.st} />;
  return (
    <span className="row nowrap">
      {found.map((d) => (
        <span className="row nowrap" key={`${d[1]}${d[2]}`}>
          <span className="weak">{dropLine(d, all.n, all.st)}</span>
          <EditMark
            hover={`Open ${(d[1] ? all.n.objects : all.st.creatures).name(d[2]) ?? "it"} in the ${d[1] ? "gameobject" : "creature"} editor`}
            onClick={() => (d[1] ? openRecord(c, "gameobjects", d[2]) : openRecord(c, "creatures", d[2]))}
          />
        </span>
      ))}
    </span>
  );
}

export function Objectives({ c, all }: { c: C; all: All }) {
  const rc = rowCtx(c);
  if (!rc) return null;
  const r = rc.row;
  const { n, st } = all;
  return (
    <>
      <SlotsBox
        s={KILL}
        c={rc}
        fill={(x, k) => setInt(x, `ReqCreatureOrGOCount${k}`, 1)}
        cells={(k) => {
          const col = `ReqCreatureOrGOId${k}`;
          const id = int(r, col);
          const object = id < 0 || (id === 0 && slotMarked(KILL, rc, k, "use"));
          return [
            <Choice
              key="d"
              width={110}
              value={object ? 1 : 0}
              options={options([[0, "Kill"], [1, "Use object"]])}
              onChange={(v) => {
                if ((v === 1) === object) return;
                setRow(c, (x) => setInt(x, col, -id));
                markSlot(KILL, rc, k, "use", v === 1);
              }}
            />,
            <span className="row nowrap" key="w">
              <IdBox value={Math.abs(id)} lookup={object ? n.objects : st.creatures} onChange={(v) => setRow(c, (x) => setInt(x, col, object ? -v : v))} />
              <NpcGoTo c={c} id={Math.abs(id)} object={object} />
            </span>,
            <Num key="n" c={c} col={`ReqCreatureOrGOCount${k}`} width={70} />,
            <Id key="s" c={c} col={`ReqSpellCast${k}`} lookup={st.dbc.spells} />,
          ];
        }}
      />
      <SlotsBox
        s={COLLECT}
        c={rc}
        fill={(x, k) => setInt(x, `ReqItemCount${k}`, 1)}
        cells={(k) => [...itemCells(c, all, `ReqItemId${k}`, `ReqItemCount${k}`), <DropsFrom key="f" c={c} all={all} item={int(r, `ReqItemId${k}`)} />]}
      />
      <SlotsBox s={CARRY} c={rc} fill={(x, k) => setInt(x, `ReqSourceCount${k}`, 1)} cells={(k) => itemCells(c, all, `ReqSourceId${k}`, `ReqSourceCount${k}`)} />
      <RowsBox
        c={c}
        table={TRIGGERS}
        title="Explore"
        help="Area triggers the player must reach; the quest is done once they've been there."
        columns={[{ heading: "Area trigger", help: "An areatrigger id (AreaTrigger.dbc): a spot in the world.", fill: true }]}
        fresh={{ id: 0, quest: c.loaded.id }}
        cells={(r, set) => [<NumberBox key="t" value={int(r, "id")} min={0} max={16777215} onChange={(v) => set((x) => setInt(x, "id", v))} />]}
      />
    </>
  );
}

/** A plain list box of a table's rows owned by the quest (explore triggers, game events). */
export function RowsBox(p: {
  c: C;
  table: string;
  title: string;
  help: string;
  columns: Col[];
  fresh: Record<string, number>;
  cells: (r: Row, set: (fn: (r: Row) => void) => void) => ReactNode[];
}) {
  const { c, table } = p;
  if (!c.rec.defaults[table]) return null;
  const list = rows(c.rec, table);
  return (
    <ListBox
      title={p.title}
      help={p.help}
      columns={p.columns}
      rows={list.map((r, i) => p.cells(r, (fn) => c.change((d) => fn(rowsMut(d, table)[i]))))}
      empty="None"
      onAdd={() =>
        c.change((d) => {
          const r = newRow(d, table, p.fresh);
          if (r) rowsMut(d, table).push(r);
        })
      }
      onRemove={(is) => c.change((d) => is.forEach((i) => rowsMut(d, table).splice(i, 1)))}
    />
  );
}
