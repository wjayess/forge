// The creature editor's model preview: which of its displays the view shows.

import { int } from "../../data/record";
import { Preview } from "../../kit/modelview";
import { C, row } from "./shared";

export const PREVIEW_HELP =
  "How it looks in game: the display picked with ⏴ ⏵ (one of its Displays, below; each spawn shows one by their chances). Drag to turn it, right-drag to move the view, the wheel zooms. Its weapons and size aren't drawn here.";

/** The displays it can show (slots 1–4 with a display), and which the preview shows. */
export function looks(c: C): { ids: number[]; at: number } {
  const r = row(c);
  const ids = r ? [1, 2, 3, 4].map((k) => int(r, `display_id${k}`)).filter((d) => d > 0) : [];
  const want = (c.side.look as number | undefined) ?? 0;
  return { ids, at: Math.min(Math.max(0, want), Math.max(0, ids.length - 1)) };
}

export function CreaturePreview({ c }: { c: C }) {
  const { ids, at } = looks(c);
  const turn = (by: number) => c.setSide("look", () => (at + by + ids.length) % ids.length);
  const under =
    ids.length > 1 ? (
      <div className="row">
        <button className="small" title="The display before" onClick={() => turn(-1)}>
          ⏴
        </button>
        <span className="weak">{`Display ${at + 1} of ${ids.length}`}</span>
        <button className="small" title="The next display" onClick={() => turn(1)}>
          ⏵
        </button>
      </div>
    ) : undefined;
  return <Preview help={PREVIEW_HELP} size={260} under={under} />;
}
