// The quest editor's More tab: emotes and scripts.

import { Slots } from "../../editor/slots";
import { C, Num } from "./shared";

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

/** A script id and, read only, how many steps it has (the steps on hover). */
export function Script({ c, col, table }: { c: C; col: string; table: string }) {
  const steps = c.loaded.scripts[table] ?? [];
  return (
    <span className="row">
      <Num c={c} col={col} />
      {steps.length > 0 && (
        <span className="weak" title={steps.map(([delay, cmd, note]) => `${delay} ms: command ${cmd} (${note})`).join("\n")}>
          {`${steps.length} steps (read only)`}
        </span>
      )}
    </span>
  );
}
