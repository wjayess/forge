// The quest editor's More tab: emotes, and the scripts it runs when taken and turned in.

import { int, setInt, text } from "../../data/record";
import { Slots } from "../../editor/slots";
import { ScriptBox } from "../../lists/scripts";
import { C, row, setRow } from "./shared";

const emoteSlots = (title: string, col: string, help: string): Slots => ({
  title,
  help,
  n: 4,
  cols: [col, `${col}Delay`],
  used: 2,
  full: "At most 4 emotes",
  columns: [
    { heading: "Emote", help: "The emote.", fill: true },
    { heading: "After (ms)", help: "Milliseconds after the one before." },
  ],
});
export const OFFER_EMOTES = emoteSlots("Emotes when offered", "DetailsEmote", "Emotes the giver plays while offering the quest, in order.");
export const TURNIN_EMOTES = emoteSlots("Emotes when turned in", "OfferRewardEmote", "Emotes the ender plays when it's turned in, in order.");

/** What the quest runs when it is taken or turned in: a script box each (lists/scripts/). */
const SCRIPTS: [col: string, table: string, slot: string, title: string, help: string][] = [
  ["StartScript", "quest_start_scripts", "start", "When taken", "What happens when a player takes the quest (StartScript, quest_start_scripts): its steps, by the second."],
  ["CompleteScript", "quest_end_scripts", "end", "When turned in", "What happens when the quest is turned in (CompleteScript, quest_end_scripts): its steps, by the second."],
];

export function Scripts({ c }: { c: C }) {
  const r = row(c);
  if (!r) return null;
  return (
    <>
      {SCRIPTS.map(([col, table, slot, title, help]) => (
        <ScriptBox
          key={slot}
          c={c}
          me={{ kind: "quest", id: c.loaded.id }}
          name={text(r, "Title")}
          table={table}
          slot={slot}
          current={int(r, col)}
          setColumn={(id) => setRow(c, (x) => setInt(x, col, id))}
          prefer={c.loaded.id}
          title={title}
          help={help}
        />
      ))}
    </>
  );
}
