// The spell editor as data: its tabs, sections and fields (editor/spec.ts says what each
// part means). One row is edited: the row of the server's spell_template the server uses.

import { fromWire, int, rows, setInt, text } from "../../data/record";
import { Seconds } from "../../editor/fields";
import { UserLines } from "../../editor/links";
import type { EditorSpec, Loaded } from "../../editor/spec";
import { Choice, NumberBox } from "../../kit/boxes";
import { EffectsBox, effectsBlocker } from "./effects";
import { C, COSTS, Extra, Names, RAGE, RC, row, rowCtx, SCHOOLS, SPELLS, State, withValue } from "./shared";
import { SpellTip } from "./tooltip";
import { NewSpell } from "./wizard";

/** A time kept in ms, typed in seconds. */
const seconds = (col: string) => (c: RC) => (
  <span className="row nowrap">
    <Seconds c={c} col={col} />
    <span className="weak">s</span>
  </span>
);

/** What the spell costs: an amount of a power. Rage is kept in tenths and typed whole; the
 *  amount shown stays when the power changes. */
function Cost({ c }: { c: RC }) {
  const power = int(c.row, "powerType");
  const per = (p: number) => (p === RAGE ? 10 : 1);
  const shown = int(c.row, "manaCost") / per(power);
  return (
    <span className="row nowrap">
      <NumberBox decimal={power === RAGE} min={0} value={shown} onChange={(v) => c.setRow((r) => setInt(r, "manaCost", Math.round(v * per(power))))} />
      <Choice
        value={power}
        options={withValue(COSTS, power, "Power")}
        onChange={(p) =>
          c.setRow((r) => {
            setInt(r, "powerType", p);
            setInt(r, "manaCost", Math.round(shown * per(p)));
          })
        }
      />
    </span>
  );
}

