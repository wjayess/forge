// The quest editor's Requirements tab: Who can take it.

import { int, setInt, text } from "../../data/record";
import { ConditionBox, conditionFrom } from "../../editor/condition";
import { Need, WhoBox } from "../../editor/who";
import { Choice, options } from "../../kit/boxes";
import { All, C, Id, Num, rowCtx, setRow } from "./shared";

export function WhoCanTake({ c, all }: { c: C; all: All }) {
  const rc = rowCtx(c);
  if (!rc) return null;
  const { n, st } = all;
  const r = rc.row;
  const prev = int(r, "PrevQuestId");
  const needs: Need[] = [
    {
      k: "skill",
      label: "Skill",
      cols: ["RequiredSkill", "RequiredSkillValue"],
      help: "A profession (or other skill) the player needs, and how high, to take it.",
      cell: () => (
        <>
          <Id c={c} col="RequiredSkill" lookup={st.dbc.skills} /> at <Num c={c} col="RequiredSkillValue" />
        </>
      ),
    },
    {
      k: "prev",
      label: "Previous quest",
      cols: ["PrevQuestId"],
      help: 'A quest the player needs first: "done" = turned in, "in progress" = in their log right now.',
      cell: () => (
        <>
          <Choice value={prev < 0 ? 1 : 0} options={options([[0, "done"], [1, "in progress"]])} onChange={(k) => (k === 1) !== prev < 0 && setRow(c, (x) => setInt(x, "PrevQuestId", -prev))} />
          <Id c={c} col="PrevQuestId" lookup={n.quests} />
        </>
      ),
    },
    {
      k: "minrep",
      label: "Min reputation",
      cols: ["RequiredMinRepFaction", "RequiredMinRepValue"],
      help: "The player needs at least this reputation with the faction to take it (raw points: 3000 = Friendly, 9000 = Honored, 21000 = Revered, 42000 = Exalted).",
      cell: () => (
        <>
          <Id c={c} col="RequiredMinRepFaction" lookup={st.dbc.factions} /> at least <Num c={c} col="RequiredMinRepValue" />
        </>
      ),
    },
    {
      k: "maxrep",
      label: "Max reputation",
      cols: ["RequiredMaxRepFaction", "RequiredMaxRepValue"],
      help: "The player must be below this reputation with the faction to take it (raw points, as Min reputation).",
      cell: () => (
        <>
          <Id c={c} col="RequiredMaxRepFaction" lookup={st.dbc.factions} /> below <Num c={c} col="RequiredMaxRepValue" />
        </>
      ),
    },
    {
      k: "breadcrumb",
      label: "Breadcrumb for",
      cols: ["BreadcrumbForQuestId"],
      help: "This quest only leads to that one: it can't be taken once that quest is taken or done.",
      cell: () => <Id c={c} col="BreadcrumbForQuestId" lookup={n.quests} />,
    },
    {
      k: "exclusive",
      label: "Exclusive group",
      cols: ["ExclusiveGroup"],
      help: "Quests sharing a positive number: only one of them can be done. Sharing a negative number: all of them must be done before the next quest opens.",
      cell: () => <Num c={c} col="ExclusiveGroup" />,
    },
    {
      k: "condition",
      label: "Condition",
      cols: ["RequiredCondition"],
      help: "A condition the player must meet to take it (✏ opens it in the Conditions editor).",
      cell: () => (
        <ConditionBox
          value={int(r, "RequiredCondition")}
          from={conditionFrom("quest_template", r, "RequiredCondition", text(r, "Title") || `quest ${c.loaded.id}`)}
          onChange={(v) => setRow(c, (x) => setInt(x, "RequiredCondition", v))}
        />
      ),
    },
  ];
  return (
    <WhoBox
      c={rc}
      title="Who can take it"
      help="What a player needs to be offered the quest. Each row is one need. A kind with no row isn't needed: no Class rows = every class can take it, no Race rows = every race, no Skill row = no skill needed, and so on. Level limits are on the General tab. + adds a need; - removes the picked ones."
      empty="Everyone"
      verb="take it"
      classCol="RequiredClasses"
      raceCol="RequiredRaces"
      none={0}
      columns={[
        { heading: "Need", help: "The kind of need: class and race rows each allow one more class or race." },
        { heading: "Is", help: "What the player needs.", fill: true },
      ]}
      needs={needs}
    />
  );
}
