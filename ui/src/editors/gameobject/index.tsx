// Gameobjects (the bar): a gameobject (its gameobject_template patch rows and its translated
// name), with its loot table, gossip menu and lock edited in place, and the quests it starts
// and ends (read only). What data0 … data23 mean depends on its type: forge sends every
// type's settings (src/records/gameobjects/types.rs), and Interactions draws the type's from
// that data. forge's side is src/web/gameobject.rs.
//
// This file is the window itself; the rest of the folder is what it is made of:
// shared.tsx (what forge sends, the names, the rules), a file per tab's own pieces
// (interactions, loot, quests), spec.tsx (the tabs, sections and fields, as data) and
// wizard.tsx (✚ New gameobject).

import { useMemo } from "react";
import { useCreatureNames, useDbcNames, useFactionNames, useGoDisplayNames, useItemNames, useListNames, useLockNames, useQuestNames } from "../../data/names";
import { defineEditor } from "../../editor/define";
import { Catalog, Extra, names, Names, State } from "./shared";
import { spec } from "./spec";

export const GameobjectEditor = defineEditor<Extra, Catalog, Names, State>({
  window: "gameobjects",
  key: "gameobject",
  names,
  items: (n) => n.list,
  useState() {
    const dbc = useDbcNames();
    const quests = useQuestNames();
    const creatures = useCreatureNames();
    const items = useItemNames();
    const locks = useLockNames();
    const factions = useFactionNames();
    const displays = useGoDisplayNames();
    const listNames = useListNames();
    return useMemo(
      () => ({ dbc, quests, creatures, items, locks, factions, displays, listNames }),
      [dbc, quests, creatures, items, locks, factions, displays, listNames],
    );
  },
  spec,
});
