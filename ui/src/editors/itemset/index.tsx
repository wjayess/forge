// Item sets (the bar, or ✏ beside any item's Set): a set's name, its pieces (the items, in
// the tooltip's order), its bonuses (a spell at a piece count) and the skill they need. A
// set is kept in two places, saved together: its row of the client's ItemSet.dbc (which the
// server reads too) and each piece's own Set, which is what the server counts. forge's side
// is src/web/item_set.rs.
//
// This file is the window itself; the rest of the folder is what it is made of: shared.tsx
// (what forge sends, the names, how the row holds pieces and bonuses), pieces.tsx (the two
// list boxes), aside.tsx (the tooltip block and the set worn on a body), spec.tsx (the tabs,
// sections and fields, as data) and wizard.tsx (✚ New item set).

import { useMemo } from "react";
import { useDbcNames } from "../../data/names";
import { defineEditor } from "../../editor/define";
import { Catalog, Extra, names, Names, State } from "./shared";
import { spec } from "./spec";

/** `piece`: the item to start a new set with (an item's Set field: "✚ New item set…"). */
export const ItemSetEditor = defineEditor<Extra, Catalog, Names, State, { piece?: number }>({
  window: "itemsets",
  key: "itemset",
  names,
  items: (n) => n.list,
  useState(props) {
    const dbc = useDbcNames();
    return useMemo(() => ({ dbc, piece: props.piece ?? 0 }), [dbc, props.piece]);
  },
  spec,
});
