// A creature's AI events, edited in place (creature_ai_events, always its own, under its
// entry; VMaNGOS EventAI, which only runs while its AI is "EventAI"). An event is when (a type
// and its values), how often (a chance, a repeat timer) and what it does: up to three actions,
// each a script (creature_ai_scripts) whose steps are edited in a box under the events (⏵ on
// the action; lists/scripts/). Times are stored in milliseconds and shown in seconds. Saved
// with the creature like its loot lists (listsAttachment; the scripts: scriptsAttachment).
//
//   <AiEventsBox h={host} ai={ai_name} useEventAi={…} spells={lookup} />

import { Fragment, ReactNode, useRef, useState } from "react";
import { int, newRow, RecordData, Row, rows, rowsMut, setInt, setPair, setText, trim } from "../data/record";
import { Copy, Cut } from "../kit/basics";
import { Check, Choice, IdBox, Lookup, NumberBox, Tags } from "../kit/boxes";
import { useScrollTo } from "../kit/layout";
import { Col, ListBox } from "../kit/listbox";
import { editTop, Host, kindBlockers, ListWaiting, useTopList } from "./attached";
import { ScriptBox, ScriptLink, useScriptsRead } from "./scripts";

const KIND = "ai_events";
const TABLE = "creature_ai_events";
const SCRIPTS = "creature_ai_scripts";
const ACTIONS = [1, 2, 3];
const action = (k: number) => `action${k}_script`;

/** What an event value is: a percent, a spell, yards, a number, yes/no, or who it sees. */
type P = "pct" | "spell" | "yd" | "num" | "yesno" | "who";
/** One event type (VMaNGOS `EventAI_Type`): its values (param 1–4, label, kind), and which
 *  params start a "first after" and a "repeats every" least–most pair (milliseconds). */
type Type = { id: number; name: string; params: [number, string, P][]; first?: number; repeat?: number };
const t = (id: number, name: string, params: [number, string, P][], first?: number, repeat?: number): Type => ({ id, name, params, first, repeat });

const PCT: [number, string, P][] = [[1, "at most", "pct"], [2, "at least", "pct"]];
const AURA: [number, string, P][] = [[1, "aura", "spell"], [2, "stacks", "num"]];
const CREATURE: [number, string, P][] = [[1, "creature entry (0 = any)", "num"]];
const SPELL_HIT: [number, string, P][] = [[1, "spell (0 = any)", "spell"], [2, "school mask", "num"]];

const TYPES: Type[] = [
  t(0, "In combat, on a timer", [], 1, 3),
  t(1, "Out of combat, on a timer", [], 1, 3),
  t(2, "Its health is in a range", PCT, undefined, 3),
  t(3, "Its mana is in a range", PCT, undefined, 3),
  t(4, "It's pulled (aggro)", []),
  t(5, "It kills", [[3, "players only", "yesno"]], undefined, 1),
  t(6, "It dies", []),
  t(7, "It evades (resets)", []),
  t(8, "It's hit by a spell", SPELL_HIT, undefined, 3),
  t(9, "Its target is in range", [[1, "from (yd)", "yd"], [2, "to (yd)", "yd"]], undefined, 3),
  t(10, "It sees someone, out of combat", [[1, "who", "who"], [2, "within (yd)", "yd"]], undefined, 3),
  t(11, "It spawns", []),
  t(12, "Its target's health is in a range", PCT, undefined, 3),
  t(13, "Its target casts", [], undefined, 1),
  t(14, "A friend is hurt", [[1, "health missing", "num"], [2, "within (yd)", "yd"]], undefined, 3),
  t(15, "A friend is crowd-controlled", [[2, "within (yd)", "yd"]], undefined, 3),
  t(16, "A friend lacks a buff", [[1, "buff", "spell"], [2, "within (yd)", "yd"]], undefined, 3),
  t(17, "It summons a creature", CREATURE, undefined, 2),
  t(18, "Its target's mana is in a range", PCT, undefined, 3),
  t(19, "A quest is accepted from it", [[1, "quest", "num"]]),
  t(20, "A quest is turned in to it", []),
  t(21, "It's back home after evading", []),
  t(22, "A player emotes at it", [[1, "text emote id", "num"]]),
  t(23, "It has an aura", AURA, undefined, 3),
  t(24, "Its target has an aura", AURA, undefined, 3),
  t(25, "A creature it summoned dies", CREATURE, undefined, 2),
  t(26, "A creature it summoned despawns", CREATURE, undefined, 2),
  t(27, "It lacks an aura", AURA, undefined, 3),
  t(28, "Its target lacks an aura", AURA, undefined, 3),
  t(29, "It reaches a point", [[1, "motion type", "num"], [2, "point id", "num"]], undefined, 3),
  t(30, "It leaves combat", []),
  t(31, "A script sends an event", [[1, "event id", "num"], [2, "data", "num"]]),
  t(32, "A group member dies", [[1, "creature entry", "num"], [2, "only the leader", "yesno"]]),
  t(33, "Its target is rooted", [], undefined, 1),
  t(34, "It's hit by an aura type", [[1, "aura type", "num"]], undefined, 3),
  t(35, "It notices a stealthed player", [], undefined, 1),
  t(36, "Its spell hits its target", SPELL_HIT, undefined, 3),
];

