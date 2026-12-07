// Broadcast texts (broadcast_text, translations in locales_broadcast_text): the words creatures
// say and show. A gossip menu's greetings and options and a script's Say steps all name them;
// what they share is here: their rows (a new text, a copy), the box editing one's words in
// place (`Words`), and new ids, handed out from one counter kept in the record's side (reset
// when the record is read again), since a save may make new texts in several places at once:
//
//   const b = reserveBroadcasts(c, info.next_broadcast, 1);
//   <Words d={d} b={b} others={n} edit={…} newId={…} onCopy={…} />

import { useState } from "react";
import { int, newRow, RecordData, Row, rows, rowsMut, setInt, setText, text } from "../data/record";
import type { Ctx } from "../editor/spec";
import { Copy, Help } from "../kit/basics";
import { TextArea } from "../kit/boxes";

export const BROADCAST = "broadcast_text";
export const BROADCAST_LOCALES = "locales_broadcast_text";

export const btRow = (d: RecordData, b: number) => rows(d, BROADCAST).find((r) => int(r, "entry") === b);


const SIDE = "broadcasts";

/** `n` new broadcast text ids, the first returned: past `next` (forge's next free id) and past
 *  every id already handed out for this save. */
export function reserveBroadcasts(c: Pick<Ctx<any>, "side" | "setSide">, next: number, n: number): number {
  const first = Math.max(c.side[SIDE] ?? 0, next);
  c.setSide(SIDE, () => first + n);
  return first;
}

export function newBroadcast(d: RecordData, b: number, male: string): boolean {
  const r = newRow(d, BROADCAST, { entry: b });
  if (!r) return false;
  setText(r, "male_text", male);
  rowsMut(d, BROADCAST).push(r);
  return true;
}

/** A copy of broadcast text `b` (and its translations) as `to`. */
export function copyBroadcast(d: RecordData, b: number, to: number) {
  const r = btRow(d, b);
  if (!r) return;
  const c = structuredClone(r);
  setInt(c, "entry", to);
  rowsMut(d, BROADCAST).push(c);
  const l = rows(d, BROADCAST_LOCALES).find((x) => int(x, "entry") === b);
  if (l) {
    const lc = structuredClone(l);
    setInt(lc, "entry", to);
    rowsMut(d, BROADCAST_LOCALES).push(lc);
  }
}

/** A broadcast text's words: the text (as many lines as it needs), the female players' text
 *  when it differs, and a note when it's used elsewhere ("Make its own copy"). `d` holds the
 *  text's rows; `others` = how many other places show it; `edit` changes `d` (resolves with
 *  whether it was changed); `newId` hands out an id for a copy; `onCopy` points the place
 *  showing it at the copy. */
export function Words(p: { d: RecordData; b: number; others: number; edit(fn: (d: RecordData) => void): Promise<boolean>; newId(): number; onCopy(to: number): void }) {
  const { d, b, edit } = p;
  const [asked, setAsked] = useState(false);
  const r = btRow(d, b);
  if (!r) return <span className="red">{`Text ${b} is missing from broadcast_text`}</span>;
  const male = text(r, "male_text");
  const female = text(r, "female_text");
  const same = female === "" || female === male;
  const n = p.others;
  const withRow = (fn: (x: Row) => void) =>
    edit((x) => {
      const y = rowsMut(x, BROADCAST).find((z) => int(z, "entry") === b);
      if (y) fn(y);
    });
  return (
    <div className="col" style={{ alignItems: "stretch" }}>
      <span className="row wrap">
        <span className="weak">{`text ${b}`}</span>
        <Copy text={String(b)} />
        {n > 0 && (
          <>
            <span className="amber">{n === 1 ? "also used in 1 other place" : `also used in ${n} other places`}</span>
            <Help text="These words are also used elsewhere (other menus, scripts' lines): an edit changes them there too. Make its own copy gives this place the same words under a new id." />
            <button
              className="small"
              title="The same words under a new id, used only here"
              onClick={() => {
                const to = p.newId();
                void edit((x) => copyBroadcast(x, b, to)).then((done) => done && p.onCopy(to));
              }}
            >
              Make its own copy
            </button>
          </>
        )}
      </span>
      <TextArea
        value={male}
        rows={1}
        onChange={(v) =>
          void withRow((x) => {
            setText(x, "male_text", v);
            // Female text the same as the male (or none): it follows the male text.
            if (same && female !== "") setText(x, "female_text", v);
          })
        }
      />
      {!same || asked ? (
        <>
          <span className="weak">For female players:</span>
          <TextArea value={female} rows={1} onChange={(v) => void withRow((x) => setText(x, "female_text", v))} />
        </>
      ) : (
        <span className="row">
          <button
            className="small"
            title={'Some lines change with the player\'s gender ("sir" / "madam")'}
            onClick={() => void withRow((x) => setText(x, "female_text", male)).then((done) => done && setAsked(true))}
          >
            + Add words for female players
          </button>
        </span>
      )}
    </div>
  );
}
