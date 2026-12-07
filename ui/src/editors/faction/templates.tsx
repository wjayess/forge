// The faction editor's Templates tab: its own pieces. A creature or object names a template of
// a faction (creature_template.faction), not the faction itself; each template says how its
// creatures react: the groups it is in, is friendly and hostile to, and up to 4 enemy and 4
// friend factions. The tab shows one template at a time, picked at its top.

import { int, newRow, rows, rowsMut, setInt } from "../../data/record";
import { rowCtx } from "../../editor/fields";
import { Slots, SlotsBox, usedSlots } from "../../editor/slots";
import type { RowCtx } from "../../editor/spec";
import { Choice, IdBox } from "../../kit/boxes";
import { BUILD, C, Extra, Names, rowAt, shownTemplate, State, TEMPLATES, templateLines } from "./shared";

/** "#11 · 230 creatures, 4 objects · Friendly" (a new one: "New template"). */
function lineText(t: { id: number; creatures: number; objects: number }, st: State): string {
  if (t.id === 0) return "New template (its id is given on Save)";
  const used = [t.creatures && `${t.creatures} creature${t.creatures === 1 ? "" : "s"}`, t.objects && `${t.objects} object${t.objects === 1 ? "" : "s"}`].filter((x) => x).join(", ");
  const shows = st.reactions.reaction.get(t.id)?.[0];
  return [`#${t.id}`, used || "used by nothing", shows].filter((x) => x).join(" · ");
}

/** The template shown, its picker, + Add template (a copy of the one shown) and 🗑 for a new
 *  one (a saved one stays: spells, scripts and the client's races name templates too). */
export function TemplatePicker({ c, st }: { c: C; st: State }) {
  const lines = templateLines(c);
  const shown = shownTemplate(c);
  // Another template shown: the slots just added (none picked yet) were the last one's.
  const show = (at: number | undefined) => {
    c.setSide("template", () => at);
    c.setSide("shown", (o: string[] | undefined) => (o ?? []).filter((x) => ![ENEMIES.title, FRIENDS.title].includes(x.split("/")[0])));
  };
  const add = () => {
    const at = rows(c.rec, TEMPLATES).length;
    c.change((d) => {
      const from = shown ? rows(d, TEMPLATES)[shown.at] : null;
      const row = from ? structuredClone(from) : newRow(d, TEMPLATES, { faction_id: c.loaded.id });
      if (!row) return;
      setInt(row, "id", 0);
      setInt(row, "build", BUILD);
      rowsMut(d, TEMPLATES).push(row);
    });
    show(at);
  };
  const remove = () => {
    if (!shown || shown.id !== 0) return;
    c.change((d) => void rowsMut(d, TEMPLATES).splice(shown.at, 1));
    show(undefined);
  };
  return (
    <span className="row">
      {lines.length > 0 && <Choice value={shown?.at ?? 0} options={lines.map((t) => ({ value: t.at, label: lineText(t, st) }))} onChange={show} />}
      {shown?.id === 0 && (
        <button className="icon" title="Take this new template out again" onClick={remove}>
          🗑
        </button>
      )}
      <button className="small" title={shown ? "A new template, starting as a copy of the one shown" : "A template its creatures and objects can name"} onClick={add}>
        + Add template
      </button>
    </span>
  );
}

/** Enemies and Friends: 4 faction slots each. */
const sideSlots = (title: string, col: string, help: string, column: string): Slots => ({
  title,
  help,
  n: 4,
  cols: [col],
  used: 1,
  full: `A template has at most 4 ${title.toLowerCase()}`,
  columns: [{ heading: "Faction", help: column, fill: true }],
});

const ENEMIES = sideSlots(
  "Enemies",
  "enemy_faction",
  "Factions its creatures attack on sight, on top of the groups it's hostile to (e.g. a gnoll camp that fights the Defias). Whole factions, not templates: every template of an enemy is one.",
  "A faction its creatures are hostile to.",
);
const FRIENDS = sideSlots(
  "Friends",
  "friend_faction",
  "Factions its creatures never fight and help, on top of the groups it's friendly to. Whole factions, not templates. A template usually names its own faction here, so its creatures help each other.",
  "A faction its creatures are friendly to.",
);

/** The enemy or friend factions of the template shown. */
export function SideBox({ rc, n, enemies }: { rc: RowCtx<Extra>; n: Names; enemies: boolean }) {
  const s = enemies ? ENEMIES : FRIENDS;
  const col = s.cols[0];
  return (
    <SlotsBox
      s={s}
      c={rc}
      cells={(k) => [
        <span className="row nowrap" key="f">
          <IdBox value={int(rc.row, col + k)} lookup={n.factions} onChange={(v) => rc.setRow((r) => setInt(r, col + k, v))} />
        </span>,
      ]}
    />
  );
}

/** Save's blocker: an enemy or friend slot added with no faction picked. */
export function emptySide(c: C): string | null {
  const t = shownTemplate(c);
  const ref = t && rowAt(c.rec, TEMPLATES, t.at);
  if (!ref) return null;
  const rc = rowCtx(c, ref);
  for (const s of [ENEMIES, FRIENDS]) {
    if (usedSlots(s, rc).some((k) => int(ref.row, s.cols[0] + k) === 0)) return `${s.title === ENEMIES.title ? "An enemy" : "A friend"} has no faction picked (Templates)`;
  }
  return null;
}
