// Conditions (Windows › Editors › Conditions, or ✏ beside any condition id): the checks loot,
// vendors, gossip, AI events, script steps, quests and area triggers name by id (the
// `conditions` table), each said in words, and everything that names each. forge's side is
// src/web/condition.rs.
//
// This file is the window itself; shared.tsx is what forge sends and what the window
// remembers, check.tsx a check's fields, spec.tsx the tabs, wizard.tsx ✚ New condition.

import { defineEditor } from "../../editor/define";
import type { ConditionFrom } from "../../editor/condition";
import { Catalog, Extra, items, names, Names, State, useConditionState } from "./shared";
import { spec } from "./spec";

export const ConditionEditor = defineEditor<Extra, Catalog, Names, State, { from?: ConditionFrom }>({
  window: "conditions",
  key: "condition",
  names,
  items,
  useState: useConditionState,
  spec: (_n, st) => spec(st),
});
