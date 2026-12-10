// The spell editor's Effects box: a line per effect and, beside the lines, everything about
// the effect marked (the script box's layout). kinds.ts says which values a kind of effect
// has and what they are called; a kind it doesn't name shows its numbers as stored.

import { ReactNode, useState } from "react";
import { float, int, Row, setFloat, setInt } from "../../data/record";
import { Seconds } from "../../editor/fields";
import { SlotsBox, usedSlots } from "../../editor/slots";
import { Cut } from "../../kit/basics";
import { Choice, IdBox, NumberBox, Tags } from "../../kit/boxes";
import { FieldRow, Other } from "../../kit/layout";
import { AURA_OPTIONS, auraShape, EFFECT, EFFECT_OPTIONS, effectShape, isArea, Named, Shape, TARGETS, What } from "./kinds";
import { amount, column, EFFECT_BOX, EFFECT_SLOTS, effectWords, RC, setAmount, State, withValue } from "./shared";

/** What the editor needs to draw and change one effect. */
type Host = { rc: RC; st: State; k: number };
const read = (h: Host, stem: string) => int(h.rc.row, column(stem, h.k));
const write = (h: Host, stem: string, v: number) => h.rc.setRow((r) => setInt(r, column(stem, h.k), v));

/** The values named by an effect's kind: the kind's own, or its aura's when it applies one
 *  (undefined: a kind, or an aura, kinds.ts doesn't name). */
function named(r: Row, k: number): Shape | undefined {
  const shape = effectShape(int(r, column("effect", k)));
  return shape?.aura ? auraShape(int(r, column("effectApplyAuraName", k))) : shape;
}

/** Make effect `k` another kind (or another aura): the numbers that mean something else for
 *  each kind start empty; its amount and its targets stay. */
function setKind(r: Row, k: number, stem: "effect" | "effectApplyAuraName", kind: number) {
  setInt(r, column(stem, k), kind);
  for (const s of ["effectMiscValue", "effectTriggerSpell", "effectItemType"]) setInt(r, column(s, k), 0);
  if (!effectShape(int(r, column("effect", k)))?.aura) setInt(r, column("effectApplyAuraName", k), 0);
  if (!named(r, k)?.every) setInt(r, column("effectAmplitude", k), 0);
}

// ── One value ────────────────────────────────────────────────────────────────────

/** The box for a number that names something. */
function Naming({ h, stem, what }: { h: Host; stem: string; what: What }) {
  const value = read(h, stem);
  const set = (v: number) => write(h, stem, v);
  switch (what.as) {
    case "choice":
      return <Choice value={value} options={withValue(what.options, value, "Value")} onChange={set} />;
    case "bits":
      return <Tags value={value} bits={what.bits} onChange={set} />;
    case "number":
      return (
        <span className="row nowrap">
          <NumberBox value={value} onChange={set} />
          {what.unit && <span className="weak">{what.unit}</span>}
        </span>
      );
    default:
      return <IdBox value={value} onChange={set} lookup={{ creature: h.st.creatures, object: h.st.objects, item: h.st.items, enchant: h.st.dbc.enchants, skill: h.st.dbc.skills, spell: h.st.dbc.spells }[what.as]} />;
  }
}

/** An effect's amount: one box, or a least and a most when the kind has a range (or the
 *  spell stores one). The box edited wins once it is left. */
function Amount({ h, shape }: { h: Host; shape: NonNullable<Shape["amount"]> }) {
  const [least, most] = amount(h.rc.row, h.k);
  const set = (l: number, m: number) => h.rc.setRow((r) => setAmount(r, h.k, l, m));
  const unit = shape.unit && <span className="weak">{shape.unit}</span>;
  if (!shape.range && least === most) {
    return (
      <span className="row nowrap">
        <NumberBox value={least} onChange={(v) => set(v, v)} />
        {unit}
      </span>
    );
  }
  return (
    <span className="row nowrap">
      <NumberBox value={least} onChange={(v) => v <= most && set(v, most)} onDone={(v) => v > most && set(v, v)} />
      <span className="weak">to</span>
      <NumberBox value={most} onChange={(v) => v >= least && set(least, v)} onDone={(v) => v < least && set(v, v)} />
      {unit}
    </span>
  );
}

const field = (n: Named, box: ReactNode) => (
  <FieldRow key={n.label} name={n.label} help={n.help}>
    {box}
  </FieldRow>
);

