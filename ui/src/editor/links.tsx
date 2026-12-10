// From one editor to another's record: every ✏ beside something another editor owns.
//
//   openRecord(c, "items", 2589)                 ✏ on an item, in any editor
//   openRecord(c, "quests", 176, { fresh: true })   …on the quest's first tab, even if it
//                                                 was open on another before
//   <QuestLines lines={…} quests={st.quests} c={c} empty="No quest starts or ends it." />
//   <UserLines users={c.loaded.users} c={c} empty="Nothing runs it." />
//
// It goes through the open editor's unsaved-changes question (c.leaveTo), so nothing typed is
// lost by following a link.

import { Copy, EditMark } from "../kit/basics";
import { FieldRow } from "../kit/layout";
import { openWindow } from "../kit/windows";
import type { Lookup } from "../kit/boxes";

/** The editor windows a record can be opened in (their names in app/windows.ts). */
export type EditorWindow = "creatures" | "gameobjects" | "items" | "quests" | "displays" | "factions" | "scripts" | "conditions" | "itemsets" | "suffixes" | "enchants" | "spells";

/** Open record `id` in another editor, once this one may be left. `props` go to that editor
 *  with the id (`fresh`: start on its first tab; the display editor's `from`). */
export function openRecord(c: { leaveTo(then: () => void): void }, window: EditorWindow, id: number, props: object = {}) {
  c.leaveTo(() => void openWindow(window, { id, ...props }));
}

/** One line of a record's Quests section: what the quest is to it, and the quest. */
export type QuestLine = {
  /** "Starts", "Ends", "Kill objective". */
  label: string;
  /** The label's ?. */
  help: string;
  quest: number;
  /** ✏ opens the quest on its first tab (objective lines: that's where objectives are). */
  fresh?: boolean;
};

/** The quests a record has to do with, a line each: the quest's name, ✏ into the quest
 *  editor, its id with 📋. Read only here: the quest editor owns those rows. */
export function QuestLines(p: { lines: QuestLine[]; quests: Lookup; c: { leaveTo(then: () => void): void }; empty: string }) {
  if (p.lines.length === 0) return <div className="weak">{p.empty}</div>;
  return (
    <div className="grid">
      {p.lines.map(({ label, help, quest, fresh }) => {
        const name = p.quests.name(quest) ?? "(unknown quest)";
        return (
          <FieldRow key={`${label}${quest}`} name={label} help={help}>
            <span className="row">
              {name}
              <EditMark hover={`Open ${name} in the quest editor`} onClick={() => openRecord(p.c, "quests", quest, { fresh })} />
              <span className="mono weak">#{quest}</span>
              <Copy text={String(quest)} />
            </span>
          </FieldRow>
        );
      })}
    </div>
  );
}

/** The editor each kind of user forge names opens in ("script": a script's packed key). */
const USER_OPENS: Record<string, EditorWindow> = {
  creature: "creatures",
  quest: "quests",
  object: "gameobjects",
  item: "items",
  script: "scripts",
  condition: "conditions",
  "random suffix": "suffixes",
  enchantment: "enchants",
  spell: "spells",
};

/** What uses a record, a line each as forge words it ([kind, id, line]), with ✏ where an
 *  editor opens it (a kind it doesn't know is only named). */
export function UserLines(p: { users: [string, number, string][]; c: { leaveTo(then: () => void): void }; empty: string }) {
  if (p.users.length === 0) return <span className="weak">{p.empty}</span>;
  return (
    <div className="col">
      {p.users.map(([kind, id, line], i) => {
        const opens = USER_OPENS[kind];
        return (
          <span className="row" key={i}>
            <span>{line}</span>
            {opens && <EditMark hover={`Open it in the ${kind} editor`} onClick={() => openRecord(p.c, opens, id)} />}
          </span>
        );
      })}
    </div>
  );
}
