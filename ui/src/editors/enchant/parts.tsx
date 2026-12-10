// What the enchantment editor's General tab is made of besides its fields: the effects box,
// and what gives the enchantment.

import { int, Row, setInt } from "../../data/record";
import { UserLines } from "../../editor/links";
import { SlotsBox, usedSlots } from "../../editor/slots";
import { Choice, IdBox, NumberBox } from "../../kit/boxes";
import { C, castsSpell, KIND, KINDS, Names, needsAmount, RC, SCHOOLS, State, STATS } from "./shared";

/** Set effect `k`'s amount. The table keeps it twice (a least and a most, the same number
 *  in nearly every row of the game's, of which the server reads the first). */
function setAmount(r: Row, k: number, amount: number) {
  setInt(r, `Amount${k}`, amount);
  setInt(r, `AmountMax${k}`, amount);
}

/** Make effect `k` another kind: its old numbers would mean something else, so they go. */
function setKind(r: Row, k: number, kind: number) {
  setInt(r, `Effect${k}`, kind);
  setInt(r, `Arg${k}`, 0);
  setAmount(r, k, 0);
}

/** The effects: what each does, what with, and how much. */
export function EffectsBox({ rc, n, st }: { rc: RC; n: Names; st: State }) {
  const none = (
    <span className="weak" key="none">
      —
    </span>
  );
  return (
    <SlotsBox
      s={n.effects}
      c={rc}
      // A new effect: Stamina + 1.
      fill={(r, k) => {
        setKind(r, k, KIND.stat);
        setInt(r, `Arg${k}`, STATS[0].value);
        setAmount(r, k, 1);
      }}
      cells={(k) => {
        const [kind, amount, arg] = [int(rc.row, `Effect${k}`), int(rc.row, `Amount${k}`), int(rc.row, `Arg${k}`)];
        const setArg = (v: number) => rc.setRow((r) => setInt(r, `Arg${k}`, v));
        const what = castsSpell(kind) ? (
          <span className="row nowrap" key="what">
            <IdBox value={arg} lookup={st.dbc.spells} onChange={setArg} />
          </span>
        ) : kind === KIND.stat ? (
          <Choice key="what" value={arg} options={STATS} onChange={setArg} />
        ) : kind === KIND.resist ? (
          <Choice key="what" value={arg} options={SCHOOLS} onChange={setArg} />
        ) : kind === KIND.damage ? (
          none
        ) : (
          <NumberBox key="what" value={arg} min={0} onChange={setArg} />
        );
        return [
          <Choice key="does" value={kind} options={KINDS} onChange={(v) => v !== kind && rc.setRow((r) => setKind(r, k, v))} />,
          what,
          kind === KIND.worn ? (
            none
          ) : (
            <span className="row nowrap" key="amount">
              <NumberBox value={amount} min={0} max={kind === KIND.hit ? 100 : undefined} bad={needsAmount(kind) && amount === 0} onChange={(v) => rc.setRow((r) => setAmount(r, k, v))} />
              {kind === KIND.hit && <span className="weak">%</span>}
            </span>
          ),
        ];
      }}
    />
  );
}

/** Save's blocker: an effect with no spell picked, or one that gives 0. */
export function listBlocker(rc: RC, n: Names): string | null {
  for (const k of usedSlots(n.effects, rc)) {
    const kind = int(rc.row, `Effect${k}`);
    if (castsSpell(kind) && int(rc.row, `Arg${k}`) === 0) return "An effect has no spell picked (General)";
    if (needsAmount(kind) && int(rc.row, `Amount${k}`) === 0) return "An effect's amount is 0 (General)";
  }
  return null;
}

/** What gives it: the random suffixes (✏ each), then the spells that put it on an item. */
export function GivenBy({ c }: { c: C }) {
  return <UserLines users={c.loaded.users} c={c} empty="Nothing gives it yet: add it to a random suffix (Windows › Editors › Random suffixes)." />;
}
