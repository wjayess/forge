// The enchantment editor as data: its tabs, sections and fields (editor/spec.ts says what
// each part means). One row is edited: the enchantment's row of the client's
// SpellItemEnchantment.dbc.

import { fromWire, int, setInt, text } from "../../data/record";
import type { EditorSpec, Loaded } from "../../editor/spec";
import { Translations } from "../../editor/translations";
import { Tags } from "../../kit/boxes";
import { EffectsBox, GivenBy, listBlocker } from "./parts";
import { C, doesWords, ENCHANTS, Extra, Names, row, rowCtx, State } from "./shared";
import { NewEnchant } from "./wizard";

/** `Flags`, as the server reads them. */
const FLAGS: [number, string][] = [
  [1, "Binds the item"],
  [2, "Not in the combat log"],
  [4, "Main hand only"],
];

export function spec(n: Names, st: State): Omit<EditorSpec<Extra>, "key"> {
  const nameOf = (c: C) => text(row(c) ?? {}, "Name0") || `Enchantment ${c.loaded.id}`;

  return {
    title: "Enchantment editor",
    noun: "enchantment",
    plural: "enchantments",
    wizard: (p) => <NewEnchant {...p} st={st} />,
    newHover: "Make an enchantment: its tooltip line, then what it does",
    canDelete: true,

    parse: (raw): Loaded<Extra> => ({ ...raw, record: fromWire(raw.record) }),
    name: nameOf,
    summary: (c) => {
      const does = doesWords(row(c) ?? {}, n, st);
      return [{ text: does.length ? does.join(", ") : "Does nothing", tab: "General" }];
    },

    blocker: (c) => {
      const rc = rowCtx(c);
      if (!rc) return null;
      if (text(rc.row, "Name0").trim() === "") return "It needs a tooltip line (General)";
      return listBlocker(rc, n);
    },
    label: (c) => `Edit enchantment ${nameOf(c)} (${c.loaded.id})`,

    tabs: [
      {
        name: "General",
        sections: [
          {
            title: "General",
            table: ENCHANTS,
            fields: [
              {
                kind: "text",
                col: "Name0",
                label: "Tooltip line",
                help: 'What an item with it says on its tooltip: "+3 Intellect". It is all a player sees of the enchantment, and the game never checks it against the effects.',
              },
              {
                kind: "id",
                col: "ItemVisual",
                label: "Glow",
                help: "The glow a weapon with it has, named by the models it is made of. None = no glow.",
                lookup: st.dbc.glows,
                rare: true,
              },
              {
                kind: "custom",
                label: "Flags",
                help: "Binds the item: an item with it can't be traded, and it can't be put on another player's item in a trade. Not in the combat log: no line when it is put on or wears off. Main hand only: its Chance on hit effects only go off for the main hand.",
                rare: true,
                draw: (c) => <Tags value={int(c.row, "Flags")} bits={FLAGS} onChange={(v) => c.setRow((r) => setInt(r, "Flags", v))} />,
              },
            ],
            after: (c) => {
              const rc = rowCtx(c);
              return rc ? <EffectsBox rc={rc} n={n} st={st} /> : null;
            },
            find: ["Effects"],
          },
          {
            title: "Translations",
            help: "Its tooltip line in the other clients' languages. Empty = the English line.",
            before: (c) => (
              <Translations
                c={c}
                table={ENCHANTS}
                column={(field, lang) => `${field}${lang}`}
                fields={[["Name", "Tooltip line", "Its tooltip line in the picked language. Empty = the English line."]]}
              />
            ),
            find: ["Translations"],
          },
          {
            title: "Given by",
            help: "What puts it on an item: the random suffixes that give it and the spells that enchant an item with it, each with ✏.",
            before: (c) => <GivenBy c={c} />,
            find: ["Given by"],
          },
        ],
      },
      {
        name: "Advanced",
        advanced: [{ table: ENCHANTS, title: "SpellItemEnchantment.dbc", fixed: ["ID"] }],
      },
    ],
  };
}
