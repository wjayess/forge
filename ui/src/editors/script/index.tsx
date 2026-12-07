// Scripts (Windows › Editors › Scripts): every script of every *_scripts table, by table and
// note, with who runs it. A script is its steps (src/records/scripts/); the same step box is
// beside everything that runs one (an AI event's actions, a quest's start and end…:
// lists/scripts/), so this window is for finding one, the scripts that run others (generic
// scripts), and those nothing in forge opens yet. forge's side is src/web/script.rs.
//
// This file is the window itself; shared.tsx is what forge sends and a script's key,
// spec.tsx the tabs, wizard.tsx ✚ New script.

import { defineEditor } from "../../editor/define";
import { Catalog, Extra, names, Names } from "./shared";
import { spec } from "./spec";

export const ScriptEditor = defineEditor<Extra, Catalog, Names>({
  window: "scripts",
  key: "script",
  names,
  items: (n) => n.items,
  spec,
});
