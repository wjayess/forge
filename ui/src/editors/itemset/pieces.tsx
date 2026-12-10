// The item set editor's two list boxes: its pieces (the items, in the tooltip's order) and
// its bonuses (a spell at a piece count), and what in them stops a save.

import { int, setInt } from "../../data/record";
import { SlotsBox, usedSlots } from "../../editor/slots";
import { useTipData } from "../../editor/tipdata";
import { Cut } from "../../kit/basics";
import { IdBox, NumberBox } from "../../kit/boxes";
import { bonusesOf, Names, piecesOf, RC, State } from "./shared";

/** The pieces: an item per row, where it's worn, and ⏶⏷ for its place in the tooltip. */
export function PiecesBox({ rc, n }: { rc: RC; n: Names }) {
  const s = n.pieces;
  const used = usedSlots(s, rc);
  const swap = (a: number, b: number) =>
    rc.setRow((r) => {
      const [x, y] = [int(r, `Item${a}`), int(r, `Item${b}`)];
      setInt(r, `Item${a}`, y);
      setInt(r, `Item${b}`, x);
    });
  return (
    <SlotsBox
      s={s}
      c={rc}
      cells={(k) => {
        const entry = int(rc.row, `Item${k}`);
        const item = n.item(entry);
        const at = used.indexOf(k);
        const elsewhere = item && item.set !== 0 && item.set !== rc.loaded.id ? item.set : 0;
        return [
          <span className="row nowrap" key="item">
            <IdBox value={entry} lookup={n.items} onChange={(v) => rc.setRow((r) => setInt(r, `Item${k}`, v))} />
            {elsewhere !== 0 && <span className="amber">{`In ${n.setName(elsewhere)}: Save moves it here`}</span>}
          </span>,
          <span className="weak" key="slot">
            {item ? n.slotName(item.slot) : "—"}
          </span>,
          <span className="row nowrap" key="order">
            <button className="icon" disabled={at <= 0} title="List it before the one above" onClick={() => swap(used[at - 1], k)}>
              ⏶
            </button>
            <button className="icon" disabled={at + 1 >= used.length} title="List it after the one below" onClick={() => swap(k, used[at + 1])}>
              ⏷
            </button>
          </span>,
        ];
      }}
    />
  );
}

/** The bonuses: how many pieces, the spell, and what the tooltip will say of it. */
export function BonusesBox({ rc, n, st }: { rc: RC; n: Names; st: State }) {
  const tip = useTipData(bonusesOf(rc.row, n).map((b) => b.spell), 0);
  const count = piecesOf(rc.row, n).length;
  const short = bonusesOf(rc.row, n).some((b) => b.pieces > count);
  return (
    <SlotsBox
      s={n.bonuses}
      c={rc}
      by={(k) => int(rc.row, `Threshold${k}`)}
      fill={(r, k) => setInt(r, `Threshold${k}`, 2)}
      note={short ? <span className="amber">{`A bonus asks for more pieces than the set's ${count}: nobody can get it.`}</span> : undefined}
      cells={(k) => {
        const spell = int(rc.row, `Spell${k}`);
        const does = spell === 0 ? null : tip.spell(spell);
        return [
          <NumberBox key="pieces" value={int(rc.row, `Threshold${k}`)} min={1} max={n.pieces.n} onChange={(v) => rc.setRow((r) => setInt(r, `Threshold${k}`, v))} />,
          <span className="row nowrap" key="spell">
            <IdBox value={spell} lookup={st.dbc.spells} onChange={(v) => rc.setRow((r) => setInt(r, `Spell${k}`, v))} />
          </span>,
          does ? (
            <Cut key="does">{does}</Cut>
          ) : (
            <span className="weak" key="does">
              {spell === 0 ? "—" : "The spell has no description"}
            </span>
          ),
        ];
      }}
    />
  );
}

/** Save's blocker: a row with nothing picked, or the same item twice. */
export function listBlocker(rc: RC, n: Names): string | null {
  const pieces = usedSlots(n.pieces, rc).map((k) => int(rc.row, `Item${k}`));
  if (pieces.includes(0)) return "A piece has no item picked (General)";
  const twice = pieces.find((entry, i) => pieces.indexOf(entry) !== i);
  if (twice !== undefined) return `${n.item(twice)?.name || `Item ${twice}`} is a piece twice (General)`;
  if (usedSlots(n.bonuses, rc).some((k) => int(rc.row, `Spell${k}`) === 0)) return "A bonus has no spell picked (General)";
  return null;
}