/** Event flags shown as tags (repeating has its own tick; VMaNGOS `EventFlags`). */
const FLAGS: [number, string][] = [
  [0x2, "Runs one script at random"],
  [0x4, "Not while casting"],
  [0x8, "Cooldown only if it worked"],
  [0x10, "Debug builds only"],
];
const REPEATS = 0x1;
const PHASES: [number, string][] = [0, 1, 2, 3, 4, 5, 6, 7].map((i) => [2 ** i, `phase ${i}`]);
const WHO = ["anyone", "hostile", "not hostile"];
/** A new timed event: first after 5–10 s, then every 10–15 s. */
const TIMER: [number, number][] = [[1, 5000], [2, 10000], [3, 10000], [4, 15000]];

export const AI_HELP =
  "What it does when something happens (EventAI, creature_ai_events): each event, when its moment comes, does up to three actions (each a script, creature_ai_scripts: ⏵ opens its steps under the events). They only run while its AI (above) is EventAI. Always its own, kept under its entry; times are seconds.";

const COLUMNS: Col[] = [
  {
    heading: "When",
    help: "What sets the event off: in combat on a timer, its health in a range, a spell hitting it, its death and so on; the values under it depend on the type.\nfirst after: seconds before it can first happen (a random time between the two).\nrepeats every: seconds before it can happen again; off = once, until the creature resets (leaves combat, respawns).",
  },
  { heading: "Chance", help: "The chance it happens each time it could." },
  {
    heading: "Does",
    help: "Up to three actions, done in order (or one of them at random, with that limit). Each is a script: ⏵ opens its steps under the events; + Action adds one.",
    // The widest room goes to the actions, so Chance sits right after When.
    fill: true,
  },
  {
    heading: "Limits",
    // Its flags wrap rather than push Does off the box.
    most: 240,
    help: "Runs one script at random: only one of its three scripts runs.\nNot while casting: waits while the creature casts.\nCooldown only if it worked: the repeat timer restarts only when a script ran.\nDebug builds only: never on a normal server.\n\nnot in: the phases (set by its scripts) in which it never happens.\nonly if: a conditions id that must hold; 0 = none.",
  },
];

const p = (n: number) => `event_param${n}`;
const typeOf = (r: Row) => TYPES.find((x) => x.id === int(r, "event_type"));

kindBlockers.set(KIND, (d: RecordData) => {
  // Named by its place in the list: the box shows no ids.
  const at = rows(d, TABLE).findIndex((r) => ACTIONS.every((k) => int(r, action(k)) === 0));
  return at < 0 ? null : `AI event ${at + 1} does nothing: give it an action (Behaviour › AI events)`;
});

/** The events box: shown for an EventAI creature or one that has events. `ai` = its AI's name;
 *  `useEventAi` switches it to EventAI. */
