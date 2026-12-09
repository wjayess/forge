// Creatures (the bar): a creature (its creature_template patch rows, its translated name and
// subname, its reputation on kill), with every list it has edited in place (drops, weapons,
// spell list, what it sells and teaches, gossip menu, AI events), and the quests it starts and
// ends (read only). forge's side is src/web/creature.rs.
//
// This file is the window itself; the rest of the folder is what it is made of:
// shared.tsx (what forge sends, what the numbers mean, names, the boxes every tab uses), a
// file per tab's own pieces (general, drops, interactions), preview.tsx (which display the
// model view shows), combat.tsx (its stats' rows: base × multiplier = what it has in game,
// with Blizzard's usual), spec.tsx (the tabs, sections and fields, as data) and wizard.tsx
// (✚ New creature).

import { useMemo } from "react";
import { useCreatureStats } from "../../data/creatureStats";
import { useCreatureDisplayNames, useDbcNames, useFactionNames, useItemNames, useListNames, useQuestNames } from "../../data/names";
import { defineEditor } from "../../editor/define";
import { Catalog, Extra, names, Names, State } from "./shared";
import { spec } from "./spec";

export const CreatureEditor = defineEditor<Extra, Catalog, Names, State>({
  window: "creatures",
  key: "creature",
  names,
  items: (n) => n.list,
  useState() {
    const dbc = useDbcNames();
    const quests = useQuestNames();
    const items = useItemNames();
    const factions = useFactionNames();
    const displays = useCreatureDisplayNames();
    const listNames = useListNames();
    const stats = useCreatureStats();
    return useMemo(() => ({ dbc, quests, items, factions, displays, listNames, stats }), [dbc, quests, items, factions, displays, listNames, stats]);
  },
  spec,
});
