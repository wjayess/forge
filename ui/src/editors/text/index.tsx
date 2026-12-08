// Texts (Windows › Editors › Texts, or ✏ beside any text id: a script's Say lines): the
// broadcast texts creatures say and gossip menus show (broadcast_text, translations in
// locales_broadcast_text), and everything that shows each. forge's side is src/web/text.rs.
//
// This file is the window itself; shared.tsx is what forge sends and what the numbers mean,
// spec.tsx the tabs, wizard.tsx ✚ New text.

import { defineEditor } from "../../editor/define";
import { Catalog, Extra, names, Names, State, useTextState } from "./shared";
import { spec } from "./spec";

export const TextEditor = defineEditor<Extra, Catalog, Names, State>({
  window: "texts",
  key: "text",
  names,
  items: (n) => n.items,
  useState: useTextState,
  spec: (_n, st) => spec(st),
});