export function AiEventsBox(props: { h: Host; ai: string; useEventAi(): void; spells: Lookup }) {
  const { h } = props;
  const { a, failed } = useTopList(h, KIND, h.me.id);
  const events = a ? rows(a.edit, TABLE) : [];
  // The action open under the box: [event id, action 1–3].
  const [open, setOpen] = useState<[number, number] | null>(null);
  // Every action's script is read, for its line in Does.
  useScriptsRead(h.c, SCRIPTS, events.flatMap((r) => ACTIONS.map((k) => int(r, action(k)))));
  // An action opened (⏵ or + Action) scrolls its steps' box into view.
  const openRef = useRef<HTMLDivElement>(null);
  useScrollTo(openRef, open && open.join(":"));
  const runs = props.ai === "EventAI";
  if (!runs && events.length === 0) return null;
  if (!a) return <ListWaiting title="AI events" failed={failed} />;
  const edit = (fn: (list: Row[]) => void) => void editTop(h, KIND, "AI events", (d) => fn(rowsMut(d, TABLE)));
  const set = (i: number, c: string, v: number) => edit((l) => setInt(l[i], c, v));
  const usedIds = new Set(events.map((r) => int(r, "id")));
  const free = (a.loaded.ai?.free_ids ?? []).find((x) => !usedIds.has(x));

  /** A least–most pair of milliseconds, shown in seconds. */
  const pair = (r: Row, i: number, at: number) => {
    const [lo, hi] = [int(r, p(at)), int(r, p(at + 1))];
    // When a box is left, the other follows so the least is never above the most.
    const box = (n: number, v: number) => (
      <NumberBox
        decimal
        width={60}
        value={Number(trim(v / 1000))}
        min={0}
        max={2147483}
        onChange={(x) => set(i, p(n), Math.round(x * 1000))}
        onDone={(x) => edit((l) => setPair(l[i], p(n), Math.round(x * 1000), p(at), p(at + 1)))}
      />
    );
    return (
      <>
        {box(at, lo)}–{box(at + 1, hi)}s
      </>
    );
  };
  const value = (r: Row, i: number, n: number, kind: P): ReactNode => {
    const v = int(r, p(n));
    // "At most" (1) and "at least" (2): when a box is left, the other follows.
    if (kind === "pct")
      return (
        <>
          <NumberBox width={50} value={v} min={0} max={100} onChange={(x) => set(i, p(n), x)} onDone={(x) => edit((l) => setPair(l[i], p(n), x, p(2), p(1)))} />%
        </>
      );
    if (kind === "spell") return <IdBox value={v} lookup={props.spells} onChange={(x) => set(i, p(n), x)} />;
    if (kind === "yesno") return <Check value={v !== 0} onChange={(x) => set(i, p(n), x ? 1 : 0)} />;
    if (kind === "who") {
      const options = WHO.map((label, k) => ({ value: k, label }));
      if (!WHO[v]) options.push({ value: v, label: String(v) });
      return <Choice value={v} options={options} onChange={(x) => set(i, p(n), x)} />;
    }
    return <NumberBox width={80} value={v} min={0} max={2147483647} onChange={(x) => set(i, p(n), x)} />;
  };

  const cells = (r: Row, i: number): ReactNode[] => {
    const id = int(r, "id");
    const type = typeOf(r);
    const now = int(r, "event_type");
    const options = TYPES.map((x) => ({ value: x.id, label: x.name }));
    if (!type) options.push({ value: now, label: `type ${now}` });
    const flags = int(r, "event_flags");
    const mask = int(r, "event_inverse_phase_mask");
    const cond = int(r, "condition_id");
    return [
      <span className="lb-sub" key="when">
        <Choice
          value={now}
          options={options}
          onChange={(x) =>
            edit((l) => {
              setInt(l[i], "event_type", x);
              for (let k = 1; k <= 4; k++) setInt(l[i], p(k), 0);
              if (x <= 1) for (const [k, v] of TIMER) setInt(l[i], p(k), v);
            })
          }
        />
        {!type && <span className="amber">An event type forge doesn't know: its values are in the table.</span>}
        {/* The type's values and its timers: names in one column, boxes lined up in the next. */}
        <span className="lb-pairs">
          {type?.params.map(([n, label, kind]) => (
            <Fragment key={n}>
              <span className="weak">{label}</span>
              <span className="row nowrap">{value(r, i, n, kind)}</span>
            </Fragment>
          ))}
          {type?.first !== undefined && (
            <>
              <span>first after</span>
              <span className="row nowrap">{pair(r, i, type.first)}</span>
            </>
          )}
          {type?.repeat !== undefined && (
            <>
              <Check value={(flags & REPEATS) !== 0} label={flags & REPEATS ? "repeats every" : "repeats"} onChange={(on) => set(i, "event_flags", on ? flags | REPEATS : flags & ~REPEATS)} />
              <span className="row nowrap">{(flags & REPEATS) !== 0 && pair(r, i, type.repeat)}</span>
            </>
          )}
        </span>
      </span>,
      <span className="row nowrap" key="chance">
        <NumberBox width={50} value={int(r, "event_chance")} min={0} max={100} onChange={(x) => set(i, "event_chance", x)} />%
      </span>,
      <span className="lb-sub" key="does">
        {ACTIONS.filter((k) => int(r, action(k)) !== 0).map((k) => {
          const on = open?.[0] === id && open[1] === k;
          return <ScriptLink key={k} c={h.c} table={SCRIPTS} id={int(r, action(k))} on={on} onToggle={() => setOpen(on ? null : [id, k])} />;
        })}
        {ACTIONS.some((k) => int(r, action(k)) === 0) && (
          <span className="row">
            <button
              className="small"
              title="Something more it does: a script of its own, opened under the events"
              onClick={() => setOpen([id, ACTIONS.find((k) => int(r, action(k)) === 0)!])}
            >
              + Action
            </button>
          </span>
        )}
      </span>,
      <span className="lb-sub" key="limits">
        <Tags value={flags & ~REPEATS} bits={FLAGS} onChange={(x) => set(i, "event_flags", x | (flags & REPEATS))} />
        <span className="row nowrap">
          <span className="weak">not in</span>
          <Tags value={mask & 0xff} bits={PHASES} onChange={(x) => set(i, "event_inverse_phase_mask", x | (mask & ~0xff))} />
        </span>
        {(mask & ~0xff) !== 0 && <span className="amber">{`+ phases above 7 (mask 0x${(mask & ~0xff).toString(16)})`}</span>}
        <span className="row nowrap">
          <span className="weak">only if</span>
          <NumberBox width={80} value={cond} min={0} max={16777215} onChange={(x) => set(i, "condition_id", x)} />
          <Cut className="weak">{cond === 0 ? "none" : (a.loaded.ai?.conditions[String(cond)] ?? "(read when the creature is opened again)")}</Cut>
        </span>
      </span>,
    ];
  };

  const openAt = open ? events.findIndex((r) => int(r, "id") === open[0]) : -1;
  const openBox =
    open && openAt >= 0 ? (
      <div className="indent" ref={openRef}>
        <ScriptBox
          c={h.c}
          me={h.me}
          name={h.name}
          table={SCRIPTS}
          slot={`ai:${open[0]}:${open[1]}`}
          current={int(events[openAt], action(open[1]))}
          prefer={open[1] === 1 ? open[0] : 0}
          title={`Event ${openAt + 1}, action ${open[1]}`}
          setColumn={(x) =>
            edit((l) => {
              const r = l.find((y) => int(y, "id") === open[0]);
              if (!r) return;
              setInt(r, action(open[1]), x);
              // No script: the later actions move up.
              if (x === 0) {
                const left = ACTIONS.map((k) => int(r, action(k))).filter((v) => v !== 0);
                ACTIONS.forEach((k, n) => setInt(r, action(k), left[n] ?? 0));
                setOpen(null);
              }
            })
          }
          notes={
            <button className="icon" title="Close its steps" onClick={() => setOpen(null)}>
              ✖
            </button>
          }
        />
      </div>
    ) : null;

  return (
    <>
      <ListBox
        title="AI events"
        help={AI_HELP}
        header={
          events.length > 0 && (
            <span className="row">
              <span className="mono weak">#{h.me.id}</span>
              <Copy text={String(h.me.id)} />
            </span>
          )
        }
        columns={COLUMNS}
        rows={events.map(cells)}
        empty="No events"
        note={
          !runs &&
          events.length > 0 && (
            <span className="row amber">
              They only run while its AI is EventAI.
              <button className="small" title="Set its AI to EventAI" onClick={props.useEventAi}>
                Use EventAI
              </button>
            </span>
          )
        }
        addHover="Add an event: in combat, first after 5–10 s, then every 10–15 s"
        addOff={free === undefined ? "No free event id left: save, then add more" : undefined}
        onAdd={() =>
          edit((l) => {
            if (free === undefined) return;
            const fresh = newRow(a.edit, TABLE, { id: free, creature_id: h.me.id, event_type: 0, event_chance: 100, event_flags: REPEATS });
            if (!fresh) return;
            for (const [k, v] of TIMER) setInt(fresh, p(k), v);
            setText(fresh, "comment", `${h.name} - ${TYPES[0].name}`);
            l.push(fresh);
          })
        }
        onRemove={(is) => edit((l) => is.forEach((i) => l.splice(i, 1)))}
      />
      {openBox}
    </>
  );
}
