// The quest editor's Start & end tab: who starts it and who ends it (NPCs, objects, and
// items that start it, which are edited beside the record and saved with it).

import { int, newRow, rows, rowsMut, setInt } from "../../data/record";
import { keepOrder } from "../../editor/order";
import type { Attachment } from "../../editor/spec";
import { Choice, IdBox, options } from "../../kit/boxes";
import { Col, ListBox } from "../../kit/listbox";
import { All, C, Extra, NpcGoTo } from "./shared";

/** The items that start it, as edited (beside the record, saved with it). */
export const starters = (c: C): number[] => c.side.starters ?? c.loaded.item_starters;
export const STARTERS: Attachment<Extra> = {
  key: "starters",
  dirty: (s, c) => s !== undefined && JSON.stringify(s) !== JSON.stringify(c.loaded.item_starters),
  blocker: (s) => ((s ?? []) as number[]).includes(0) ? "A starter has nothing picked" : null,
  args: (s, c) => ({ starters: s ?? c.loaded.item_starters }),
};

export type Who = 0 | 1 | 2;
const WHO_NAMES: [number, string][] = [[0, "NPC"], [1, "Object"], [2, "Item"]];
const whoTable = (w: Who, start: boolean) => (w === 2 ? null : `${w === 0 ? "creature" : "gameobject"}_${start ? "questrelation" : "involvedrelation"}`);

/** "Started by" / "Ended by": a row per NPC, object or (to start it) item; any of them will do. */
export function WhoList({ c, all, start }: { c: C; all: All; start: boolean }) {
  const { n, st } = all;
  const kinds: Who[] = start ? [0, 1, 2] : [0, 1];
  type Line = { w: Who; i: number; id: number };
  const made: Line[] = [];
  for (const w of kinds) {
    const t = whoTable(w, start);
    if (t) rows(c.rec, t).forEach((r, i) => made.push({ w, i, id: int(r, "id") }));
    else starters(c).forEach((id, i) => made.push({ w, i, id }));
  }
  // The rows come from three places (NPCs, objects, items): a row whose kind changes stays
  // where it is shown, a new one goes to the end.
  const keyOf = (l: { w: Who; i: number }) => `${l.w}:${l.i}`;
  const order = keepOrder(c, start ? "start" : "end", made, keyOf);
  const lines = order.lines;
  const count = (w: Who) => made.filter((l) => l.w === w).length;
  /** Where a line's key goes once `gone` are taken out (each kind's rows close up). */
  const after = (gone: Line[]) => (k: string) => {
    const [w, i] = k.split(":").map(Number);
    if (gone.some((g) => g.w === w && g.i === i)) return null;
    return `${w}:${i - gone.filter((g) => g.w === w && g.i < i).length}`;
  };
  const add = (w: Who, id: number, keep = true) => {
    if (keep) order.move((k) => k, [keyOf({ w, i: count(w) })]);
    const t = whoTable(w, start);
    if (t)
      c.change((d) => {
        const fresh = newRow(d, t, { id, quest: c.loaded.id });
        if (fresh) rowsMut(d, t).push(fresh);
      });
    else c.setSide("starters", (o: number[] | undefined) => [...(o ?? c.loaded.item_starters), id]);
  };
  /** Takes lines off, highest first (each table's rows are in line order). */
  const remove = (picked: number[], keep = true) => {
    const gone = picked.map((k) => lines[k]);
    if (keep) order.move(after(gone));
    c.change((d) => {
      // Highest row first, so the ones before it keep their numbers.
      for (const l of [...gone].sort((a, b) => b.i - a.i)) {
        const t = whoTable(l.w, start);
        if (t) rowsMut(d, t).splice(l.i, 1);
      }
    });
    const items = gone.filter((l) => l.w === 2).map((l) => l.i);
    if (items.length) c.setSide("starters", (o: number[] | undefined) => (o ?? c.loaded.item_starters).filter((_, i) => !items.includes(i)));
  };
  const setId = (l: (typeof lines)[number], id: number) => {
    const t = whoTable(l.w, start);
    if (t) c.change((d) => setInt(rowsMut(d, t)[l.i], "id", id));
    else c.setSide("starters", (o: number[] | undefined) => (o ?? c.loaded.item_starters).map((x, i) => (i === l.i ? id : x)));
  };
  const sel = c.app.selection;
  const picked: [Who, number, string] | null = sel ? [sel.kind === "creature" ? 0 : 1, sel.entry, sel.name] : null;
  const columns: Col[] = [
    { heading: "Kind", help: start ? "An NPC, an object or an item (one that starts it when looted or used)." : "An NPC or an object." },
    { heading: "Who", help: "Which one.", fill: true },
  ];
  return (
    <ListBox
      title={start ? "Started by" : "Ended by"}
      help={
        start
          ? "Who offers the quest: NPCs, objects (quest givers), or items that start it when looted. Any of them will do. NPCs need the Quest giver flag (creature editor › Interactions)."
          : "Who takes the quest back: NPCs or objects. Any of them will do."
      }
      header={lines.length > 1 ? <span className="weak">any of them</span> : undefined}
      columns={columns}
      rows={lines.map((l) => [
        <Choice
          key="k"
          width={90}
          value={l.w}
          options={options(WHO_NAMES.filter(([w]) => kinds.includes(w as Who)))}
          onChange={(w) => {
            if (w === l.w) return;
            // A new kind is a new pick (an NPC's id isn't an object's), in the same place.
            const shift = after([l]);
            const to = keyOf({ w: w as Who, i: count(w as Who) });
            order.move((k) => (k === keyOf(l) ? to : shift(k)));
            remove([lines.indexOf(l)], false);
            add(w as Who, 0, false);
          }}
        />,
        <span className="row nowrap" key="w">
          <IdBox value={l.id} lookup={l.w === 0 ? st.creatures : l.w === 1 ? n.objects : st.items} onChange={(v) => setId(l, v)} />
          {l.w !== 2 && <NpcGoTo c={c} id={l.id} object={l.w === 1} />}
        </span>,
      ])}
      empty={start ? "No one: nobody can take it" : "No one: it can't be turned in"}
      addMenu={(close) => (
        <div className="menu-list">
          {kinds.map((w) => (
            <div
              key={w}
              className="menu-item"
              onClick={() => {
                add(w, 0);
                close();
              }}
            >
              {WHO_NAMES[w][1]}
            </div>
          ))}
          {picked && (
            <div
              className="menu-item"
              onClick={() => {
                add(picked[0], picked[1]);
                close();
              }}
            >
              {`The selected ${picked[0] === 0 ? "NPC" : "object"}: ${picked[2]}`}
            </div>
          )}
        </div>
      )}
      onRemove={remove}
    />
  );
}
