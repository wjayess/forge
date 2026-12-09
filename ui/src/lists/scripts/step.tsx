// One step of a script, twice: as a line of the steps list (`actionName`: what it does, in a
// word or two, "Yell", "Cast a spell"), and as the inspector beside the list (`Inspector`:
// every value of the step marked, each labelled with its ?). Everything a command reads comes
// from forge's list of commands (`script.commands`, src/records/scripts/commands.rs), so no
// command is drawn by hand here. Several ids in a row of columns are a list box of the ones in
// use (`IdSlots`): a Say step's Lines (broadcast texts, whose words are the Texts editor's) and
// a command picking one of up to four things by chance ("Start a script", with a chance each).

import { ReactNode, useState } from "react";
import { float, int, limit, RecordData, Row, setFloat, setInt, setText, text } from "../../data/record";
import { ConditionBox, conditionFrom } from "../../editor/condition";
import { Help } from "../../kit/basics";
import { ListBox } from "../../kit/listbox";
import { Check, Choice, IdBox, Lookup, NumberBox, Option, options, Tags, TextBox } from "../../kit/boxes";
import { FieldRow, Other } from "../../kit/layout";
import { Command, Commands, SAY, SAY_LINES, ScriptNames, tableTitle, Texts } from "./shared";

/** A script's steps as the box shows them: its table and id, its rows as edited. */
export type Steps = { table: string; id: number; edit: RecordData };

/** What a step needs from the box around it. */
export type StepHost = {
  s: Steps;
  cmds: Commands;
  names: ScriptNames;
  /** Change the script's rows (a shared one asks first); resolves with whether it was. */
  edit(fn: (d: RecordData, id: number) => void): Promise<boolean>;
  /** Change step `i`. */
  setStep(i: number, fn: (r: Row) => void): void;
  /** Every broadcast text (a Say step's lines pick from them). */
  texts: Texts;
};

const UNITS: Record<string, string> = { s: "s", ms: "ms", yd: "yd", pct: "%" };

const capital = (s: string) => s.charAt(0).toUpperCase() + s.slice(1);
const lower = (s: string) => s.charAt(0).toLowerCase() + s.slice(1);
const commandOf = (h: StepHost, r: Row): Command | undefined => h.cmds.commands.find((c) => c.id === int(r, "command"));

/** A list's options, with the stored value added when the list doesn't have it. */
function choices(list: [number, string][], now: number): Option[] {
  const o = options(list);
  if (!list.some(([v]) => v === now)) o.push({ value: now, label: String(now) });
  return o;
}

// ── The line ──────────────────────────────────────────────────────────────────────────────

/** What step `r` does, in a word or two (the steps list's line): its command's name; a Say
 *  step's how ("Say", "Yell", "Emote"…: the step's own, else its first line's). */
export function actionName(h: StepHost, r: Row): string {
  const cmd = commandOf(h, r);
  if (!cmd) return `Command ${int(r, "command")}`;
  if (cmd.id !== SAY) return cmd.name;
  const how = int(r, "datalong") || (h.texts.chat.get(int(r, SAY_LINES[0])) ?? 0);
  return h.cmds.options.chat?.find(([x]) => x === how)?.[1] ?? cmd.name;
}

// ── The inspector ─────────────────────────────────────────────────────────────────────────

/** One value of a step (a command's, or who it acts on), drawn by its kind. */
function Value(p: { h: StepHost; r: Row; i: number; col: string; kind: string }): ReactNode {
  const { h, r, i, col, kind } = p;
  const v = int(r, col);
  const [lo, hi] = limit(h.s.edit, h.s.table, col);
  const set = (x: number) => h.setStep(i, (y) => setInt(y, col, x));
  if (kind === "float") return <NumberBox decimal value={float(r, col)} onChange={(x) => h.setStep(i, (y) => setFloat(y, col, x))} />;
  if (kind === "yesno") return <Check value={v !== 0} onChange={(x) => set(x ? 1 : 0)} />;
  const list = kind.match(/^(choice|flags):(.+)$/);
  if (list) {
    const pairs = h.cmds.options[list[2]] ?? [];
    return list[1] === "choice" ? <Choice value={v} options={choices(pairs, v)} onChange={set} /> : <Tags value={v} bits={pairs} onChange={set} />;
  }
  const lookup = h.names[kind];
  if (lookup) return <IdBox value={v} lookup={lookup} min={0} max={hi} onChange={set} />;
  return (
    <span className="row nowrap">
      <NumberBox value={v} min={lo} max={hi} onChange={set} />
      {UNITS[kind] && <span className="weak">{UNITS[kind]}</span>}
    </span>
  );
}

