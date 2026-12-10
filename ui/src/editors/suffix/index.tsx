// Random suffixes (the bar, or ✏ beside a suffix in an item's Random suffix list): "of the
// Owl", the words an item's name ends with and the enchantments an item rolling it gets. A
// suffix is a row of the client's ItemRandomProperties.dbc, which the server reads too; which
// suffixes an item can roll is the item's own list, edited in the item editor
// (lists/suffixes.tsx). forge's side is src/web/suffix.rs.
//
// This file is the window itself; the rest of the folder is what it is made of: shared.tsx
// (what forge sends, the names, how the row holds its enchantments), parts.tsx (the
// enchantments box, the tooltip beside the fields, the items using it), spec.tsx (the tabs,
// sections and fields, as data) and wizard.tsx (✚ New random suffix).

import { useMemo } from "react";
import { useDbcNames } from "../../data/names";
import { defineEditor } from "../../editor/define";
import { Catalog, Extra, names, Names, State } from "./shared";
import { spec } from "./spec";

export const SuffixEditor = defineEditor<Extra, Catalog, Names, State>({
  window: "suffixes",
  key: "suffix",
  names,
  items: (n, st) => n.list(st.dbc.suffixes),
  useState() {
    const dbc = useDbcNames();
    return useMemo(() => ({ dbc }), [dbc]);
  },
  spec,
});
