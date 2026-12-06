// The line along the bottom: the database, the sandbox and the servers at the left; this
// map's spawns, how much of the world is loaded, the camera's speed and the frame rate at the
// right. forge works the pieces out (topic "status": each `[text, tone, hover]`).

import { useTopic } from "../bridge";
import { Surface } from "../kit/basics";

type Piece = [text: string, tone: string, hover: string];
type Status = { left: Piece[]; right: Piece[] };

/** A tone's colour class ("warn" is amber: something is under way). */
export const toneClass = (tone: string) => ({ ok: "ok", warn: "amber", amber: "amber", bad: "red", weak: "weak" })[tone] ?? "";

function Pieces({ list }: { list: Piece[] }) {
  return (
    <>
      {list
        .filter(([text]) => text !== "")
        .map(([text, tone, hover], i) => (
          <span key={i} className={"status-piece " + toneClass(tone)} title={hover || undefined}>
            {text}
          </span>
        ))}
    </>
  );
}

export function StatusBar() {
  const s = useTopic<Status>("status");
  return (
    <Surface className="status" fill="bar-fill" hit>
      <Pieces list={s?.left ?? []} />
      <span className="grow" />
      <Pieces list={s?.right ?? []} />
    </Surface>
  );
}
