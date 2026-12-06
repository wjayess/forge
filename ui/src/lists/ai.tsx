// A creature's AI events, edited in place (creature_ai_events, always its own, under its
// entry; VMaNGOS EventAI, which only runs while its AI is "EventAI"). An event is when (a type
// and its values), how often (a chance, a repeat timer) and what it does: up to three
// creature_ai_scripts ids, whose steps show on hover (read only: that table has no key forge
// could undo by). Times are stored in milliseconds and shown in seconds. Saved with the
// creature like its loot lists (listsAttachment).
//
//   <AiEventsBox h={host} ai={ai_name} useEventAi={…} spells={lookup} />

import { ReactNode } from "react";
import { int, newRow, RecordData, Row, rows, rowsMut, setInt, setText, text, trim } from "../data/record";
import { Copy } from "../kit/basics";
import { Check, Choice, IdBox, Lookup, NumberBox, Tags, TextBox } from "../kit/boxes";
import { Col, ListBox } from "../kit/layout";
import { editTop, Host, kindBlockers, ListWaiting, useTopList } from "./loot";

const KIND = "ai_events";
const TABLE = "creature_ai_events";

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
  "What it does when something happens (EventAI, creature_ai_events): each event, when its moment comes, runs up to three scripts (creature_ai_scripts, read only here). They only run while its AI (above) is EventAI. Always its own, kept under its entry; times are seconds.";

const COLUMNS: Col[] = [
  {
    heading: "When",
    help: "What sets the event off: in combat on a timer, its health in a range, a spell hitting it, its death and so on; the values under it depend on the type.\nfirst after: seconds before it can first happen (a random time between the two).\nrepeats every: seconds before it can happen again; off = once, until the creature resets (leaves combat, respawns).\nThe note says what the event is for (the server doesn't use it).",
    fill: true,
  },
  { heading: "Chance", help: "The chance it happens each time it could." },
  { heading: "Does", help: "Up to three creature_ai_scripts ids, run in order; 0 = none. A script's steps show on hover (read only here)." },
  {
    heading: "Limits",
    help: "Runs one script at random: only one of its three scripts runs.\nNot while casting: waits while the creature casts.\nCooldown only if it worked: the repeat timer restarts only when a script ran.\nDebug builds only: never on a normal server.\n\nnot in: the phases (set by its scripts) in which it never happens.\nonly if: a conditions id that must hold; 0 = none.",
  },
];

const p = (n: number) => `event_param${n}`;
const typeOf = (r: Row) => TYPES.find((x) => x.id === int(r, "event_type"));

kindBlockers.set(KIND, (d: RecordData) => {
  for (const r of rows(d, TABLE)) {
    const id = int(r, "id");
    if ([1, 2, 3].every((k) => int(r, `action${k}_script`) === 0)) return `AI event ${id} does nothing: give it a script (Behaviour › AI events)`;
    const type = typeOf(r);
    if (!type) continue;
    if (type.params[0]?.[2] === "pct" && int(r, p(1)) < int(r, p(2))) return `AI event ${id}: its "at most" is below its "at least"`;
    const pairs = [type.first, type.repeat].filter((x): x is number => x !== undefined);
    if (type.id === 9) pairs.push(1);
    for (const a of pairs) if (int(r, p(a)) > int(r, p(a + 1))) return `AI event ${id}: a range's first number is above its second`;
  }
  return null;
});

/** The events box: shown for an EventAI creature or one that has events. `ai` = its AI's name;
 *  `useEventAi` switches it to EventAI. */
export function AiEventsBox(props: { h: Host; ai: string; useEventAi(): void; spells: Lookup }) {
  const { h } = props;
  const { a, failed } = useTopList(h, KIND, h.me.id);
  const events = a ? rows(a.edit, TABLE) : [];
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
    const bad = lo > hi;
    const box = (n: number, v: number) => (
      <NumberBox decimal width={60} bad={bad} value={Number(trim(v / 1000))} min={0} max={2147483} onChange={(x) => set(i, p(n), Math.round(x * 1000))} />
    );
    return (
      <>
        {box(at, lo)}–{box(at + 1, hi)}s
      </>
    );
  };
  const value = (r: Row, i: number, n: number, kind: P): ReactNode => {
    const v = int(r, p(n));
    if (kind === "pct") return <><NumberBox width={50} value={v} min={0} max={100} onChange={(x) => set(i, p(n), x)} />%</>;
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
        <span className="row nowrap">
          <span className="mono weak">#{id}</span>
          <Copy text={String(id)} />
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
        </span>
        {!type && <span className="amber">An event type forge doesn't know: its values are in the table.</span>}
        {type?.params.map(([n, label, kind]) => (
          <span className="row nowrap" key={n}>
            <span className="weak">{label}</span>
            {value(r, i, n, kind)}
          </span>
        ))}
        {type?.first !== undefined && (
          <span className="row nowrap">
            <span>first after</span>
            {pair(r, i, type.first)}
          </span>
        )}
        {type?.repeat !== undefined && (
          <span className="row nowrap">
            <Check value={(flags & REPEATS) !== 0} label={flags & REPEATS ? "repeats every" : "repeats"} onChange={(on) => set(i, "event_flags", on ? flags | REPEATS : flags & ~REPEATS)} />
            {(flags & REPEATS) !== 0 && pair(r, i, type.repeat)}
          </span>
        )}
        <span className="row nowrap">
          <span className="weak">note</span>
          <TextBox value={text(r, "comment")} onChange={(x) => edit((l) => setText(l[i], "comment", x))} />
        </span>
      </span>,
      <span className="row nowrap" key="chance">
        <NumberBox width={50} value={int(r, "event_chance")} min={0} max={100} onChange={(x) => set(i, "event_chance", x)} />%
      </span>,
      <span className="lb-sub" key="does">
        {[1, 2, 3].map((k) => {
          const c = `action${k}_script`;
          const s = int(r, c);
          const steps = a.loaded.scripts[String(s)];
          return (
            <span className="row nowrap" key={k}>
              <NumberBox width={90} value={s} min={0} max={4294967295} onChange={(x) => set(i, c, x)} />
              {s === 0 ? (
                <span className="weak">none</span>
              ) : steps ? (
                <span className="weak" title={`creature_ai_scripts ${s} (read only):\n${steps.join("\n")}`}>
                  {steps.length === 1 ? "1 step" : `${steps.length} steps`}
                </span>
              ) : (
                <span className="amber">no steps found</span>
              )}
            </span>
          );
        })}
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
          <span className="weak">{cond === 0 ? "none" : (a.loaded.ai?.conditions[String(cond)] ?? "(read when the creature is opened again)")}</span>
        </span>
      </span>,
    ];
  };

  return (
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
  );
}