/** Several ids in a row of a step's columns (`ids`), as a list box of the ones in use: up to
 *  the last one set (+ shows the next, - takes the picked out and moves the later ones up).
 *  With `chances`, each id has its chance column beside it (one is picked by chance; + starts
 *  the new one at what's left of 100). */
function IdSlots(p: {
  h: StepHost;
  r: Row;
  i: number;
  ids: string[];
  chances?: string[];
  lookup?: Lookup;
  title: string;
  help: string;
  /** The ids' column heading and its ?. */
  thing: [string, string];
  /** Shown under the box (what's picked when there are several). */
  note?: ReactNode;
}) {
  const { h, r, i, ids, chances } = p;
  const last = ids.reduce((n, id, k) => (int(r, id) !== 0 ? k + 1 : n), 0);
  // Lines + showed that have no id yet.
  const [added, setAdded] = useState(0);
  const shown = Math.min(ids.length, Math.max(last, added));
  const sum = chances ? chances.slice(0, shown).reduce((n, c) => n + int(r, c), 0) : 0;
  const set = (col: string) => (x: number) => h.setStep(i, (y) => setInt(y, col, x));
  const rows = ids.slice(0, shown).map((id, k) => {
    const max = limit(h.s.edit, h.s.table, id)[1];
    const cells: ReactNode[] = [
      p.lookup ? <IdBox key="id" value={int(r, id)} lookup={p.lookup} min={0} max={max} onChange={set(id)} /> : <NumberBox key="id" value={int(r, id)} min={0} max={max} onChange={set(id)} />,
    ];
    if (chances)
      cells.push(
        <span key="chance" className="row nowrap">
          <NumberBox value={int(r, chances[k])} min={0} max={100} onChange={set(chances[k])} />
          <span className="weak">%</span>
        </span>,
      );
    return cells;
  });
  const [heading, headingHelp] = p.thing;
  return (
    <ListBox
      title={p.title}
      help={p.help}
      columns={[
        { heading, help: headingHelp, fill: true },
        ...(chances ? [{ heading: "Chance", help: "Its chance in percent; together they can't pass 100 (what's left, nothing is picked)." }] : []),
      ]}
      rows={rows}
      empty="None yet"
      note={sum > 100 ? <span className="red">{`${sum}% in all: more than 100`}</span> : p.note}
      addHover={`Add a ${heading.toLowerCase()}`}
      addOff={shown >= ids.length ? `${ids.length} at most` : undefined}
      onAdd={() => {
        setAdded(shown + 1);
        if (chances) h.setStep(i, (y) => setInt(y, chances[shown], Math.max(0, 100 - sum)));
      }}
      onRemove={(picked) => {
        const kept = ids.slice(0, shown).map((id, k) => [int(r, id), chances ? int(r, chances[k]) : 0]).filter((_, k) => !picked.includes(k));
        setAdded(kept.length);
        h.setStep(i, (y) =>
          ids.forEach((id, k) => {
            setInt(y, id, kept[k]?.[0] ?? 0);
            if (chances) setInt(y, chances[k], kept[k]?.[1] ?? 0);
          }),
        );
      }}
    />
  );
}

/** What a command's slots hold, as their kind says: the list box's title and column. */
const SLOT_THING: Record<string, [string, string]> = { script: ["Scripts", "Script"], spell_list: ["Spell lists", "Spell list"] };

/** What is set under Other, shown beside it while it's shut. */
function otherSet(h: StepHost, r: Row): string {
  const set: string[] = [];
  const flags = int(r, "data_flags");
  for (const [bit, name] of h.cmds.flags) if (flags & bit) set.push(lower(name));
  const cond = int(r, "condition_id");
  if (cond) set.push(`only if ${lower(h.names.condition?.name(cond) ?? `condition ${cond}`)}`);
  if (text(r, "comments").trim()) set.push("note");
  return set.join(", ");
}

/** Every value of step `i`: when (if its table waits), what it does and its values, who it
 *  acts on, and under Other its flags, condition and note. */