/** What the server does with this spell that the game's files don't show. */
function ServerNotes({ c }: { c: C }) {
  const corrected = c.loaded.corrected;
  return (
    <div className="col">
      {!c.loaded.in_client && <span>Only the server has this spell: the game's own files don't, so it has no name, tooltip or look in the game. Save changes the server's row alone.</span>}
      {corrected.length > 0 && (
        <span>
          {`The server corrects ${corrected.length === 1 ? "one value" : `${corrected.length} values`} of this spell (spell_mod, spell_effect_mod): ${corrected.join(", ")}. `}
          They are shown as corrected, and Save keeps the correction in step with what is typed.
        </span>
      )}
    </div>
  );
}

export function spec(_n: Names, st: State): Omit<EditorSpec<Extra>, "key"> {
  const nameOf = (c: C) => text(row(c) ?? {}, "name") || `Spell ${c.loaded.id}`;

  return {
    title: "Spell editor",
    noun: "spell",
    plural: "spells",
    wizard: (p) => <NewSpell {...p} st={st} />,
    newHover: "Make a spell: its name, and a spell it starts as a copy of",

    parse: (raw): Loaded<Extra> => ({ ...raw, record: fromWire(raw.record) }),
    name: nameOf,
    subname: (c) => text(row(c) ?? {}, "nameSubtext"),
    summary: (c) => {
      const r = row(c) ?? {};
      const school = SCHOOLS.find((s) => s.value === int(r, "school"))?.label ?? `School ${int(r, "school")}`;
      const level = int(r, "spellLevel");
      return [
        { text: `${school} spell`, tab: "General" },
        ...(level > 0 ? [{ text: `Level ${level}`, tab: "General" }] : []),
        ...(c.loaded.in_client ? [] : [{ text: "Only on the server", tab: "General" }]),
      ];
    },

    blocker: (c) => {
      const r = row(c);
      if (!r) return null;
      if (text(r, "name").trim() === "") return "It needs a name (General)";
      return effectsBlocker(r, rows(c.loaded.record, SPELLS)[c.at]);
    },
    label: (c) => `Edit spell ${nameOf(c)} (${c.loaded.id})`,

    tabs: [
      {
        name: "General",
        sections: [
          {
            title: "General",
            table: SPELLS,
            aside: (c) => <SpellTip c={c} st={st} />,
            fields: [
              { kind: "text", col: "name", label: "Name", help: "What the game calls it: on its tooltip, in the spellbook and in the combat log." },
              { kind: "text", col: "nameSubtext", label: "Rank", help: 'The small text beside its name: "Rank 3", "Racial", "Passive". Empty = none. It is only words: which spell is the next rank of which is kept elsewhere (spell_chain).' },
              {
                kind: "area",
                col: "description",
                rows: 3,
                label: "Description",
                help: "The tooltip's text. A $ and a letter stand for one of the spell's numbers, filled in by the game: $s1 = effect 1's amount (a least and a most read \"14 to 22\"), $m1 its least, $M1 its most, $o1 = effect 1's total over its duration, $t1 = the seconds between its ticks, $d = the duration, $a1 = effect 1's radius, $r = the range, $x1 = the targets it jumps to, $h = its proc chance, $n = its charges. A number before the letter reads another spell's ($133s1). The tooltip beside these fields shows the result.",
              },
              { kind: "area", col: "auraDescription", rows: 2, label: "Buff description", help: "What the buff or debuff the spell leaves says when hovered. The same $ numbers work here. Empty = none." },
              { kind: "id", col: "spellIconId", label: "Icon", help: "Its picture in the spellbook, on the action bar and as a buff, by the picture's file name.", lookup: st.dbc.spellIcons },
              { kind: "choice", col: "school", label: "School", help: "The kind of magic it is: what its damage is resisted by, which bonuses add to it, and what a school lockout stops. Physical is also what abilities that aren't magic are.", options: SCHOOLS },
            ],
          },
          {
            title: "Casting",
            table: SPELLS,
            fields: [
              { kind: "id", col: "castingTimeIndex", label: "Cast time", help: "How long it takes to cast, one of the game's list of cast times. A channeled spell is instant here: how long it is channeled is its Duration.", lookup: st.dbc.castTimes },
              { kind: "custom", label: "Cooldown", help: "Seconds before the same caster can cast it again. 0 = none.", draw: seconds("recoveryTime") },
              { kind: "id", col: "rangeIndex", label: "Range", help: "How far away its target may be, one of the game's list of ranges.", lookup: st.dbc.ranges },
              { kind: "id", col: "durationIndex", label: "Duration", help: "How long what it leaves lasts: its auras, its summons, the area it leaves. One of the game's list of durations. None = it is over at once (or, for a passive spell, never).", lookup: st.dbc.durations },
              { kind: "custom", label: "Cost", help: "What casting it takes from the caster. Creatures pay it too. 0 = free.", draw: (c) => <Cost c={c} /> },
              { kind: "int", col: "spellLevel", label: "Level", help: "The level the spell is: its amounts that grow per level grow from here, and its target's level is weighed against it." },
              { kind: "custom", label: "Group cooldown", help: "Seconds before the caster can cast any spell of the same cooldown group (every healing potion). 0 = none.", rare: true, draw: seconds("categoryRecoveryTime") },
              { kind: "int", col: "category", label: "Cooldown group", help: "The group whose cooldown it shares (SpellCategory.dbc). 0 = none.", rare: true },
              { kind: "custom", label: "Global cooldown", help: "Seconds before the caster can cast anything else: 1.5 for most spells, 1 for a rogue's, 0 for what can be cast at any time.", rare: true, draw: seconds("startRecoveryTime") },
              { kind: "int", col: "manaCostPercentage", label: "Cost in percent", help: "The cost as a percent of the caster's base mana, instead of an amount. 0 = the amount above.", rare: true },
              { kind: "int", col: "manaPerSecond", label: "Cost per second", help: "Taken each second while it is channeled, on top of the cost.", rare: true },
              { kind: "int", col: "baseLevel", label: "Lowest level", help: "The lowest caster level its amounts count from.", rare: true },
              { kind: "int", col: "maxLevel", label: "Highest level", help: "The caster level past which its amounts stop growing. 0 = no limit.", rare: true },
            ],
          },
          {
            title: "What it does",
            before: (c) => {
              const rc = rowCtx(c);
              return rc ? <EffectsBox key={c.loaded.id} rc={rc} st={st} /> : null;
            },
            find: ["Effects"],
          },
          {
            title: "Used by",
            help: "What casts it or leads to it: items, enchantments, creatures through their spell lists, trainers that teach it and spells that trigger it (the first 100 of each), each with ✏. A spell nothing uses can still be cast by the server's own code or a script.",
            before: (c) => <UserLines users={c.loaded.users} c={c} empty="Nothing uses it yet: give it to an item (Spells), an enchantment, a creature's spell list or a trainer." />,
            find: ["Used by"],
          },
          {
            title: "On the server",
            help: "What the server does with this spell that the game's own files don't show.",
            when: (c) => !c.loaded.in_client || c.loaded.corrected.length > 0,
            before: (c) => <ServerNotes c={c} />,
          },
        ],
      },
      {
        name: "Advanced",
        advanced: [{ table: SPELLS, title: "spell_template", fixed: ["entry", "build"] }],
      },
    ],
  };
}