/** The values a named kind has, in the order they read: what, then how much, then how often. */
function NamedValues({ h, shape }: { h: Host; shape: Shape }) {
  return (
    <>
      {shape.misc && field(shape.misc, <Naming h={h} stem="effectMiscValue" what={shape.misc.what} />)}
      {shape.spell && field(shape.spell, <Naming h={h} stem="effectTriggerSpell" what={{ as: "spell" }} />)}
      {shape.item && field(shape.item, <Naming h={h} stem="effectItemType" what={{ as: "item" }} />)}
      {shape.amount && field(shape.amount, <Amount h={h} shape={shape.amount} />)}
      {shape.every &&
        field(
          shape.every,
          <span className="row nowrap">
            <Seconds c={h.rc} col={column("effectAmplitude", h.k)} />
            <span className="weak">s</span>
          </span>,
        )}
    </>
  );
}

/** The numbers of a kind kinds.ts doesn't name, as stored, under the server's names. */
const STORED: [stem: string, name: string, help: string][] = [
  ["effectBasePoints", "Base points", "The effect's amount is this plus its die: with a die of 1 side from 1 (the usual), the amount is one more than this."],
  ["effectDieSides", "Die sides", "The most the die adds. 1 or less: the die always adds its least."],
  ["effectBaseDice", "Base dice", "The least the die adds (1 in nearly every spell)."],
  ["effectMiscValue", "Misc value", "A number whose meaning is the kind's own: a creature, a school mask, a power, a skill…"],
  ["effectTriggerSpell", "Trigger spell", "Another spell, for the kinds that cast, teach or need one."],
  ["effectItemType", "Item type", "An item, or a mask of spell families, for the kinds that read one."],
  ["effectAmplitude", "Amplitude", "The time between its ticks in ms, for the auras that act over time."],
];
function StoredValues({ h }: { h: Host }) {
  return (
    <>
      <span className="amber">forge doesn't name this kind's values yet: they are shown as stored, under the server's names.</span>
      {STORED.map(([stem, name, help]) => (
        <FieldRow key={stem} name={name} help={help}>
          <NumberBox value={read(h, stem)} onChange={(v) => write(h, stem, v)} />
        </FieldRow>
      ))}
    </>
  );
}

// ── The inspector ────────────────────────────────────────────────────────────────

const TARGET_HELP = "Whom or where the effect acts on. The spell can only be cast when it has what its effects ask for (an enemy targeted, a spot on the ground…).";
const AREA_HELP = "A second pick made from the first: the enemies around where the caster stands, the spot a teleport goes to. None: the first is all.";
const RADIUS_HELP = "How far from its middle an area reaches. Only areas read it.";

