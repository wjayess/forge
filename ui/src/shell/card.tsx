// The selected spawn's card, top centre of the view: who it is, its ids, and ✏ into its
// template's editor, every line centred. Nothing on it edits (Jacob's rule: a card shows
// identity only), it has no ? marks (his choice: they crowd it) and no ✖: Esc or a click on
// nothing deselects.

import { useTopic } from "../bridge";
import { Copy, Cut, EditMark, Surface } from "../kit/basics";
import { openWindow } from "../kit/windows";

type Card = { kind: "creature" | "gameobject"; name: string; subname: string; line: string; entry: number; guid: number; color: string };

export function InfoCard() {
  const c = useTopic<Card | null>("card");
  if (!c) return null;
  const creature = c.kind === "creature";
  return (
    <Surface className="card" fill="window-fill" hit>
      <div className="row">
        <Cut className="card-name" style={{ color: c.color }}>
          {c.name}
        </Cut>
        <Copy text={c.name} />
        <EditMark
          hover={`Open it in the ${creature ? "creature" : "gameobject"} editor`}
          onClick={() => void openWindow(creature ? "creatures" : "gameobjects", { id: c.entry })}
        />
      </div>
      {c.subname && <Cut className="weak">{`<${c.subname}>`}</Cut>}
      <span>{c.line}</span>
      <div className="row">
        <span className="weak">Entry</span>
        <span className="mono">{c.entry}</span>
        <Copy text={String(c.entry)} />
      </div>
      <div className="row">
        <span className="weak">GUID</span>
        <span className="mono">{c.guid}</span>
        <Copy text={String(c.guid)} />
      </div>
    </Surface>
  );
}
