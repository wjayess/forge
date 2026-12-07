// The faction editor's Reputation tab: its own piece, the Starting standing box. A faction in
// the reputation list starts each new character at a standing set by race and class: up to 4
// lines, each naming races and classes, the points they start with and how it shows in their
// list. A character no line names starts at 0 (Neutral), the faction hidden until met.

import { int, setInt } from "../../data/record";
import { ALLIANCE, CLASS_BITS, HORDE, RACE_BITS } from "../../data/classes";
import { Slots, SlotsBox } from "../../editor/slots";
import type { RowCtx } from "../../editor/spec";
import { NumberBox, Tags } from "../../kit/boxes";
import { Extra, rankText, REP_FLAGS } from "./shared";

const STARTS: Slots = {
  title: "Starting standing",
  help: "Who starts with what standing with it: a line per group of races and classes (the first line that fits a new character is theirs, so a line for everyone goes last). Anyone no line fits starts at 0 (Neutral), with the faction hidden until they meet it. Only read while it has a place in the reputation list (General).",
  n: 4,
  cols: ["base_rep_race_mask", "base_rep_class_mask", "base_rep_value", "reputation_flags"],
  used: 4,
  full: "A faction has at most 4 starting standings",
  columns: [
    { heading: "Races", help: "The races this line is for. None = every race.", fill: true },
    { heading: "Classes", help: "The classes this line is for. None = every class." },
    { heading: "Starts at", help: "The standing in points: 0 = Neutral, 3000 Friendly, 9000 Honored, 21000 Revered, 42000 Exalted; −3000 Unfriendly, −6000 Hostile, −42000 Hated. Its rank shows after it." },
    { heading: "Shows as", help: "How it starts in their reputation list: Shown (listed from the start), At war (they may attack its members), Hidden (never listed), Always hidden, Never at war (the At war box is locked off), Inactive (in the Inactive group)." },
  ],
};

export function StartsBox({ rc }: { rc: RowCtx<Extra> }) {
  const r = rc.row;
  const set = (col: string, v: number) => rc.setRow((x) => setInt(x, col, v));
  return (
    <SlotsBox
      s={STARTS}
      c={rc}
      fill={(x, k) => setInt(x, `base_rep_race_mask${k}`, ALLIANCE | HORDE)}
      cells={(k) => [
        <Tags key="r" value={int(r, `base_rep_race_mask${k}`)} bits={RACE_BITS} presets={[["Alliance", ALLIANCE], ["Horde", HORDE]]} onChange={(v) => set(`base_rep_race_mask${k}`, v)} />,
        <Tags key="c" value={int(r, `base_rep_class_mask${k}`)} bits={CLASS_BITS} onChange={(v) => set(`base_rep_class_mask${k}`, v)} />,
        <span className="row nowrap" key="v">
          <NumberBox width={80} value={int(r, `base_rep_value${k}`)} min={-42000} max={42999} onChange={(v) => set(`base_rep_value${k}`, v)} />
          <span className="weak">{rankText(int(r, `base_rep_value${k}`))}</span>
        </span>,
        <Tags key="f" value={int(r, `reputation_flags${k}`)} bits={REP_FLAGS} onChange={(v) => set(`reputation_flags${k}`, v)} />,
      ]}
    />
  );
}
