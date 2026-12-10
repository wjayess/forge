// What the random suffix editor's General tab is made of besides its fields: the
// enchantments box, the suffix on an item's tooltip, and the items that can roll it.

import { int, setInt, text } from "../../data/record";
import { UserLines } from "../../editor/links";
import { SlotsBox, usedSlots } from "../../editor/slots";
import { IdBox } from "../../kit/boxes";
import { GameTip, HelpedTip, TIP, TipLine } from "../../kit/gametip";
import { C, givesLines, Names, RC, row, State } from "./shared";

/** The enchantments: one per row. */
export function EnchantsBox({ rc, n, st }: { rc: RC; n: Names; st: State }) {
  return (
    <SlotsBox
      s={n.enchants}
      c={rc}
      cells={(k) => [
        <span className="row nowrap" key="enchant">
          <IdBox value={int(rc.row, `Enchantment${k}`)} lookup={st.dbc.enchants} onChange={(v) => rc.setRow((r) => setInt(r, `Enchantment${k}`, v))} />
        </span>,
      ]}
    />
  );
}

/** Save's blocker: a row with nothing picked, or the same enchantment twice. */
export function listBlocker(rc: RC, n: Names): string | null {
  const picked = usedSlots(n.enchants, rc).map((k) => int(rc.row, `Enchantment${k}`));
  if (picked.includes(0)) return "An enchantment row has nothing picked (General)";
  if (picked.some((id, i) => picked.indexOf(id) !== i)) return "The same enchantment is in it twice (General)";
  return null;
}

const TIP_HELP =
  "How the suffix reads on an item that rolled it, as edited: the item's name with the suffix after it, in the item's quality colour, then a white line for each enchantment, where the item's own stat bonuses are. The item is one of those that can roll it (… when none can yet).";

/** The suffix on an item's tooltip: the suffixed name and the enchantments' lines. */
export function SuffixTip({ c, n, st }: { c: C; n: Names; st: State }) {
  const r = row(c);
  if (!r) return null;
  const [item, color] = c.loaded.sample ?? ["…", null];
  // The game joins the two with a space.
  const lines: TipLine[] = [{ text: `${item} ${text(r, "Name0")}`.trim(), color: color ?? TIP.white, title: true }];
  for (const line of givesLines(r, n, st)) lines.push({ text: line });
  return (
    <HelpedTip help={TIP_HELP}>
      <GameTip lines={lines} />
    </HelpedTip>
  );
}

/** The items whose random suffix list has it. */
export function UsedBy({ c }: { c: C }) {
  const more = c.loaded.users_total - c.loaded.users.length;
  return (
    <div className="col">
      <UserLines users={c.loaded.users} c={c} empty="No item can roll it yet: add it to an item's Random suffix list (the item editor, Stats)." />
      {more > 0 && <span className="weak">{`and ${more} more`}</span>}
    </div>
  );
}