/** Everything about effect `k`. */
function Inspector({ h }: { h: Host }) {
  const [open, setOpen] = useState(false);
  const r = h.rc.row;
  const kind = read(h, "effect");
  const shape = effectShape(kind);
  const values = named(r, h.k);
  const [a, b, radius] = [read(h, "effectImplicitTargetA"), read(h, "effectImplicitTargetB"), read(h, "effectRadiusIndex")];
  const area = !!shape?.area || isArea(a) || isArea(b) || radius !== 0;
  const [jumps, perLevel, perCombo] = [read(h, "effectChainTarget"), float(r, column("effectRealPointsPerLevel", h.k)), float(r, column("effectPointsPerComboPoint", h.k))];
  const decimal = (stem: string, value: number) => <NumberBox decimal value={value} onChange={(v) => h.rc.setRow((x) => setFloat(x, column(stem, h.k), v))} />;

  const target = (stem: string) => <Choice value={read(h, stem)} options={withValue(TARGETS, read(h, stem), "Target")} onChange={(v) => write(h, stem, v)} />;
  const areaRow = (
    <FieldRow name="Area target" help={AREA_HELP}>
      {target("effectImplicitTargetB")}
    </FieldRow>
  );
  const radiusRow = (
    <FieldRow name="Radius" help={RADIUS_HELP}>
      <IdBox value={radius} onChange={(v) => write(h, "effectRadiusIndex", v)} lookup={h.st.dbc.radii} />
    </FieldRow>
  );
  // What is set under Other, named beside it while it is shut.
  const set = [jumps > 1 && "Jumps to", perLevel !== 0 && "Per level", perCombo !== 0 && "Per combo point"].filter(Boolean).join(", ");

  return (
    <div className="grid">
      <FieldRow name="Does" help="What the effect does. Picking another kind keeps its amount and targets and empties the values that would mean something else.">
        <Choice value={kind} options={withValue(EFFECT_OPTIONS, kind, "Effect")} onChange={(v) => v !== kind && h.rc.setRow((x) => setKind(x, h.k, "effect", v))} />
      </FieldRow>
      {shape?.aura && (
        <FieldRow name="Aura" help="What the aura does to whoever has it, for as long as it lasts (the spell's Duration).">
          <Choice
            value={read(h, "effectApplyAuraName")}
            options={withValue(AURA_OPTIONS, read(h, "effectApplyAuraName"), "Aura")}
            onChange={(v) => v !== read(h, "effectApplyAuraName") && h.rc.setRow((x) => setKind(x, h.k, "effectApplyAuraName", v))}
          />
        </FieldRow>
      )}
      {values ? <NamedValues h={h} shape={values} /> : <StoredValues h={h} />}
      <FieldRow name="Target" help={TARGET_HELP}>
        {target("effectImplicitTargetA")}
      </FieldRow>
      {b !== 0 && areaRow}
      {area && radiusRow}
      <Other open={open} onToggle={() => setOpen(!open)} set={set || undefined}>
        {b === 0 && areaRow}
        {!area && radiusRow}
        <FieldRow name="Jumps to" help="How many targets it reaches in all, jumping from one to the next (chain lightning: 3). 0 or 1: only its target.">
          <NumberBox value={jumps} min={0} onChange={(v) => write(h, "effectChainTarget", v)} />
        </FieldRow>
        <FieldRow name="Per level" help="Added to the amount for each level its caster has past the spell's own level (General › Level), up to the spell's highest level.">
          {decimal("effectRealPointsPerLevel", perLevel)}
        </FieldRow>
        <FieldRow name="Per combo point" help="Added to the amount for each combo point its caster has on the target.">
          {decimal("effectPointsPerComboPoint", perCombo)}
        </FieldRow>
      </Other>
    </div>
  );
}

// ── The box ──────────────────────────────────────────────────────────────────────

/** The effects: a line each, and the marked one's values beside them. */
export function EffectsBox({ rc, st }: { rc: RC; st: State }) {
  const used = usedSlots(EFFECT_BOX, rc);
  // The effect the inspector shows, by its place in the list.
  const [marked, setMarked] = useState(0);
  const at = Math.max(0, Math.min(marked, used.length - 1));
  const k = used[at];
  return (
    <SlotsBox
      s={EFFECT_BOX}
      c={rc}
      // A new effect: 1 damage to the enemy targeted.
      fill={(r, slot) => {
        setInt(r, column("effect", slot), EFFECT.damage);
        setAmount(r, slot, 1, 1);
        setInt(r, column("effectImplicitTargetA", slot), 6);
      }}
      onAdded={(slot) => setMarked([...used, slot].sort((x, y) => x - y).indexOf(slot))}
      cells={(slot) => [<Cut key="does">{effectWords(rc.row, slot)}</Cut>]}
      aside={k !== undefined && <Inspector key={k} h={{ rc, st, k }} />}
      marked={at}
      onPicked={(picked) => picked.length > 0 && setMarked(picked[picked.length - 1])}
    />
  );
}

/** What each effect of a row lacks that its kind can't do without. */
function lacking(r: Row): string[] {
  const out: string[] = [];
  for (let k = 1; k <= EFFECT_SLOTS; k++) {
    const shape = effectShape(int(r, column("effect", k)));
    if (shape?.aura && int(r, column("effectApplyAuraName", k)) === 0) out.push(`Effect ${k} applies no aura`);
    const values = named(r, k);
    if (values?.misc?.must && int(r, column("effectMiscValue", k)) === 0) out.push(`Effect ${k} has no ${values.misc.label.toLowerCase()} picked`);
    if (values?.spell && int(r, column("effectTriggerSpell", k)) === 0) out.push(`Effect ${k} has no spell picked`);
    if (values?.item && int(r, column("effectItemType", k)) === 0) out.push(`Effect ${k} has no item picked`);
  }
  return out;
}

/** Save's blocker: an effect that lacks what its kind can't do without. One the spell
 *  already lacked when it was read is let through: some sixty of the game's own spells are
 *  so, and the server's code for them fills the gap. */
export function effectsBlocker(now: Row, loaded: Row | undefined): string | null {
  const already = new Set(loaded ? lacking(loaded) : []);
  const problem = lacking(now).find((p) => !already.has(p));
  return problem ? `${problem} (General › Effects)` : null;
}
