// The random suffix editor as data: its tabs, sections and fields (editor/spec.ts says what
// each part means). One row is edited: the suffix's row of the client's
// ItemRandomProperties.dbc.

import { fromWire, text } from "../../data/record";
import type { EditorSpec, Loaded } from "../../editor/spec";
import { Translations } from "../../editor/translations";
import { EnchantsBox, listBlocker, SuffixTip, UsedBy } from "./parts";
import { C, Extra, givesLines, Names, row, rowCtx, State, SUFFIXES } from "./shared";
import { NewSuffix } from "./wizard";

export function spec(n: Names, st: State): Omit<EditorSpec<Extra>, "key"> {
  const nameOf = (c: C) => text(row(c) ?? {}, "Name0") || `Random suffix ${c.loaded.id}`;

  return {
    title: "Random suffix editor",
    noun: "random suffix",
    plural: "random suffixes",
    wizard: (p) => <NewSuffix {...p} st={st} />,
    newHover: "Make a random suffix: a name, then what it gives",
    canDelete: true,

    parse: (raw): Loaded<Extra> => ({ ...raw, record: fromWire(raw.record) }),
    name: nameOf,
    summary: (c) => {
      const gives = givesLines(row(c) ?? {}, n, st);
      return [{ text: gives.length ? gives.join(", ") : "Gives nothing", tab: "General" }];
    },

    blocker: (c) => {
      const rc = rowCtx(c);
      if (!rc) return null;
      if (text(rc.row, "Name0").trim() === "") return "It needs a name (General)";
      return listBlocker(rc, n);
    },
    label: (c) => `Edit random suffix ${nameOf(c)} (${c.loaded.id})`,

    tabs: [
      {
        name: "General",
        sections: [
          {
            title: "General",
            table: SUFFIXES,
            aside: (c) => (
              <div className="item-aside">
                <SuffixTip c={c} n={n} st={st} />
              </div>
            ),
            fields: [{ kind: "text", col: "Name0", label: "Name", help: 'What the name of an item that rolls it ends with: "of the Owl".' }],
            after: (c) => {
              const rc = rowCtx(c);
              return rc ? <EnchantsBox rc={rc} n={n} st={st} /> : null;
            },
            find: ["Enchantments"],
          },
          {
            title: "Translations",
            help: "Its name in the other clients' languages. Empty = the English name.",
            before: (c) => (
              <Translations
                c={c}
                table={SUFFIXES}
                column={(field, lang) => `${field}${lang}`}
                fields={[["Name", "Name", "Its name in the picked language. Empty = the English name."]]}
              />
            ),
            find: ["Translations"],
          },
          {
            title: "Used by",
            help: "The items that can drop with it: those whose Random suffix list has it (the item editor, Stats). ✏ opens the item.",
            before: (c) => <UsedBy c={c} />,
            find: ["Used by"],
          },
        ],
      },
      {
        name: "Advanced",
        advanced: [{ table: SUFFIXES, title: "ItemRandomProperties.dbc", fixed: ["ID"] }],
      },
    ],
  };
}