export function Inspector(p: { h: StepHost; r: Row; i: number; delays: boolean }) {
  const { h, r, i, delays } = p;
  const [open, setOpen] = useState(false);
  const now = int(r, "command");
  const cmd = commandOf(h, r);
  const commandOptions: Option[] = h.cmds.commands.map((c) => ({ value: c.id, label: c.name, hover: c.help }));
  if (!cmd) commandOptions.push({ value: now, label: `command ${now}` });
  const target = int(r, "target_type");
  const who = h.cmds.targets.find((t) => t.id === target);
  const cond = int(r, "condition_id");
  return (
    <div className="grid">
      {delays && (
        <FieldRow name="After" help="Seconds after the script starts. Steps run in order of this, then of their place in the list.">
          <span className="row nowrap">
            <NumberBox value={int(r, "delay")} min={0} max={limit(h.s.edit, h.s.table, "delay")[1]} onChange={(x) => h.setStep(i, (y) => setInt(y, "delay", x))} />
            <span className="weak">s</span>
          </span>
        </FieldRow>
      )}
      <FieldRow name="Does" help="What the step does. Picking another command clears its values.">
        <span className="row nowrap">
          <Choice
            value={now}
            options={commandOptions}
            onChange={(x) =>
              h.setStep(i, (y) => {
                setInt(y, "command", x);
                // Another command reads the same columns as other things: they start empty.
                for (const c of ["datalong", "datalong2", "datalong3", "datalong4", ...SAY_LINES]) setInt(y, c, 0);
                for (const c of ["x", "y", "z", "o"]) setFloat(y, c, 0);
              })
            }
          />
          {cmd && <Help text={cmd.help} />}
        </span>
      </FieldRow>
      {!cmd && <span className="amber">A command forge doesn't know: its values are on the Advanced view of the table.</span>}
      {cmd?.fields
        .filter(([, , kind]) => kind !== "text")
        .map(([col, label, kind, help]) => (
          <FieldRow key={col} name={capital(label)} help={help}>
            <Value h={h} r={r} i={i} col={col} kind={kind} />
          </FieldRow>
        ))}
      {cmd?.slots && (
        <IdSlots
          key={i}
          h={h}
          r={r}
          i={i}
          ids={cmd.slots.columns.map(([id]) => id)}
          chances={cmd.slots.columns.map(([, chance]) => chance)}
          lookup={h.names[cmd.slots.kind]}
          title={SLOT_THING[cmd.slots.kind]?.[0] ?? "Ids"}
          help={cmd.slots.help}
          thing={[SLOT_THING[cmd.slots.kind]?.[1] ?? "Id", "Each time the step runs, one of these is picked by its chance."]}
        />
      )}
      {now === SAY && cmd && (
        <IdSlots
          key={`say${i}`}
          h={h}
          r={r}
          i={i}
          ids={SAY_LINES}
          lookup={h.texts.lookup}
          title="Lines"
          help="What it says: a broadcast text per line, picked by its words or id. With several lines, one is picked at random each time. ✏ opens a text in the Texts editor, where its words are changed (for everything that says it); ✚ New text… (last in the search) makes one there."
          thing={["Text", "The text this line says."]}
          note={SAY_LINES.filter((col) => int(r, col) !== 0).length > 1 ? <span className="weak">One is picked at random.</span> : undefined}
        />
      )}
      {cmd?.target && (
        <>
          <FieldRow name="At" help="Who or what the step acts on: by default the one running the script or what it is about; some kinds need a value (an entry, a guid, a range).">
            <Choice
              value={target}
              options={h.cmds.targets.map((t) => ({ value: t.id, label: t.name })).concat(who ? [] : [{ value: target, label: `type ${target}` }])}
              onChange={(x) =>
                h.setStep(i, (y) => {
                  setInt(y, "target_type", x);
                  setInt(y, "target_param1", 0);
                  setInt(y, "target_param2", 0);
                })
              }
            />
          </FieldRow>
          {who?.params.map(([label, kind], n) =>
            label ? (
              <FieldRow key={n} name={capital(label)} help={`What "${who.name}" needs: ${label}.`}>
                <Value h={h} r={r} i={i} col={`target_param${n + 1}`} kind={kind} />
              </FieldRow>
            ) : null,
          )}
        </>
      )}
      <Other open={open} onToggle={() => setOpen(!open)} set={otherSet(h, r)}>
        <FieldRow name="Flags" help="Whom it acts on and from where (swap the one running it and the target, act on itself), and whether the script stops when the step can't run.">
          <Tags value={int(r, "data_flags")} bits={h.cmds.flags} onChange={(x) => h.setStep(i, (y) => setInt(y, "data_flags", x))} />
        </FieldRow>
        <FieldRow name="Only if" help="A condition that must hold for the step to run (✏ opens it in the Conditions editor); 0 = none.">
          <ConditionBox
            value={cond}
            from={conditionFrom(h.s.table, r, "condition_id", `${tableTitle(h.cmds, h.s.table)} ${h.s.id}, step ${i + 1}`)}
            onChange={(x) => h.setStep(i, (y) => setInt(y, "condition_id", x))}
          />
        </FieldRow>
        <FieldRow name="Note" help="What the step is for, for whoever reads the script later. The server doesn't use it.">
          <TextBox value={text(r, "comments")} onChange={(x) => h.setStep(i, (y) => setText(y, "comments", x))} />
        </FieldRow>
      </Other>
    </div>
  );
}
