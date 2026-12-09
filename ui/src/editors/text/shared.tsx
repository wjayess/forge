// What every part of the Texts editor uses: what forge sends (every text, and with one who
// shows it), the rows it edits, and what the numbers mean.

import { useMemo } from "react";
import { useDbcNames } from "../../data/names";
import { mainRow } from "../../editor/fields";
import type { Ctx } from "../../editor/spec";
import { Option, options } from "../../kit/boxes";
import { ListItem } from "../../kit/recordlist";
import { BROADCAST } from "../../lists/broadcast";
import { useCommands } from "../../lists/scripts/shared";

export { BROADCAST as TEXTS, BROADCAST_LOCALES as LOCALES } from "../../lists/broadcast";

/** Every text: [id, words, how it is said]. */
export type Catalog = [number, string, number][];

export type Extra = {
  /** Who shows it: [what ("script", "creature", "object", "note"), id, a line naming it]. */
  users: [string, number, string][];
};
export type C = Ctx<Extra>;

export const { row, setRow, rowCtx } = mainRow<Extra>(BROADCAST);

export function names(cat: Catalog | undefined) {
  const items: ListItem[] = (cat ?? []).map(([id, words]) => {
    const text = words || "(no words)";
    return { id, text, lc: text.toLowerCase() };
  });
  return { items };
}
export type Names = ReturnType<typeof names>;

/** The languages a text can be said in (VMaNGOS' `Language`): one a player doesn't know shows
 *  garbled. */
export const LANGUAGES: Option[] = options([
  [0, "Universal (everyone understands)"],
  [1, "Orcish"],
  [2, "Darnassian"],
  [3, "Taurahe"],
  [6, "Dwarvish"],
  [7, "Common"],
  [8, "Demonic"],
  [9, "Titan"],
  [10, "Thalassian"],
  [11, "Draconic"],
  [12, "Kalimag"],
  [13, "Gnomish"],
  [14, "Troll"],
  [33, "Gutterspeak"],
]);

/** What the editor looks names up in: how a text can be said (the script steps' own list),
 *  the emotes and the sounds. */
export function useTextState() {
  const cmds = useCommands();
  const dbc = useDbcNames();
  return useMemo(() => ({ chat: options(cmds?.options.chat ?? []), emotes: options([[0, "None"], ...dbc.emotes.all]), sounds: dbc.sounds }), [cmds, dbc]);
}
export type State = ReturnType<typeof useTextState>;
