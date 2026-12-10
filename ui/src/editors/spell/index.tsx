// Spells (the bar, or ✏ beside any spell): what is cast, by players, creatures, items and
// enchantments. A spell is a row of the server's spell_template and a row of the client's
// Spell.dbc; the server's is the one edited, and Save writes what changed to both. forge's
// side is src/web/spell.rs.
//
// This file is the window itself; the rest of the folder is what it is made of: shared.tsx
// (what forge sends, the spell's row, an effect's amount), kinds.ts and serverNames.ts (what
// each kind of effect and aura is called and which values it has), effects.tsx (the effects
// box), tooltip.tsx (the spell's tooltip as the game writes it), spec.tsx (the tabs,
// sections and fields, as data) and wizard.tsx (✚ New spell).

import { useMemo } from "react";
import { useCreatureNames, useDbcNames, useItemNames, useObjectNames } from "../../data/names";
import { defineEditor } from "../../editor/define";
import { Catalog, Extra, names, Names, State } from "./shared";
import { spec } from "./spec";

export const SpellEditor = defineEditor<Extra, Catalog, Names, State>({
  window: "spells",
  key: "spell",
  names,
  items: (n) => n.list,
  useState() {
    const dbc = useDbcNames();
    const items = useItemNames();
    const creatures = useCreatureNames();
    const objects = useObjectNames();
    return useMemo(() => ({ dbc, items, creatures, objects }), [dbc, items, creatures, objects]);
  },
  spec,
});
