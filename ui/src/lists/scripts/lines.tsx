// A Say step's Lines: the texts it says (up to four; with several, one is picked at random
// each time), a list box with a line per text by its words, and under it the inline text
// editor (lists/text/) of the line marked: pick another text, make a new one, or change its
// words, how it's said, its emotes and translations right here.
//
// A text a removed (or re-pointed) line named goes with the save when nothing else shows it
// any more: none of this script's other lines, and no other place in the database.

import { useState } from "react";
import { int, Row, rows, setInt } from "../../data/record";
import { Cut } from "../../kit/basics";
import { ListBox } from "../../kit/listbox";
import { dropText, TextEditor, textsOf } from "../text";
import { useTextLookup } from "../text/store";
import { SAY, SAY_LINES } from "./shared";
import type { StepHost } from "./step";

/** How many Say lines of the script's steps name text `b` (step `skip`'s left out). */
function named(h: StepHost, b: number, skip: number | null): number {
  return rows(h.s.edit, h.s.table)
    .filter((_, k) => k !== skip)
    .filter((x) => int(x, "command") === SAY)
    .reduce((n, x) => n + SAY_LINES.filter((col) => int(x, col) === b).length, 0);
}

export function Lines(p: { h: StepHost; r: Row; i: number }) {
  const { h, r, i } = p;
  const lookup = useTextLookup(h.c);
  const ids = SAY_LINES.map((col) => int(r, col));
  const last = ids.reduce((n, b, k) => (b !== 0 ? k + 1 : n), 0);
  // Lines + showed that have no text yet.
  const [added, setAdded] = useState(0);
  const shown = Math.min(SAY_LINES.length, Math.max(last, added, 1));
  const [marked, setMarked] = useState(0);
  const at = Math.min(marked, shown - 1);
  // Whether this script, as saved, already says text `b` (so it is one of its uses).
  const here = (b: number) => (rows(h.s.read, h.s.table).some((x) => int(x, "command") === SAY && SAY_LINES.some((col) => int(x, col) === b)) ? 1 : 0);
  // Texts this step no longer names (its lines now `now`) go when nothing else shows them.
  const letGo = (gone: number[], now: number[]) => {
    const side = textsOf(h.c).texts;
    for (const b of new Set(gone)) {
      const t = side[b];
      if (b <= 0 || !t || now.includes(b) || named(h, b, i) > 0) continue;
      if (t.read === null || t.uses - here(b) <= 0) dropText(h.c, b);
    }
  };
  const setLines = (next: number[]) => {
    h.setStep(i, (y) => SAY_LINES.forEach((col, k) => setInt(y, col, next[k] ?? 0)));
    letGo(ids, next);
  };
  const rowsShown = ids.slice(0, shown).map((b) => [
    b === 0 ? <span key="w" className="weak">None: pick or make a text below</span> : <Cut key="w">{lookup.name(b) || `text ${b}`}</Cut>,
  ]);
  return (
    <>
      <ListBox
        title="Lines"
        help="What it says: a broadcast text per line. With several lines, one is picked at random each time. The marked line's text is under the box: pick another by its words or id, ✚ New text… makes one, and its words, how it's said, its emotes and translations change right there (for everything that shows it)."
        columns={[{ heading: "Text", help: "The words this line says.", fill: true }]}
        rows={rowsShown}
        marked={at}
        onPicked={(picked) => picked.length > 0 && setMarked(picked[picked.length - 1])}
        note={ids.filter((b) => b !== 0).length > 1 ? <span className="weak">One is picked at random.</span> : undefined}
        addHover="Add a line"
        addOff={shown >= SAY_LINES.length ? `${SAY_LINES.length} at most` : undefined}
        onAdd={() => {
          setAdded(shown + 1);
          setMarked(shown);
        }}
        onRemove={(picked) => {
          const kept = ids.slice(0, shown).filter((_, k) => !picked.includes(k));
          setAdded(kept.length);
          setLines(kept);
        }}
      />
      <TextEditor
        key={`${i}/${at}`}
        c={h.c}
        id={ids[at]}
        here={here(ids[at])}
        onPick={(to) => setLines(ids.map((b, k) => (k === at ? to : b)))}
      />
    </>
  );
}
