// One step of a script, twice: as a line of the steps list (`sentence`: what it does, read as
// a sentence, "Says "More bones to gnaw on…" or 1 other", "Cast a spell: Rushing Charge at its
// current target"), and as the inspector beside the list (`Inspector`: every value of the
// step marked, each labelled with its ?). Everything a command reads comes from forge's list
// of commands (`script.commands`, src/records/scripts/commands.rs), so no command is drawn by
// hand here. A Say step's words are edited in place as its Lines; the first change to words
// other places say too asks whether to change them everywhere or just here.

import { ReactNode, useState } from "react";
import { float, int, limit, RecordData, Row, rowsMut, setFloat, setInt, setText, text } from "../../data/record";
import { Help } from "../../kit/basics";
import { Check, Choice, IdBox, NumberBox, Option, options, Tags, TextArea, TextBox } from "../../kit/boxes";
import { FieldRow, Other } from "../../kit/layout";
import { ask } from "../../kit/windows";
import { BROADCAST, btRow, copyBroadcast, newBroadcast } from "../broadcast";
import { Command, Commands, SAY, ScriptNames } from "./shared";

/** A script's steps as the box shows them: its table and id, its rows as edited (the steps,
 *  and the texts its Say steps show), how many places outside it show each text, the id a
 *  new text gets. */
export type Steps = { table: string; id: number; edit: RecordData; elsewhere: Map<number, number>; nextBroadcast: number };

/** What a step needs from the box around it. */
export type StepHost = {
  s: Steps;
  cmds: Commands;
  names: ScriptNames;
  /** Change the script's rows (a shared one asks first); resolves with whether it was. */
  edit(fn: (d: RecordData, id: number) => void): Promise<boolean>;
  /** Change step `i`. */
  setStep(i: number, fn: (r: Row) => void): void;
  /** How many other places show broadcast text `b`. */
  textOthers(b: number): number;
  /** An id for a new broadcast text. */
  newText(): number;
  /** Shared words already answered "Change it for all" (asked once per text). */
  forAll: Set<number>;
  setForAll(b: number): void;
};

const UNITS: Record<string, string> = { s: "s", ms: "ms", yd: "yd", pct: "%" };
/** The columns a Say step's texts are in. */
const TEXTS = ["dataint", "dataint2", "dataint3", "dataint4"];

/** A column of boxes filling the value's width (the Lines). */
const WIDE = { alignItems: "stretch", flex: 1, minWidth: 0 } as const;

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

/** A value as words, for the line ("" = nothing worth saying). */
function valueWords(h: StepHost, r: Row, col: string, label: string, kind: string): string {
  if (kind === "float") return float(r, col) === 0 ? "" : `${label} ${float(r, col)}`;
  const v = int(r, col);
  if (kind === "yesno") return v ? label : "";
  if (kind.startsWith("flags:") || kind === "text") return "";
  const list = kind.match(/^choice:(.+)$/);
  if (list) return h.cmds.options[list[1]]?.find(([x]) => x === v)?.[1] ?? `${label} ${v}`;
  if (v === 0) return "";
  const lookup = h.names[kind];
  if (lookup) return lookup.name(v) ?? `${label} ${v}`;
  return `${label} ${v}${UNITS[kind] ? ` ${UNITS[kind]}` : ""}`;
}

/** What step `r` does, read as a sentence (the steps list's line). */
export function sentence(h: StepHost, r: Row): string {
  const cmd = commandOf(h, r);
  if (!cmd) return `Command ${int(r, "command")}`;
  let line: string;
  if (cmd.id === SAY) {
    const how = h.cmds.options.chat?.find(([x]) => x === int(r, "datalong"))?.[1] ?? "Say";
    const words = TEXTS.map((col) => int(r, col)).filter((b) => b !== 0);
    const firstRow = words.length ? btRow(h.s.edit, words[0]) : undefined;
    const first = firstRow ? text(firstRow, "male_text") : "";
    const more = words.length - 1;
    line = words.length === 0 ? `${how}: no words yet` : `${how} "${first}"${more > 0 ? ` or ${more} other${more === 1 ? "" : "s"}` : ""}`;
  } else {
    const said = cmd.fields.map(([col, label, kind]) => valueWords(h, r, col, label, kind)).filter((w) => w !== "");
    line = said.length ? `${cmd.name}: ${said.slice(0, 3).join(", ")}` : cmd.name;
  }
  const target = int(r, "target_type");
  if (cmd.target && target !== 0) {
    const who = h.cmds.targets.find((t) => t.id === target);
    line += ` at ${who ? lower(who.name) : `target type ${target}`}`;
  }
  return line;
}

