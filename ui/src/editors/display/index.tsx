// Displays (the bar): a creature display (its CreatureDisplayInfo.dbc row), its humanoid
// look (CreatureDisplayInfoExtra.dbc) and what the server knows of it
// (creature_display_info_addon), with a live preview. forge's side is src/web/display.rs.
//
// This file is the window itself; the rest of the folder is what it is made of:
// shared.tsx (what forge sends, the names, the rules), spec.tsx (the tabs, sections and
// fields, as data) and wizard.tsx (✚ New display).

import { useMemo, useRef, useState } from "react";
import { useDbcNames } from "../../data/names";
import { defineEditor } from "../../editor/define";
import { Catalog, Extra, From, names, Names } from "./shared";
import { spec } from "./spec";

type State = Parameters<typeof spec>[1];

export const DisplayEditor = defineEditor<Extra, Catalog, Names, State, { from?: From }>({
  window: "displays",
  key: "display",
  names,
  items: (n) => n.items,
  useState(props) {
    const [lookChoice, setLookChoice] = useState<boolean | null>(null);
    // The creature whose ✏ opened it, kept while its display (or the copy made for it) is open.
    const from = useRef<{ from: From; id: number | null } | null>(props.from ? { from: props.from, id: props.id ?? null } : null);
    const lastSave = useRef("");
    const bloods = useDbcNames().bloods;
    return useMemo(
      () => ({
        bloods,
        lookChoice,
        setLookChoice,
        from: () => from.current?.from ?? null,
        saved: (how: string) => {
          lastSave.current = how;
        },
        loadedId: (id: number) => {
          const f = from.current;
          if (!f) return;
          if (lastSave.current === "just_for") f.id = id;
          else if (f.id !== null && f.id !== id) from.current = null;
          lastSave.current = "";
        },
      }),
      [lookChoice, bloods],
    );
  },
  spec,
});
