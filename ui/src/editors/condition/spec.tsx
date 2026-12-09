// The Conditions editor as data (editor/spec.ts says what each part means): what a condition
// checks (check.tsx draws it from its type), what names it, and how a save goes when others
// name it too (for all of them, or a copy just for the field it was opened from) or when
// another condition checks exactly the same (that field uses the other one).

import { fromWire, int, setInt } from "../../data/record";
import { UserLines } from "../../editor/links";
import type { EditorSpec, Loaded } from "../../editor/spec";
import { ask } from "../../kit/windows";
import { CheckFields, CheckHost } from "./check";
import { C, checkOf, CONDITIONS, Extra, row, rowCtx, State } from "./shared";
import { NewCondition } from "./wizard";

/** What the check is, in words ("" until the catalog has come). */
const said = (c: C, st: State) => {
  const r = row(c);
  return r && st.conds ? st.conds.say(checkOf(r)) : "";
};

/** Another condition checking exactly what this one now does. */
const same = (c: C, st: State) => {
  const r = row(c);
  return r && st.conds ? st.conds.sameAs(checkOf(r), c.loaded.id) : null;
};

/** It names itself among the conditions it combines. */
const namesItself = (c: C, st: State) => {
  const r = row(c);
  const t = r && st.conds?.type(int(r, "type"));
  return !!t && t.fields.some(([col, , kind]) => kind === "condition" && int(r!, col) === c.loaded.id);
};

/** The field it was opened from, as the save sends it. */
const fromArgs = (st: State) => {
  const f = st.from()!;
  return { table: f.table, row: f.row, column: f.column };
};

export function spec(st: State): Omit<EditorSpec<Extra>, "key"> {
  return {
    title: "Condition editor",
    noun: "condition",
    plural: "conditions",
    canDelete: true,
    wizard: (p) => <NewCondition {...p} st={st} />,
    newHover: "Make a condition: a check loot, gossip, AI events, scripts and quests can name",

    parse: (raw): Loaded<Extra> => ({ ...raw, record: fromWire(raw.record) }),
    name: (c) => said(c, st) || `Condition ${c.loaded.id}`,
    summary: (c) => {
      const t = st.conds?.type(int(row(c) ?? {}, "type"));
      const n = c.loaded.users.length;
      return [
        { text: t?.name ?? "Unknown check", tab: "General" },
        { text: n === 0 ? "Nothing names it" : n === 1 ? "Used in 1 place" : `Used in ${n} places`, tab: "Used by" },
      ];
    },
    blocker: (c) => {
      if (!row(c)) return null;
      if (namesItself(c, st)) return "It can't combine itself (General)";
      const other = same(c, st);
      // Opened from a field, Save offers to use the other one instead.
      return other !== null && !st.from() ? `Condition ${other} already checks exactly this` : null;
    },
    onLoaded: (l) => st.loadedId(l.id),
    beforeSave: async (c) => {
      const from = st.from();
      const other = same(c, st);
      if (other !== null && from) {
        const pick = await ask({
          title: "The same check already exists",
          body: (
            <div>
              Condition {other} already checks exactly this: {st.conds?.lookup.name(other)}. {from.name} can use it, and this condition stays as it is.
            </div>
          ),
          esc: "cancel",
          buttons: [
            { key: "use", label: "Use it", submit: true, hover: `${from.name} names condition ${other} instead of this one` },
            { key: "cancel", label: "Cancel" },
          ],
        });
        if (pick !== "use") return null;
        st.movedField();
        return { how: { kind: "use", other, ...fromArgs(st) } };
      }
      const users = c.loaded.users;
      if (users.length <= 1) return { how: { kind: "all" } };
      const pick = await ask({
        title: "Other things name this condition",
        body: (
          <>
            <div>
              {users.length} things name condition {c.loaded.id}: {users.slice(0, 6).map(([, , line]) => line).join("; ")}
              {users.length > 6 ? `; and ${users.length - 6} more` : ""}.
            </div>
            <div>Changing it changes what all of them check.</div>
          </>
        ),
        esc: "cancel",
        buttons: [
          { key: "all", label: `Change it for all ${users.length}`, submit: true, hover: "Save the changes to this condition" },
          ...(from ? [{ key: "just_for", label: `Just for ${from.name}`, hover: `A new condition with the changes, which ${from.name} names instead; the others keep this one` }] : []),
          { key: "cancel", label: "Cancel" },
        ],
      });
      if (pick === "cancel") return null;
      if (pick === "all") return { how: { kind: "all" } };
      st.movedField();
      return { how: { kind: "just_for", ...fromArgs(st) } };
    },
    label: (c, extra) => {
      const how = extra.how as { kind: string; other?: number };
      const from = st.from();
      if (how.kind === "use") return `Use condition ${how.other} for ${from?.name} instead of ${c.loaded.id}`;
      if (how.kind === "just_for") return `Copy condition ${c.loaded.id} with changes for ${from?.name}`;
      return `Edit condition ${c.loaded.id}`;
    },

    tabs: [
      {
        name: "General",
        sections: [
          {
            title: "Check",
            help: "What the condition checks: a type, the values it reads, and whether the result is reversed. Who it asks about depends on what names it (a player for loot and quests; for gossip, AI events and script steps their source and target).",
            before: (c) => {
              const rc = rowCtx(c);
              if (!rc || !st.conds) return null;
              const h: CheckHost = {
                conds: st.conds,
                get: (col) => int(rc.row, col),
                set: (col, v) => rc.setRow((r) => setInt(r, col, v)),
              };
              return <CheckFields h={h} />;
            },
            find: ["Checks", "Reverse the result", "Swap source and target"],
          },
        ],
      },
      {
        name: "Used by",
        sections: [
          {
            title: "Used by",
            help: "Everything that names this condition: loot and vendor rows, gossip, AI events, script steps, quests, area triggers, object settings and the conditions combining it. ✏ opens it in its editor. A change here changes it for all of them.",
            before: (c) => <UserLines users={c.loaded.users} c={c} empty="Nothing names it." />,
            find: ["Used by"],
          },
        ],
      },
      {
        name: "Advanced",
        advanced: [{ table: CONDITIONS, title: "conditions", fixed: ["condition_entry"] }],
      },
    ],
  };
}
