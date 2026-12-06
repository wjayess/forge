// What the move / turn / place tool is doing, while it is: what's in hand, and its keys. It
// only says; the world keeps every click (the tool follows the cursor).

import { useTopic } from "../bridge";

type Tool = { readout: string; keys: string } | null;

export function ToolHint() {
  const t = useTopic<Tool>("tool");
  if (!t) return null;
  return (
    <div className="tool-hint">
      <span className="strong">{t.readout}</span>
      <span className="weak">{t.keys}</span>
    </div>
  );
}
