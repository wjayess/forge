// The gameobject editor as data: its tabs, sections and fields (editor/spec.ts says what
// each part means), with what blocks Save and what follows an edit.

import { fromWire, int, setInt, text } from "../../data/record";
import { FactionBox } from "../../editor/fields";
import { Translations } from "../../editor/translations";
import type { EditorSpec, Loaded } from "../../editor/spec";
import { Choice, Tags } from "../../kit/boxes";
import { lockAttachment } from "../../lists/lock";
import { pagesAttachment } from "../../lists/pages";
import { listsAttachment } from "../../lists/attached";
import { scriptsAttachment } from "../../lists/scripts";
import { textsAttachment } from "../../lists/text";
import { interactions } from "./interactions";
import { Loot } from "./loot";
import { QuestOnly, Quests } from "./quests";
import { changeType, Extra, kindColumn, LOCALES, Names, QUEST_ONLY, row, State, T } from "./shared";
import { NewGameobject } from "./wizard";

export function spec(n: Names, st: State): Omit<EditorSpec<Extra>, "key"> {
  return {
    title: "Gameobject editor",
    noun: "gameobject",
    plural: "gameobjects",
    patches: { table: T, effective: (l) => l.effective ?? 0 },
    attachments: [listsAttachment<Extra>("object"), lockAttachment<Extra>("object", kindColumn(n, "lock")), pagesAttachment<Extra>("object", kindColumn(n, "page")), scriptsAttachment<Extra>(), textsAttachment<Extra>()],
    canDelete: true,
    spawns: "gameobject",
    newHover: "Make a gameobject step by step",
    tabs: [
      {
        name: "General",
        sections: [
          {
            title: "General",
            table: T,
            fields: [
              { kind: "text", col: "name", label: "Name", help: "What players see over it and in its tooltip." },
              {
                kind: "custom",
                label: "Type",
                help: "What kind of object it is. The type decides what it does when used and what its settings (Interactions) mean: a Door opens, a Chest is looted, a Goober casts a spell or starts an event, a Trap fires at whoever comes near. Changing it clears the settings (after asking).\n\nHover a type in the list for a line on it.",
                draw: (c) => <Choice value={int(c.row, "type")} options={n.typeOptions} onChange={(v) => void changeType(c, n, v)} />,
              },
              {
                kind: "id",
                col: "displayId",
                label: "Model",
                help: "Its model: a GameObjectDisplayInfo.dbc id, shown as the model file and the first object using it.",
                lookup: st.displays,
              },
              { kind: "decimal", col: "size", label: "Size", help: "How big it's drawn: 1 = the model's own size, 2 = twice as big." },
              {
                kind: "custom",
                label: "Faction",
                help: "Whose side it's on (a faction template). Mostly matters for traps and battleground objects: 0 is a wild object, hostile to everyone, so its traps hit anyone. Chests, herbs, doors and quest objects are used the same either way.",
                draw: (c) => <FactionBox c={c} factions={st.factions} none="A wild object" />,
              },
              {
                kind: "custom",
                label: "Flags",
                help: n.flagHelp,
                draw: (c) => <Tags value={int(c.row, "flags")} bits={n.flags} onChange={(v) => c.setRow((r) => setInt(r, "flags", v))} />,
              },
              { kind: "text", col: "icon", rare: true, label: "Cursor", help: 'The cursor shown when hovering it (e.g. "Point", "Pickup", "Gunner"); empty = the type\'s own.' },
              { kind: "text", col: "script_name", rare: true, label: "Script", help: "A C++ script in the server that runs it (ScriptName); empty = none. Only names the server knows do anything." },
            ],
          },
          {
            title: "Translations",
            help: "Its name in the other clients' languages",
            before: (c) => <Translations c={c} table={LOCALES} fields={[["name", "Name", "Its name in the picked language, for players whose client uses it. Empty = the English name."]]} />,
            find: ["Translations"],
          },
        ],
      },
      { name: "Interactions", sections: interactions(n, st) },
      {
        name: "Loot",
        sections: [{ title: "Loot", before: (c) => <Loot c={c} n={n} st={st} />, find: ["Loot", "Gold"] }],
      },
      {
        name: "Quests",
        sections: [
          {
            title: "Quest only",
            help: "Its Quest only flag (General › Flags): players can use it only while a quest needs it.",
            when: (c) => (int(row(c) ?? {}, "flags") & QUEST_ONLY) !== 0,
            before: (c) => <QuestOnly c={c} n={n} st={st} />,
            find: ["Quest only"],
          },
          {
            title: "Quests",
            help: "Change who starts and ends a quest in the quest editor.",
            before: (c) => <Quests c={c} st={st} />,
            find: ["Starts quests", "Ends quests", "Quest objectives"],
          },
        ],
      },
      {
        name: "Advanced",
        advanced: [{ table: T, title: "Every column", fixed: ["entry", "patch"], money: ["mingold", "maxgold"] }],
      },
    ],

    parse: (raw): Loaded<Extra> => ({ ...raw, record: fromWire(raw.record) }),
    name: (c) => text(row(c) ?? {}, "name"),
    summary: (c) => {
      const r = row(c);
      if (!r) return [];
      const out = [{ text: n.typeName(int(r, "type")), tab: "Interactions" }];
      if ((int(r, "flags") & QUEST_ONLY) !== 0) out.push({ text: "Quest only", tab: "Quests" });
      return out;
    },
    blocker: (c) => {
      const r = row(c);
      if (!r) return null;
      if (text(r, "name").trim() === "") return "It needs a name";
      if (int(r, "displayId") === 0) return "It needs a model (a display under General)";
      return null;
    },
    label: (c) => `Edit gameobject ${text(row(c) ?? {}, "name")} (${c.loaded.id})`,
    wizard: (p) => <NewGameobject {...p} n={n} st={st} />,
  };
}