// ── The inspector ─────────────────────────────────────────────────────────────────────────

/** One value of a step (a command's, or who it acts on), drawn by its kind. */
function Value(p: { h: StepHost; r: Row; i: number; col: string; kind: string }): ReactNode {
  const { h, r, i, col, kind } = p;
  const v = int(r, col);
  const [lo, hi] = limit(h.s.edit, h.s.table, col);
  const set = (x: number) => h.setStep(i, (y) => setInt(y, col, x));
  if (kind === "float") return <NumberBox decimal width={80} value={float(r, col)} onChange={(x) => h.setStep(i, (y) => setFloat(y, col, x))} />;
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
      <NumberBox width={80} value={v} min={lo} max={hi} onChange={set} />
      {UNITS[kind] && <span className="weak">{UNITS[kind]}</span>}
    </span>
  );
}

/** Change the words of text `b` (step `i`'s column `col`). Words other places say too ask
 *  first: change them everywhere, or give this step a copy of its own (Just here). */
async function editWords(h: StepHost, i: number, col: string, b: number, fn: (r: Row) => void) {
  const n = h.textOthers(b);
  if (n > 0 && !h.forAll.has(b)) {
    const pick = await ask({
      title: "Change shared words?",
      body: `These words are also said in ${n === 1 ? "1 other place" : `${n} other places`}. A change here changes them there too.`,
      esc: "cancel",
      buttons: [
        { key: "all", label: `Change it for all ${n + 1}`, submit: true },
        { key: "own", label: "Just here", hover: "This step gets a copy of the words of its own" },
        { key: "cancel", label: "Cancel", hover: "The change isn't made" },
      ],
    });
    if (pick === "cancel") return;
    if (pick === "own") {
      const to = h.newText();
      void h.edit((d) => {
        copyBroadcast(d, b, to);
        const step = rowsMut(d, h.s.table)[i];
        const copy = rowsMut(d, BROADCAST).find((x) => int(x, "entry") === to);
        if (!step || !copy) return;
        setInt(step, col, to);
        fn(copy);
      });
      return;
    }
    h.setForAll(b);
  }
  void h.edit((d) => {
    const y = rowsMut(d, BROADCAST).find((x) => int(x, "entry") === b);
    if (y) fn(y);
  });
}

/** A Say step's lines: a box per text it may say (one is picked at random), + Add line. */
function SayLines(p: { h: StepHost; r: Row; i: number }) {
  const { h, r, i } = p;
  const used = TEXTS.filter((col) => int(r, col) !== 0);
  const free = TEXTS.find((col) => int(r, col) === 0);
  return (
    <div className="col" style={WIDE}>
      {used.map((col) => {
        const b = int(r, col);
        const row = btRow(h.s.edit, b);
        const shared = h.textOthers(b);
        if (!row) return <span key={col} className="red">{`Text ${b} is missing from broadcast_text`}</span>;
        const male = text(row, "male_text");
        const female = text(row, "female_text");
        return (
          <span key={col} className="row nowrap" style={{ alignItems: "flex-start" }}>
            <span style={{ flex: 1, minWidth: 0 }}>
              <TextArea
                value={male}
                rows={1}
                onChange={(v) =>
                  void editWords(h, i, col, b, (x) => {
                    setText(x, "male_text", v);
                    // Female words the same as the male: they follow.
                    if (female === male && female !== "") setText(x, "female_text", v);
                  })
                }
              />
            </span>
            {shared > 0 && (
              <span className="tag amber" title={`Also said in ${shared === 1 ? "1 other place" : `${shared} other places`}`} style={{ paddingRight: 8 }}>
                shared
              </span>
            )}
            <button className="icon" title="Take this line out of the step" onClick={() => h.setStep(i, (y) => setInt(y, col, 0))}>
              🗑
            </button>
          </span>
        );
      })}
      <span className="row">
        {free && (
          <button
            className="small"
            title={used.length ? "Another line it may say instead, picked at random" : "Words for it to say"}
            onClick={() => {
              const b = h.newText();
              void h.edit((d) => {
                const step = rowsMut(d, h.s.table)[i];
                if (!step || !newBroadcast(d, b, "")) return;
                setInt(step, free, b);
              });
            }}
          >
            + Add line
          </button>
        )}
        {used.length > 1 && <span className="weak">one is picked at random</span>}
      </span>
    </div>
  );
}

