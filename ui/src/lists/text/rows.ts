// A broadcast text's rows (broadcast_text, translations in locales_broadcast_text), wherever
// they are held (a gossip menu's record, or the texts kept beside a record: store.ts): finding
// one, a new one, a copy, new ids, and what its numbers mean.

import { int, newRow, RecordData, rows, rowsMut, setInt, setText, text } from "../../data/record";
import type { Ctx } from "../../editor/spec";
import { Option, options } from "../../kit/boxes";

export const BROADCAST = "broadcast_text";
export const BROADCAST_LOCALES = "locales_broadcast_text";

export const btRow = (d: RecordData, b: number) => rows(d, BROADCAST).find((r) => int(r, "entry") === b);
export const btLocales = (d: RecordData, b: number) => rows(d, BROADCAST_LOCALES).find((r) => int(r, "entry") === b);

/** Its words on one line: the male ones, else the female ("" = none). */
export function wordsOf(d: RecordData, b: number): string {
  const r = btRow(d, b);
  return r ? (text(r, "male_text") || text(r, "female_text")).replace(/\s+/g, " ").trim() : "";
}

/** The side's counter of new broadcast text ids: one for every place of a save (gossip menus
 *  and the texts beside the record), so two never hand out the same id. */
const COUNTER = "broadcasts";

/** `n` new broadcast text ids, the first returned: past `next` (forge's next free id) and past
 *  every id already handed out for this save. */
export function reserveBroadcasts(c: Pick<Ctx<any>, "side" | "setSide">, next: number, n: number): number {
  const first = Math.max(c.side[COUNTER] ?? 0, next);
  c.setSide(COUNTER, () => first + n);
  return first;
}

/** A new text `b` in `d` with these words; false when `d` can't hold one. */
export function newBroadcast(d: RecordData, b: number, male: string): boolean {
  const r = newRow(d, BROADCAST, { entry: b });
  if (!r) return false;
  setText(r, "male_text", male);
  rowsMut(d, BROADCAST).push(r);
  return true;
}

/** Text `b`'s rows (and translations) from `from` copied into `to` as text `id`. */
export function copyBroadcast(from: RecordData, b: number, to: RecordData, id: number) {
  const r = btRow(from, b);
  if (!r) return;
  const c = structuredClone(r);
  setInt(c, "entry", id);
  rowsMut(to, BROADCAST).push(c);
  const l = btLocales(from, b);
  if (l) {
    const lc = structuredClone(l);
    setInt(lc, "entry", id);
    rowsMut(to, BROADCAST_LOCALES).push(lc);
  }
}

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

/** A text plays up to three emotes. */
export const EMOTES = 3;
