// Enchantments (the bar, or ✏ beside an enchantment in a random suffix): "+3 Intellect", what
// a random suffix or an enchanting spell puts on an item. An enchantment is a row of the
// client's SpellItemEnchantment.dbc, which the server reads too. forge's side is
// src/web/enchant.rs.
//
// This file is the window itself; the rest of the folder is what it is made of: shared.tsx
// (what forge sends, what an effect's numbers mean, an effect in words), parts.tsx (the
// effects box, what gives it), spec.tsx (the tabs, sections and fields, as data) and
// wizard.tsx (✚ New enchantment).

import { useMemo } from "react";
import { useDbcNames } from "../../data/names";
import { defineEditor } from "../../editor/define";
import { Catalog, Extra, names, Names, State } from "./shared";
import { spec } from "./spec";

export const EnchantEditor = defineEditor<Extra, Catalog, Names, State>({
  window: "enchants",
  key: "enchant",
  names,
  items: (n) => n.list,
  useState() {
    const dbc = useDbcNames();
    return useMemo(() => ({ dbc }), [dbc]);
  },
  spec,
});
