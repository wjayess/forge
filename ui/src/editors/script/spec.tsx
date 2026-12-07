// The Scripts editor as data (editor/spec.ts says what each part means): a script's steps, in
// the same box the other editors show beside what runs one (lists/scripts/steps.tsx), and who
// runs it, each with ✏ where an editor opens it.

import { fromWire, rowsMut } from "../../data/record";
import { EditorWindow, openRecord } from "../../editor/links";
import type { EditorSpec, Loaded } from "../../editor/spec";
import { EditMark } from "../../kit/basics";
import { StepsBox } from "../../lists/scripts/steps";
import { stepsBlocker } from "../../lists/scripts/shared";
import { C, Extra, Names, ownId } from "./shared";
import { NewScript } from "./wizard";

/** The editor a user of a script opens in, by what forge calls it. */
const OPENS: Record<string, EditorWindow> = { creature: "creatures", quest: "quests", object: "gameobjects" };

function Steps(p: { c: C; n: Names }) {
  const { c } = p;
  const table = c.loaded.table;
  const id = ownId(c.loaded.id);
  return (
    <StepsBox
      c={c}
      table={table}
      s={{ table, id, edit: c.rec, elsewhere: new Map(c.loaded.elsewhere), nextBroadcast: c.loaded.next_broadcast }}
      reading={false}
      title="Steps"
      help={p.n.help(table)}
      edit={async (fn) => {
        c.change((d) => fn(d, id));
        return true;
      }}
      onRemoveAll={() => c.change((d) => void rowsMut(d, table).splice(0))}
    />
  );
}

function RunBy({ c }: { c: C }) {
  if (c.loaded.users.length === 0) return <span className="weak">Nothing runs it.</span>;
  return (
    <div className="col">
      {c.loaded.users.map(([kind, id, line], i) => (
        <span className="row" key={i}>
          <span>{line}</span>
          {OPENS[kind] && <EditMark hover={`Open it in the ${kind} editor`} onClick={() => openRecord(c, OPENS[kind], id)} />}
        </span>
      ))}
    </div>
  );
}

export function spec(n: Names): Omit<EditorSpec<Extra>, "key"> {
  return {
    title: "Script editor",
    noun: "script",
    plural: "scripts",
    canDelete: true,
    wizard: (p) => <NewScript {...p} />,
    newHover: "Make a generic script: one other scripts can start",

    parse: (raw): Loaded<Extra> => ({ ...raw, record: fromWire(raw.record) }),
    shownId: (key) => String(ownId(key)),
    name: (c) => n.titleOf(c.loaded.table),
    summary: (c) => {
      const [first] = c.loaded.users;
      const more = c.loaded.users.length - 1;
      return [{ text: first ? `Run by ${first[2]}${more > 0 ? ` and ${more} more` : ""}` : "Nothing runs it", tab: "Steps" }];
    },
    blocker: (c) => stepsBlocker(c.loaded.table, ownId(c.loaded.id), c.rec),
    label: (c) => `Edit ${n.titleOf(c.loaded.table).toLowerCase()} ${ownId(c.loaded.id)}`,

    tabs: [
      {
        name: "Steps",
        sections: [
          { title: "Script", before: (c) => <Steps c={c} n={n} />, find: ["Steps"] },
          {
            title: "Run by",
            help: "What runs this script: AI events, quests, gossip, spell lists, objects, waypoints, spells, area triggers, other scripts. ✏ opens it in its editor.",
            before: (c) => <RunBy c={c} />,
            find: ["Run by"],
          },
        ],
      },
    ],
  };
}
