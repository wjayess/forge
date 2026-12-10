// The item set editor as data: its tabs, sections and fields (editor/spec.ts says what each
// part means). One row is edited: the set's row of the client's ItemSet.dbc; forge sets each
// piece's own Set to match on Save.

import { fromWire, text } from "../../data/record";
import type { EditorSpec, Loaded } from "../../editor/spec";
import { Translations } from "../../editor/translations";
import { SetTip, SetWorn, WORN_HELP, wornLook } from "./aside";
import { BonusesBox, listBlocker, PiecesBox } from "./pieces";
import { C, countText, Extra, Names, piecesOf, row, rowCtx, SETS, State } from "./shared";
import { NewItemSet } from "./wizard";

export function spec(n: Names, st: State): Omit<EditorSpec<Extra>, "key"> {
  const nameOf = (c: C) => text(row(c) ?? {}, "Name0") || `Item set ${c.loaded.id}`;

  return {
    title: "Item set editor",
    noun: "item set",
    plural: "item sets",
    wizard: (p) => <NewItemSet {...p} n={n} st={st} />,
    newHover: "Make an item set: a name, then its pieces and bonuses",
    canDelete: true,

    parse: (raw): Loaded<Extra> => ({ ...raw, record: fromWire(raw.record) }),
    name: nameOf,
    summary: (c) => [{ text: countText(piecesOf(row(c) ?? {}, n).length), tab: "General" }],

    blocker: (c) => {
      const rc = rowCtx(c);
      if (!rc) return null;
      if (text(rc.row, "Name0").trim() === "") return "It needs a name (General)";
      return listBlocker(rc, n);
    },
    label: (c) => `Edit item set ${nameOf(c)} (${c.loaded.id})`,

    preview: { help: WORN_HELP, inline: true, look: (c) => wornLook(c, n) },

    tabs: [
      {
        name: "General",
        sections: [
          {
            title: "General",
            table: SETS,
            aside: (c) => (
              <div className="item-aside">
                <SetTip c={c} n={n} st={st} />
                <SetWorn c={c} n={n} />
              </div>
            ),
            fields: [
              { kind: "text", col: "Name0", label: "Name", help: "What each piece's tooltip calls the set." },
              {
                kind: "id",
                col: "RequiredSkill",
                lookup: st.dbc.skills,
                rare: true,
                label: "Requires skill",
                help: "A skill the wearer needs for the bonuses to work (a crafted set: Tailoring, Blacksmithing…). 0 = none.",
              },
              {
                kind: "int",
                col: "RequiredSkillRank",
                rare: true,
                label: "Skill value",
                help: "How high that skill must be. 0 = any value. Only read with a skill picked.",
              },
            ],
            after: (c) => {
              const rc = rowCtx(c);
              return rc ? (
                <>
                  <PiecesBox rc={rc} n={n} />
                  <BonusesBox rc={rc} n={n} st={st} />
                </>
              ) : null;
            },
            find: ["Pieces", "Bonuses"],
          },
          {
            title: "Translations",
            help: "Its name in the other clients' languages. Empty = the English name.",
            before: (c) => (
              <Translations
                c={c}
                table={SETS}
                column={(field, lang) => `${field}${lang}`}
                fields={[["Name", "Name", "Its name in the picked language. Empty = the English name."]]}
              />
            ),
            find: ["Translations"],
          },
        ],
      },
      {
        name: "Advanced",
        advanced: [{ table: SETS, title: "ItemSet.dbc", fixed: ["ID"] }],
      },
    ],
  };
}
