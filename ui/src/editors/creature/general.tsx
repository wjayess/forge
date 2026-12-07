// The creature editor's General tab: its own piece, the Displays box.

import { float, int, setFloat, setInt } from "../../data/record";
import { Slots, SlotsBox } from "../../editor/slots";
import { IdBox, NumberBox } from "../../kit/boxes";
import { C, displayFrom, rowCtx, State, trimNum } from "./shared";

const DISPLAYS: Slots = {
  title: "Displays",
  help: "The models it can look like. Each spawn picks one when it appears, by their chances. At most 4.",
  n: 4,
  cols: ["display_id", "display_probability", "display_scale"],
  used: 2,
  full: "A creature has at most 4 displays",
  columns: [
    { heading: "Display", help: "A model with its skin (a CreatureDisplayInfo.dbc id). The name after it is the model file and the first creature using it.", fill: true },
    { heading: "Chance", help: "How likely this one is, against the others' chances (100 and 100 = half each)." },
    { heading: "Size", help: "Its scale (1 = normal, 2 = twice as big). 0 = the size the model has in the client's data, shown after it." },
  ],
};

export function Displays({ c, st }: { c: C; st: State }) {
  const rc = rowCtx(c);
  if (!rc) return null;
  const r = rc.row;
  const anyUsed = [1, 2, 3, 4].some((k) => int(r, `display_id${k}`) !== 0 || int(r, `display_probability${k}`) !== 0);
  return (
    <SlotsBox
      s={DISPLAYS}
      c={rc}
      fill={(x, k) => setInt(x, `display_probability${k}`, anyUsed ? 1 : 100)}
      cells={(k) => {
        const id = int(r, `display_id${k}`);
        const scale = float(r, `display_scale${k}`);
        return [
          <span className="row nowrap" key="d">
            <IdBox value={id} lookup={st.displays.lookup} openWith={displayFrom(c, `display_id${k}`)} onChange={(v) => rc.setRow((x) => setInt(x, `display_id${k}`, v))} />
          </span>,
          <NumberBox key="p" width={70} value={int(r, `display_probability${k}`)} min={0} max={65535} onChange={(v) => rc.setRow((x) => setInt(x, `display_probability${k}`, v))} />,
          <span className="row nowrap" key="s">
            <NumberBox decimal width={70} value={scale} min={0} max={100} onChange={(v) => rc.setRow((x) => setFloat(x, `display_scale${k}`, v))} />
            {scale === 0 && <span className="weak">{`model's own (×${trimNum(st.displays.scales.get(id) ?? 1)})`}</span>}
          </span>,
        ];
      }}
    />
  );
}
