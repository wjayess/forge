// defineEditor: a whole editor from one description. It gives forge a window that lists a
// kind of record, edits one, and saves it; the description says only what is particular to
// the kind.
//
//   export const ItemEditor = defineEditor({
//     window: "items",                 openWindow("items", { id: 25 }) opens it
//     key: "item",                     forge's name for the kind: item.load, item.save, item.catalog
//     names: (catalog) => …,           lookups made from forge's catalog (names for ids, the list)
//     items: (n) => n.items,           the list on the left
//     spec: (n, state) => ({           everything else: see editor/spec.ts
//       title: "Item editor", noun: "item", plural: "items",
//       tabs: [{ name: "General", sections: [{ title: "General", table: "item_template", fields: [
//         { kind: "text", col: "name", label: "Name", help: "What players see." },
//       ] }] }],
//       parse, name, summary, blocker, label,
//     }),
//   });
//
// in a folder of its own (editors/item/: index.tsx is this call, the rest what it is made of),
// and one line in app/windows.ts (`import "../editors/item"`). On forge's side the kind is an
// `impl RecordKind` (src/db/kinds/: its rows) and an `impl Kind` (src/web/: its JSON).
//
// Everything a window does that isn't about the kind comes with it: the searchable list, the
// header with Save / Revert / ✚ New, tabs with "Find a field", ? on every field, Other,
// Advanced, the unsaved-changes question, Ctrl/⌘+Z, the loading cover, the live preview,
// Esc and Tab, copy and paste. A fix made to any of those is made for every editor.

import { ComponentType, useMemo } from "react";
import { useTopic } from "../bridge";
import type { ListItem } from "../kit/recordlist";
import { defineWindow } from "../kit/windows";
import { RecordEditor } from "./RecordEditor";
import type { EditorSpec } from "./spec";

/** What every editor window is opened with: `openWindow(name, { id })` shows that record;
 *  `{ create: true }` opens on its ✚ New wizard (an id box's "✚ New …"). */
export type EditorProps = { close: () => void; id?: number; fresh?: boolean; create?: boolean };

export type EditorDef<X, Catalog, Names, State = undefined, Props extends object = {}> = {
  /** The window's name, for `openWindow`. */
  window: string;
  /** forge's name for the kind (`<key>.load`, `<key>.save`, topic `<key>.catalog`). */
  key: string;
  /** Lookups made from forge's catalog; called again when a new catalog arrives
   *  (`undefined` until the first one has). */
  names(catalog: Catalog | undefined): Names;
  /** The list on the left (`state`: the window's own, for a list worded from more than the
   *  catalog: a condition says what it checks with every name forge has). */
  items(names: Names, state: State): ListItem[];
  /** What the window remembers while it's open, for the spec's functions (an answer to a
   *  question asked before saving, who opened it…). A hook: return the same object until
   *  something in it changes (`useMemo`). */
  useState?(props: Props & EditorProps): State;
  /** The editor itself: tabs, sections, fields and its few functions (editor/spec.ts). */
  spec(names: Names, state: State): Omit<EditorSpec<X>, "key">;
};

/** Make the editor and register its window. Returns the window's component. */
export function defineEditor<X, Catalog, Names, State = undefined, Props extends object = {}>(
  def: EditorDef<X, Catalog, Names, State, Props>,
): ComponentType<Props & EditorProps> {
  function Editor(props: Props & EditorProps) {
    const catalog = useTopic<Catalog>(`${def.key}.catalog`);
    const names = useMemo(() => def.names(catalog), [catalog]);
    const state = def.useState ? def.useState(props) : (undefined as State);
    const spec = useMemo(() => ({ ...def.spec(names, state), key: def.key }), [names, state]);
    const items = useMemo(() => def.items(names, state), [names, state]);
    return <RecordEditor spec={spec} window={def.window} items={items} open={props.id} fresh={props.fresh} create={props.create} close={props.close} />;
  }
  Editor.displayName = `${def.key} editor`;
  defineWindow<Props & { id?: number; fresh?: boolean; create?: boolean }>(def.window, Editor);
  return Editor;
}
