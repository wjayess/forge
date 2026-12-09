// Quests (the bar): a quest (its quest_template patch rows, who starts and ends it, the area
// triggers it asks for, the game events it belongs to, its translations), with the items that
// start it edited beside it. forge's side is src/web/quest.rs.
//
// This file is the window itself; the rest of the folder is what it is made of:
// shared.tsx (what forge sends, what the numbers mean, names, the boxes every tab uses), a
// file per tab's own pieces (general, startEnd, requirements, objectives, rewards, more),
// spec.tsx (the tabs, sections and fields, as data) and wizard.tsx (✚ New quest).

import { useMemo } from "react";
import { useCreatureNames, useDbcNames, useItemNames, useWorldNames } from "../../data/names";
import { defineEditor } from "../../editor/define";
import { Catalog, Extra, names, Names, State } from "./shared";
import { spec } from "./spec";

export const QuestEditor = defineEditor<Extra, Catalog, Names, State>({
  window: "quests",
  key: "quest",
  names,
  items: (n) => n.list,
  useState() {
    const dbc = useDbcNames();
    const creatures = useCreatureNames();
    const items = useItemNames();
    const world = useWorldNames();
    return useMemo(() => ({ dbc, world, creatures, items }), [dbc, world, creatures, items]);
  },
  spec,
});
