// A creature's spell list, edited in place (creature_spells, named by its spell_list_id): one
// row holding up to 8 spells side by side (spellId_1 … spellId_8), shown a spell per row in
// slot order. Order is priority: about every 1.2 s the creature casts the first spell that is
// ready. Times are seconds. Saved with the creature like its loot lists (listsAttachment),
// with Custom │ Shared… and the shared question; a list of its own prefers entry × 10.
//
//   <SpellListBox h={host} row={row} setColumn={…} spells={lookup} />
//
// A slot is in use when it has a spell or a chance (empty slots are all zeros). - moves the
// later slots up; the row goes with its last spell. A spell's script (what happens when it's
// cast, creature_spells_scripts) opens under the box.

import { useState } from "react";
import { int, newRow, RecordData, Row, rows, rowsMut, setInt, setPair, setText, text } from "../data/record";
import { Help } from "../kit/basics";
import { Choice, IdBox, Lookup, NumberBox, Tags, TextBox } from "../kit/boxes";
import { Col, ListBox } from "../kit/listbox";
import { editTop, Host, kindBlockers, ListWaiting, SourceHeader, update, useTopList } from "./attached";
import { ScriptBox, ScriptLink, useScriptsRead } from "./scripts";

const KIND = "spells";
const TABLE = "creature_spells";
const COLUMN = "spell_list_id";
const SCRIPTS = "creature_spells_scripts";
const SLOTS = 8;
/** A slot's columns, without the `_N` suffix. */
const COLS = ["spellId", "probability", "castTarget", "targetParam1", "targetParam2", "castFlags", "delayInitialMin", "delayInitialMax", "delayRepeatMin", "delayRepeatMax", "scriptId"];

/** Who a spell is cast at (VMaNGOS `TARGET_T_*`, the ones a unit's spell can use): value, name,
 *  and what its two values are. */
const TARGETS: [number, string, string?, string?][] = [
  [0, "Itself"],
  [1, "Its current target"],
  [2, "Second on threat"],
  [3, "Last on threat"],
  [4, "Random enemy"],
  [5, "Random enemy, not the top threat"],
  [6, "Nearest enemy"],
  [7, "Farthest enemy"],
  [8, "Itself or its owner"],
  [9, "Its owner"],
  [10, "Nearest creature of an entry", "creature entry", "within (yd)"],
  [11, "The creature with a guid", "guid"],
  [12, "A creature from instance data", "data field"],
  [16, "Random friend", "within (yd)", "not its target (1 = yes)"],
  [17, "Most injured friend", "within (yd)", "below health %"],
  [18, "Most injured friend, not its target", "within (yd)", "below health %"],
  [19, "Friend missing a buff", "within (yd)", "buff (spell id)"],
  [20, "Friend missing a buff, not its target", "within (yd)", "buff (spell id)"],
  [21, "Friend under crowd control", "within (yd)"],
  [25, "Nearest player", "within (yd)"],
  [26, "Nearest hostile player", "within (yd)"],
  [27, "Nearest friendly player", "within (yd)"],
  [28, "Random creature of an entry", "creature entry", "within (yd)"],
];

/** Cast flags (VMaNGOS `CastFlags`). */
const FLAGS: [number, string][] = [
  [0x1, "Interrupts its casting"],
  [0x2, "Triggered (free, instant)"],
  [0x4, "Forced (skips checks)"],
  [0x8, "Main ranged spell"],
  [0x10, "Only when it can't reach"],
  [0x20, "Only if the target lacks it"],
  [0x40, "Only in melee range"],
  [0x80, "Only out of melee range"],
  [0x100, "Only while the target casts"],
];

export const SPELLS_HELP =
  "The spells it casts in combat, tried in this order about every 1.2 s: the first one ready is cast (creature_spells). Chance, target and timers per spell; times are seconds. Custom = its own list; Shared… = another creature's, shared (a change then asks whether it's for all of them or just this one).";

const COLUMNS: Col[] = [
  {
    heading: "Spell",
    help: "The spell, and how it's cast.\nInterrupts its casting: stops what it's casting to cast this.\nTriggered: cast for free and at once.\nForced: skips the usual checks.\nMain ranged spell: what it casts instead of meleeing (casters keep their distance).\nThe \"Only …\" ones limit when it's tried.\n\nthen does: its script (creature_spells_scripts), steps the server runs when it's cast; ⏵ opens them under the box, + Script makes one.",
    fill: true,
  },
  { heading: "Chance", help: "When it's ready, the chance it's cast; else it waits its repeat time." },
  { heading: "Cast at", help: "Who it's cast at; some choices take values under them (a range, a buff it must lack)." },
  {
    heading: "Timing",
    help: "first after: seconds into the fight before it can first be cast (a random time between the two).\nthen every: seconds between casts (a random time between the two).\n\nRed: the first number is bigger than the second, so the server skips the spell.",
  },
  { heading: "Order", help: "Move it up or down the list (higher = tried first)." },
];

