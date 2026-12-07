// From one editor to another's record: every ✏ beside something another editor owns.
//
//   openRecord(c, "items", 2589)                 ✏ on an item, in any editor
//   openRecord(c, "quests", 176, { fresh: true })   …on the quest's first tab, even if it
//                                                 was open on another before
//   <QuestLines lines={…} quests={st.quests} c={c} empty="No quest starts or ends it." />
//
// It goes through the open editor's unsaved-changes question (c.leaveTo), so nothing typed is
// lost by following a link.

import { Copy, EditMark } from "../kit/basics";
import { FieldRow } from "../kit/layout";
import { openWindow } from "../kit/windows";
import type { Lookup } from "../kit/boxes";

/** The editor windows a record can be opened in (their names in app/windows.ts). */
export type EditorWindow = "creatures" | "gameobjects" | "items" | "quests" | "displays";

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
