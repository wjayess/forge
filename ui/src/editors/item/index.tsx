// Items (the bar): an item (its item_template patch rows and its translations), with what
// opening and disenchanting it give and its lock edited in place, and where it comes from
// (read only). forge's side is src/web/item.rs.
//
// This file is the window itself; the rest of the folder is what it is made of:
// shared.tsx (what forge sends, the names, the rules), a file per tab's own pieces (general,
// stats, contents), spec.tsx (the tabs, sections and fields, as data) and wizard.tsx
// (✚ New item).

import { useMemo } from "react";
import { useDbcNames, useLockNames, useListNames, useQuestNames, useWorldNames } from "../../data/names";
import { defineEditor } from "../../editor/define";
import { Catalog, Extra, names, Names, State } from "./shared";
import { spec } from "./spec";

export const ItemEditor = defineEditor<Extra, Catalog, Names, State>({
  window: "items",
  key: "item",
  names,
  items: (n) => n.list,
  useState() {
    const dbc = useDbcNames();
    const quests = useQuestNames();
    const locks = useLockNames();
    const listNames = useListNames();
    const world = useWorldNames();
    return useMemo(() => ({ dbc, world, quests, locks, listNames }), [dbc, world, quests, locks, listNames]);
  },
  spec,
});
