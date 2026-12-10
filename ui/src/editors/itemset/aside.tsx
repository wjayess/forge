// Beside the item set editor's fields: the set's block of an item's tooltip as the game
// writes it, and the whole set worn on a player race's body (forge draws it:
// src/world/models/dressed.rs). Both follow the set as edited.

import { int, text } from "../../data/record";
import { ItemSet, setLines, useTipData } from "../../editor/tipdata";
import { Body, BodyPreview, lastBody } from "../../kit/body";
import { GameTip, HelpedTip } from "../../kit/gametip";
import { bonusesOf, C, Names, piecesOf, row, State } from "./shared";

const TIP_HELP =
  "The set's part of each piece's tooltip, as the game writes it and as edited: its name with how many pieces it has, the pieces, then each bonus by how many pieces it needs. For an item fresh in a bag, so no piece counts as worn and every line is grey.";

export const WORN_HELP =
  "How the whole set looks on a character: every piece that shows on a body, as its item is saved (a piece's look is set in the item editor), weapons in hand. Pick the race and sex under it; the skin, face and hair are picked at random for each set and race. Drag to turn it, right-drag to move the view, the wheel zooms.";

/** The set's block of the tooltip. */
export function SetTip({ c, n, st }: { c: C; n: Names; st: State }) {
  const r = row(c);
  const bonuses = r ? bonusesOf(r, n) : [];
  const tip = useTipData(bonuses.map((b) => b.spell), 0);
  if (!r) return null;
  const set: ItemSet = {
    name: text(r, "Name0"),
    items: piecesOf(r, n),
    // A bonus whose spell says nothing has no line, as in the game.
    bonuses: bonuses.flatMap((b): [number, string][] => {
      const does = tip.spell(b.spell);
      return does === null ? [] : [[b.pieces, does]];
    }),
    skill: int(r, "RequiredSkill"),
    skill_rank: int(r, "RequiredSkillRank"),
  };
  return (
    <HelpedTip help={TIP_HELP}>
      <GameTip lines={setLines(tip, set, (entry) => n.items.name(entry), (id) => st.dbc.skills.name(id))} />
    </HelpedTip>
  );
}

/** Whether any piece shows on a body. */
const shows = (c: C, n: Names): boolean => {
  const r = row(c);
  return !!r && piecesOf(r, n).some((entry) => n.showsWorn(n.item(entry)?.slot ?? 0));
};

/** The body this set's preview shows: the one picked here, else the one picked last. */
const bodyOf = (c: C): Body => (c.side.worn as Body | undefined) ?? lastBody.for(0);

/** What forge draws for the record: the body picked; nothing while no piece shows on one. */
export const wornLook = (c: C, n: Names) => (shows(c, n) ? bodyOf(c) : null);

export function SetWorn({ c, n }: { c: C; n: Names }) {
  if (!shows(c, n)) return null;
  return <BodyPreview help={WORN_HELP} body={bodyOf(c)} onPick={(body) => c.setSide("worn", () => body)} />;
}
