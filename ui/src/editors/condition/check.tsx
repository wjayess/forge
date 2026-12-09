// A condition's check, drawn from what its type reads (data/conditions.ts): the type, its
// values (each by its kind, with its ?), "Reverse the result", "Swap source and target" under
// Other. Used by the editor's General tab and by ✚ New condition, which keep the check in
// different places (`get` / `set` by column). The check in words is the editor's header and the
// wizard's title.
//
// A type whose four values are one list ("All of", "Any of", "Is a creature or object", "Is
// a spawn") shows them as a list box: the ones set, + the next, - takes the picked out and
// moves the later ones up.

import { ReactNode, useState } from "react";
import { CondField, Conditions, CondType, REVERSE, SWAP } from "../../data/conditions";
import { CLASS_BITS, RACE_BITS } from "../../data/classes";
import { ConditionBox } from "../../editor/condition";
import { Check as CheckBox, Choice, IdBox, NumberBox, Option, options, Tags } from "../../kit/boxes";
import { ListBox } from "../../kit/listbox";
import { FieldRow, Other } from "../../kit/layout";

export type CheckHost = {
  conds: Conditions;
  get(col: string): number;
  set(col: string, v: number): void;
};

const UNITS: Record<string, string> = { yd: "yd", pct: "%" };
const capital = (s: string) => s.charAt(0).toUpperCase() + s.slice(1);
const VALUES = ["value1", "value2", "value3", "value4"];

/** A list's options, with the stored value added when the list doesn't have it. */
function choices(list: [number, string][], now: number): Option[] {
  const o = options(list);
  if (!list.some(([v]) => v === now)) o.push({ value: now, label: String(now) });
  return o;
}

/** The four values are one list: the same kind, the later three under one label ("or"). */
const isList = (t: CondType) => t.fields.length === 4 && t.fields.slice(1).every((f) => f[2] === t.fields[0][2] && f[1] === t.fields[1][1]);

/** One value, by its kind. */
function Value(p: { h: CheckHost; f: CondField }): ReactNode {
  const { h } = p;
  const [col, , kind] = p.f;
  const v = h.get(col);
  const set = (x: number) => h.set(col, x);
  if (kind === "condition") return <ConditionBox value={v} onChange={set} />;
  if (kind === "yesno") return <CheckBox value={v !== 0} onChange={(x) => set(x ? 1 : 0)} />;
  const list = kind.match(/^(choice|flags):(.+)$/);
  if (list) {
    const pairs = list[2] === "races" ? RACE_BITS : list[2] === "classes" ? CLASS_BITS : (h.conds.options[list[2]] ?? []);
    return list[1] === "choice" ? <Choice value={v} options={choices(pairs, v)} onChange={set} /> : <Tags value={v} bits={pairs} onChange={set} />;
  }
  const lookup = h.conds.names[kind];
  if (lookup) return <IdBox value={v} lookup={lookup} min={0} onChange={set} />;
  return (
    <span className="row nowrap">
      <NumberBox value={v} onChange={set} />
      {UNITS[kind] && <span className="weak">{UNITS[kind]}</span>}
    </span>
  );
}

/** A type's four values as one list box. */
function ValueList(p: { h: CheckHost; t: CondType }) {
  const { h, t } = p;
  const last = VALUES.reduce((n, c, k) => (h.get(c) !== 0 ? k + 1 : n), 0);
  // Lines + showed that have nothing in them yet.
  const [added, setAdded] = useState(0);
  const shown = Math.min(4, Math.max(last, added));
  const [, heading, , help] = t.fields[0];
  return (
    <ListBox
      title={t.name}
      help={t.help}
      columns={[{ heading: capital(heading), help, fill: true }]}
      rows={VALUES.slice(0, shown).map((c) => [<Value key={c} h={h} f={[c, heading, t.fields[0][2], help]} />])}
      empty="None yet"
      addHover={`Add a ${heading}`}
      addOff={shown >= 4 ? "4 at most" : undefined}
      onAdd={() => setAdded(shown + 1)}
      onRemove={(picked) => {
        const kept = VALUES.slice(0, shown)
          .map((c) => h.get(c))
          .filter((_, k) => !picked.includes(k));
        setAdded(kept.length);
        VALUES.forEach((c, k) => h.set(c, kept[k] ?? 0));
      }}
    />
  );
}

export function CheckFields(p: { h: CheckHost }) {
  const { h } = p;
  const [open, setOpen] = useState(false);
  const type = h.get("type");
  const t = h.conds.type(type);
  const flags = h.get("flags");
  const typeOptions = h.conds.typeOptions();
  if (!t) typeOptions.push({ value: type, label: `Unknown (${type})` });
  return (
    <>
      <div className="grid">
        <FieldRow name="Checks" help={`What it checks.${t ? ` ${t.name}: ${t.help}` : ""}`}>
          <Choice
            value={type}
            options={typeOptions}
            onChange={(x) => {
              // The values meant something else under the old type.
              h.set("type", x);
              VALUES.forEach((c) => h.set(c, 0));
            }}
          />
        </FieldRow>
        {t && !isList(t) && t.fields.map((f) => (
          <FieldRow key={f[0]} name={capital(f[1])} help={f[3]}>
            <Value h={h} f={f} />
          </FieldRow>
        ))}
      </div>
      {t && isList(t) && <ValueList h={h} t={t} />}
      <div className="grid">
        <FieldRow name="Reverse the result" help="Holds when the check doesn't: the opposite of it (VMaNGOS' flag 1).">
          <CheckBox value={(flags & REVERSE) !== 0} onChange={(x) => h.set("flags", x ? flags | REVERSE : flags & ~REVERSE)} />
        </FieldRow>
      </div>
      <Other open={open} onToggle={() => setOpen((o) => !o)} set={flags & SWAP ? "source and target swapped" : undefined}>
        <FieldRow name="Swap source and target" help="Checks the other side: what it is asked about becomes the one asking (VMaNGOS' flag 2). Where it's used decides which is which: for loot the player is the target, for gossip the player and the creature or object, for a script step its source and target.">
          <CheckBox value={(flags & SWAP) !== 0} onChange={(x) => h.set("flags", x ? flags | SWAP : flags & ~SWAP)} />
        </FieldRow>
      </Other>
    </>
  );
}