/** A Say step's words for female players, under Other: a box per line that has its own, else
 *  a button giving it some. */
function FemaleLines(p: { h: StepHost; r: Row; i: number }) {
  const { h, r, i } = p;
  // Lines given female words here (still the same as the male ones, so shown anyway).
  const [asked, setAsked] = useState<string[]>([]);
  return (
    <div className="col" style={WIDE}>
      {TEXTS.filter((col) => int(r, col) !== 0).map((col, n) => {
        const b = int(r, col);
        const row = btRow(h.s.edit, b);
        if (!row) return null;
        const male = text(row, "male_text");
        const female = text(row, "female_text");
        if (!hasFemale(row) && !asked.includes(col))
          return (
            <span key={col} className="row">
              <button
                className="small"
                title={'Some lines change with the player\'s gender ("sir" / "madam")'}
                onClick={() => {
                  setAsked([...asked, col]);
                  void editWords(h, i, col, b, (x) => setText(x, "female_text", male));
                }}
              >
                {`+ Line ${n + 1} for female players`}
              </button>
            </span>
          );
        return <TextArea key={col} value={female} rows={1} onChange={(v) => void editWords(h, i, col, b, (x) => setText(x, "female_text", v))} />;
      })}
    </div>
  );
}

/** A text has words of its own for female players. */
const hasFemale = (t: Row) => text(t, "female_text") !== "" && text(t, "female_text") !== text(t, "male_text");

/** What is set under Other, shown beside it while it's shut. */
function otherSet(h: StepHost, r: Row): string {
  const set: string[] = [];
  const flags = int(r, "data_flags");
  for (const [bit, name] of h.cmds.flags) if (flags & bit) set.push(lower(name));
  if (int(r, "condition_id")) set.push(`only if ${int(r, "condition_id")}`);
  const words = TEXTS.map((col) => btRow(h.s.edit, int(r, col)));
  if (int(r, "command") === SAY && words.some((t) => t && hasFemale(t))) set.push("female words");
  if (text(r, "comments").trim()) set.push("note");
  return set.join(", ");
}

/** Every value of step `i`: when (if its table waits), what it does and its values, who it
 *  acts on, and under Other its flags, condition, female words and note. */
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
            <NumberBox width={60} value={int(r, "delay")} min={0} max={limit(h.s.edit, h.s.table, "delay")[1]} onChange={(x) => h.setStep(i, (y) => setInt(y, "delay", x))} />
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
                for (const c of ["datalong", "datalong2", "datalong3", "datalong4", ...TEXTS]) setInt(y, c, 0);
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
      {now === SAY && cmd && (
        <FieldRow name="Lines" help="What it says. With several lines, one is picked at random each time. Words other places say too are marked shared: the first change to them asks whether to change them everywhere or just here.">
          <SayLines h={h} r={r} i={i} />
        </FieldRow>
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
        <FieldRow name="Only if" help="A conditions id that must hold for the step to run; 0 = none. Conditions are edited elsewhere.">
          <span className="row nowrap">
            <NumberBox width={80} value={cond} min={0} max={16777215} onChange={(x) => h.setStep(i, (y) => setInt(y, "condition_id", x))} />
            {cond === 0 && <span className="weak">none</span>}
          </span>
        </FieldRow>
        {now === SAY && cmd && (
          <FieldRow name="For female players" help={'Other words for female players, line by line ("sir" / "madam"). Without them, everyone hears the same.'}>
            <FemaleLines h={h} r={r} i={i} />
          </FieldRow>
        )}
        <FieldRow name="Note" help="What the step is for, for whoever reads the script later. The server doesn't use it.">
          <TextBox value={text(r, "comments")} onChange={(x) => h.setStep(i, (y) => setText(y, "comments", x))} />
        </FieldRow>
      </Other>
    </div>
  );
}
