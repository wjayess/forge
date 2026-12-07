// Factions (the bar, or ✏ beside any faction or faction template): a faction (its faction
// rows, the newest build at or below 1.12.1's being the one edited), its translations
// (locales_faction) and its templates (faction_template: what a creature or object names, and
// how it reacts). Save writes the server's rows and the client's Faction.dbc and
// FactionTemplate.dbc together. forge's side is src/web/faction.rs.
//
// This file is the window itself; the rest of the folder is what it is made of:
// shared.tsx (what forge sends, the names, the rows edited, what the numbers mean), a file per
// tab's own pieces (reputation, templates), spec.tsx (the tabs, sections and fields, as data)
// and wizard.tsx (✚ New faction).

import { useMemo } from "react";
import { useFactionNames } from "../../data/names";
import { defineEditor } from "../../editor/define";
import { Catalog, Extra, names, Names, State } from "./shared";
import { spec } from "./spec";

export const FactionEditor = defineEditor<Extra, Catalog, Names, State>({
  window: "factions",
  key: "faction",
  names,
  items: (n) => n.items,
  useState() {
    const reactions = useFactionNames();
    return useMemo(() => ({ reactions }), [reactions]);
  },
  spec,
});
