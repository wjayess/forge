// What every part of the Conditions editor uses: what forge sends (every condition and its
// types: data/conditions.ts; with one condition, what names it), the row it edits, and what
// the window remembers (the field whose ✏ opened it).

import { useMemo, useRef } from "react";
import { Check, CHECK_COLUMNS, CondCatalog, useConditions } from "../../data/conditions";
import { int, Row } from "../../data/record";
import type { ConditionFrom } from "../../editor/condition";
import { mainRow } from "../../editor/fields";
import type { Ctx } from "../../editor/spec";
import { ListItem } from "../../kit/recordlist";

export const CONDITIONS = "conditions";

export type Catalog = CondCatalog;

export type Extra = {
  /** What names it: [what ("creature", "quest", "script", "condition", "note"…), id, a line naming it]. */
  users: [string, number, string][];
};
export type C = Ctx<Extra>;

export const { row, setRow, rowCtx } = mainRow<Extra>(CONDITIONS);

/** A row's check: type, values and flags. */
export const checkOf = (r: Row): Check => CHECK_COLUMNS.map((c) => int(r, c)) as Check;

/** The catalog itself: the list is worded with names the window's state has (`items`). */
export const names = (cat: Catalog | undefined) => ({ cat });
export type Names = ReturnType<typeof names>;

/** The list: every condition by id and what it checks. */
export const items = (_n: Names, st: State): ListItem[] => (st.conds?.said ?? []).map(([id, text]) => ({ id, text, lc: text.toLowerCase() }));

/** What the window remembers: every condition, and the field whose ✏ opened it, kept while
 *  that condition (or the copy or other condition saved for the field) is open. */
export function useConditionState(props: { from?: ConditionFrom; id?: number }) {
  const conds = useConditions();
  const from = useRef<{ from: ConditionFrom; id: number | null } | null>(props.from ? { from: props.from, id: props.id ?? null } : null);
  // The window was opened again, from another field.
  if (props.from && from.current?.from !== props.from) from.current = { from: props.from, id: props.id ?? null };
  const moved = useRef(false);
  return useMemo(
    () => ({
      conds,
      from: () => from.current?.from ?? null,
      /** A save moved the field to another condition (a copy, or one checking the same). */
      movedField: () => {
        moved.current = true;
      },
      /** A condition was opened: the field stays with it only when a save moved it there. */
      loadedId: (id: number) => {
        const f = from.current;
        if (!f) return;
        if (moved.current || f.id === null) f.id = id;
        else if (f.id !== id) from.current = null;
        moved.current = false;
      },
    }),
    [conds],
  );
}
export type State = ReturnType<typeof useConditionState>;
