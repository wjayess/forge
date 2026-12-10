// The item editor's worn preview: the item as edited on a player race's body (the kit's
// BodyPreview: the race and sex are picked under it). Only for what shows on a body: armour,
// cloaks, tabards, weapons, shields and things held.

import { int } from "../../data/record";
import { Body, BodyPreview, lastBody } from "../../kit/body";
import { C, Names, row } from "./shared";

export const WORN_HELP =
  "How it looks on a character, as edited: armour on the body, a helm, shoulders and a cloak as the game fits them, a weapon or shield in hand (a bow or gun held, not fired). Pick the race and sex under it; the skin, face and hair are picked at random for each item and race. Drag to turn it, right-drag to move the view, the wheel zooms.";

/** Whether the item shows on a body: it has a look and is worn or held somewhere forge draws. */
const shows = (c: C, n: Names): boolean => {
  const r = row(c);
  return !!r && int(r, "display_id") > 0 && n.t.shown_worn.includes(int(r, "inventory_type"));
};

/** The body this record's preview shows: the one picked here, else the one picked last
 *  (until a race is picked, the first the item allows). */
const bodyOf = (c: C): Body => (c.side.worn as Body | undefined) ?? lastBody.for(int(row(c) ?? {}, "allowable_race"));

/** What forge draws for the record: the body picked and the patch row shown; nothing for an
 *  item that doesn't show on a body. */
export const wornLook = (c: C, n: Names) => (shows(c, n) ? { ...bodyOf(c), row: c.at } : null);

export function WornPreview({ c, n }: { c: C; n: Names }) {
  if (!shows(c, n)) return null;
  return <BodyPreview help={WORN_HELP} body={bodyOf(c)} onPick={(body) => c.setSide("worn", () => body)} />;
}