const col = (c: string, k: number) => `${c}_${k}`;
const used = (r: Row, k: number) => int(r, col("spellId", k)) !== 0 || int(r, col("probability", k)) !== 0;
const usedSlots = (r: Row | undefined) => (r ? [...Array(SLOTS).keys()].map((i) => i + 1).filter((k) => used(r, k)) : []);
const TIMES: [string, string, string, string][] = [
  ["first after", "delayInitialMin", "delayInitialMax", "first cast"],
  ["then every", "delayRepeatMin", "delayRepeatMax", "repeat"],
];

kindBlockers.set(KIND, (d: RecordData) => {
  const r = rows(d, TABLE)[0];
  for (const k of usedSlots(r)) {
    if (int(r, col("spellId", k)) === 0) return "Pick the spell in the empty row (Combat › Spell list)";
  }
  return null;
});

function swap(r: Row, a: number, b: number) {
  for (const c of COLS) [r[col(c, a)], r[col(c, b)]] = [r[col(c, b)], r[col(c, a)]];
}

export function SpellListBox(p: { h: Host; row: Row; setColumn(id: number): void; spells: Lookup }) {
  const { h } = p;
  const current = Math.max(0, int(p.row, COLUMN));
  const { a, failed } = useTopList(h, KIND, current);
  const r = a ? (rows(a.edit, TABLE)[0] as Row | undefined) : undefined;
  // The slot whose script is open under the box.
  const [open, setOpen] = useState<number | null>(null);
  useScriptsRead(h.c, SCRIPTS, [...Array(SLOTS).keys()].map((i) => (r ? int(r, col("scriptId", i + 1)) : 0)));
  if (!a) return <ListWaiting title="Spell list" failed={failed} />;
  const slots = usedSlots(r);
  const free = [...Array(SLOTS).keys()].map((i) => i + 1).find((k) => !r || !used(r, k));
  const waiting = !!r && slots.some((k) => int(r, col("spellId", k)) === 0);
  const change = (fn: (list: Row[]) => void) => editTop(h, KIND, "Spell list", (d) => fn(rowsMut(d, TABLE)));
  const edit = (fn: (list: Row[]) => void) => void change(fn);
  const set = (k: number, c: string, v: number) => edit((l) => setInt(l[0], col(c, k), v));

  const cells = (k: number, i: number) => {
    if (!r) return [];
    const v = (c: string) => int(r, col(c, k));
    const target = TARGETS.find((x) => x[0] === v("castTarget"));
    const options = TARGETS.map(([value, label]) => ({ value, label }));
    if (!target) options.push({ value: v("castTarget"), label: `type ${v("castTarget")}` });
    return [
      <span className="lb-sub" key="spell">
        <IdBox value={v("spellId")} lookup={p.spells} onChange={(x) => set(k, "spellId", x)} />
        <Tags value={v("castFlags")} bits={FLAGS} onChange={(x) => set(k, "castFlags", x)} />
        <span className="row nowrap">
          <span className="weak">then does</span>
          <ScriptLink c={h.c} table={SCRIPTS} id={v("scriptId")} on={open === k} onToggle={() => setOpen(open === k ? null : k)} />
        </span>
      </span>,
      <span className="row nowrap" key="chance">
        <NumberBox width={50} value={v("probability")} min={1} max={100} onChange={(x) => set(k, "probability", x)} />%
      </span>,
      <span className="lb-sub" key="target">
        <Choice
          value={v("castTarget")}
          options={options}
          onChange={(x) =>
            edit((l) => {
              setInt(l[0], col("castTarget", k), x);
              setInt(l[0], col("targetParam1", k), 0);
              setInt(l[0], col("targetParam2", k), 0);
            })
          }
        />
        {[target?.[2], target?.[3]].map((label, n) => {
          if (!label) return null;
          const c = `targetParam${n + 1}`;
          return (
            <span className="row nowrap" key={c}>
              <span className="weak">{label}</span>
              {label.includes("spell") ? (
                <IdBox value={v(c)} lookup={p.spells} onChange={(x) => set(k, c, x)} />
              ) : (
                <NumberBox width={70} value={v(c)} min={0} max={65535} onChange={(x) => set(k, c, x)} />
              )}
            </span>
          );
        })}
      </span>,
      <span className="lb-sub" key="timing">
        {TIMES.map(([label, min, max]) => {
          // When a box is left, the other follows so the least is never above the most.
          const done = (c: string, x: number) => edit((l) => setPair(l[0], col(c, k), x, col(min, k), col(max, k)));
          return (
            <span className="row nowrap" key={min}>
              <span>{label}</span>
              <NumberBox width={55} value={v(min)} min={0} max={65535} onChange={(x) => set(k, min, x)} onDone={(x) => done(min, x)} />
              –
              <NumberBox width={55} value={v(max)} min={0} max={65535} onChange={(x) => set(k, max, x)} onDone={(x) => done(max, x)} />s
            </span>
          );
        })}
      </span>,
      <span className="row nowrap" key="order">
        <button className="icon" disabled={i === 0} title="Cast before the one above" onClick={() => edit((l) => swap(l[0], slots[i - 1], k))}>
          ⏶
        </button>
        <button className="icon" disabled={i + 1 >= slots.length} title="Cast after the one below" onClick={() => edit((l) => swap(l[0], k, slots[i + 1]))}>
          ⏷
        </button>
      </span>,
    ];
  };

  const openBox = r && open !== null && slots.includes(open) && (
    <div className="indent">
      <ScriptBox
        c={h.c}
        me={{ kind: "spell_list", id: current }}
        name={`spell list ${current}`}
        table={SCRIPTS}
        slot={`spells:${current}:${open}`}
        current={int(r, col("scriptId", open))}
        setColumn={(x) => change((l) => setInt(l[0], col("scriptId", open), x))}
        title={`When ${p.spells.name(int(r, col("spellId", open))) || `spell ${open}`} is cast`}
        notes={
          <button className="icon" title="Close its steps" onClick={() => setOpen(null)}>
            ✖
          </button>
        }
      />
    </div>
  );
  return (
    <>
      <ListBox
        title="Spell list"
        help={SPELLS_HELP}
        header={
          <SourceHeader
            h={h}
            kind={KIND}
            a={a}
            current={current}
            what="spell list"
            onPick={(id) => {
              update(h.c.setSide, (st) => ({ ...st, lists: st.lists.filter((x) => x.loaded.kind !== KIND) }));
              p.setColumn(id);
            }}
          />
        }
        columns={COLUMNS}
        rows={slots.map(cells)}
        empty="Casts nothing from a list"
        note={
          r && (
            <span className="row">
              <span>Description</span>
              <Help text="A note saying whose list it is (the server doesn't use it); the search under Shared… finds a list by it." />
              <TextBox value={text(r, "name")} onChange={(x) => edit((l) => setText(l[0], "name", x))} />
            </span>
          )
        }
        addHover="Add a spell: cast at its target, every 10–15 s"
        addOff={waiting ? "Pick the spell in the empty row first" : free === undefined ? "A list holds 8 spells at most" : undefined}
        onAdd={() =>
          edit((l) => {
            if (l.length === 0) {
              const fresh = newRow(a.edit, TABLE, { entry: a.loaded.id });
              if (!fresh) return;
              // The table's defaults say chance 100 and "its target" for every slot; an unused
              // slot is all zeros.
              for (let k = 1; k <= SLOTS; k++) for (const c of COLS) setInt(fresh, col(c, k), 0);
              setText(fresh, "name", h.name);
              l.push(fresh);
            }
            const k = [...Array(SLOTS).keys()].map((i) => i + 1).find((n) => !used(l[0], n));
            if (k === undefined) return;
            setInt(l[0], col("probability", k), 100);
            setInt(l[0], col("castTarget", k), 1);
            setInt(l[0], col("delayRepeatMin", k), 10);
            setInt(l[0], col("delayRepeatMax", k), 15);
          })
        }
        onRemove={(is) =>
          edit((l) => {
            // Highest first: the slots below each move up one; the last is emptied.
            for (const k of is.map((i) => slots[i])) {
              for (let j = k; j <= SLOTS; j++) for (const c of COLS) l[0][col(c, j)] = j < SLOTS ? l[0][col(c, j + 1)] : zero(l[0][col(c, j)]);
            }
            if (usedSlots(l[0]).length === 0) l.splice(0);
          })
        }
      />
      {openBox}
    </>
  );
}

/** A number cell at 0, keeping its type. */
function zero(c: Row[string]): Row[string] {
  return c && "u" in c ? { u: 0 } : { i: 0 };
}
