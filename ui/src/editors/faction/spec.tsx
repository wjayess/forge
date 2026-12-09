// The faction editor as data: its tabs, sections and fields (editor/spec.ts says what each part
// means). The rows edited are the ones the server uses (newest build at or below 1.12.1's);
// forge makes the client's Faction.dbc and FactionTemplate.dbc rows from them on Save.

import { fromWire, int, setInt } from "../../data/record";
import type { EditorSpec, Loaded, RowCtx } from "../../editor/spec";
import { rowCtx } from "../../editor/fields";
import { Translations } from "../../editor/translations";
import { Check, Tags } from "../../kit/boxes";
import { StartsBox } from "./reputation";
import { C, Extra, factionRef, factionRow, FACTIONS, freePlace, GROUPS, LOCALES, Names, rowAt, shownTemplate, State, TEMPLATE_FLAGS, TEMPLATES } from "./shared";
import { emptySide, SideBox, TemplatePicker } from "./templates";
import { NewFaction } from "./wizard";

export function spec(n: Names, st: State): Omit<EditorSpec<Extra>, "key"> {
  const place = (c: C) => int(factionRow(c) ?? {}, "reputation_list_id");

  /** In the list or not; turning it on takes the first free place. */
  const inList = (c: C) => {
    const p = place(c);
    const free = freePlace(c, n);
    return (
      <span className="row">
        <Check
          value={p >= 0}
          disabled={p < 0 && free < 0}
          title={p < 0 && free < 0 ? `The list is full (${c.loaded.slots} places)` : undefined}
          onChange={(on) => c.change((d) => {
            const r = rowAt(d, FACTIONS, c.loaded.row)?.row;
            if (r) setInt(r, "reputation_list_id", on ? free : -1);
          })}
        />
        {p >= 0 && <span className="weak">{`place ${p}`}</span>}
      </span>
    );
  };

  const maskField = (col: string, label: string, help: string, bits: [number, string][], rare = false) => ({
    kind: "custom" as const,
    label,
    help,
    rare,
    draw: (rc: RowCtx<Extra>) => <Tags value={int(rc.row, col)} bits={bits} onChange={(v) => rc.setRow((r) => setInt(r, col, v))} />,
  });

  const templateRef = (c: C) => {
    const t = shownTemplate(c);
    return t ? rowAt(c.rec, TEMPLATES, t.at) : null;
  };

  return {
    title: "Faction editor",
    noun: "faction",
    plural: "factions",
    wizard: (p) => <NewFaction {...p} n={n} st={st} />,
    newHover: "Make a faction with a template its creatures and objects can be of",

    parse: (raw): Loaded<Extra> => ({ ...raw, record: fromWire(raw.record) }),
    name: (c) => n.byId.get(c.loaded.id)?.name || `Faction ${c.loaded.id}`,
    summary: (c) => {
      const parent = int(factionRow(c) ?? {}, "team");
      return [
        ...(parent ? [{ text: `Part of ${n.nameOf(parent)}`, tab: "General" }] : []),
        place(c) >= 0 ? { text: "In the reputation list", tab: "Reputation" } : { text: "No reputation", tab: "General" },
      ];
    },

    blocker: (c) => {
      const r = factionRow(c);
      if (!r) return null;
      const p = int(r, "reputation_list_id");
      if (p >= c.loaded.slots) return `Its place in the reputation list must be under ${c.loaded.slots} (General)`;
      const who = n.places.get(p);
      if (p >= 0 && who !== undefined && who !== c.loaded.id) return `Place ${p} in the reputation list is ${n.nameOf(who)}'s (General)`;
      return emptySide(c);
    },
    label: (c) => `Edit faction ${n.byId.get(c.loaded.id)?.name || "?"} (${c.loaded.id})`,

    tabs: [
      {
        name: "General",
        sections: [
          {
            title: "General",
            row: factionRef,
            fields: [
              { kind: "text", col: "name", label: "Name", help: "What players see: in the reputation list, and on a creature of it when it's looked at." },
              { kind: "id", col: "team", lookup: n.factions, label: "Part of", help: "The faction it's listed under in the reputation list (Alliance, Steamwheedle Cartel…), as a group heading. 0 = none: it's listed on its own." },
              { kind: "custom", draw: inList, label: "In the reputation list", help: "Whether players have a standing with it, shown in their reputation list (the Reputation tab, shown while this is on, says who starts at what). Off: creatures of it react only by their template (Templates), and killing them changes no standing." },
              { kind: "int", col: "reputation_list_id", rare: true, label: "Place in the list", help: "Its place among the 64 a character keeps a standing for (each faction its own). −1 = none. Ticking \"In the reputation list\" takes the first free one." },
              { kind: "area", col: "description", label: "Description", help: "The text under its name when it's clicked in the reputation list." },
            ],
          },
          {
            title: "Translations",
            help: "Its name and description in the other clients' languages. Empty = the English ones.",
            before: (c) => (
              <Translations
                c={c}
                table={LOCALES}
                fields={[
                  ["name", "Name", "Its name in the picked language. Empty = the English name."],
                  ["description", "Description", "Its description in the picked language. Empty = the English one.", true],
                ]}
              />
            ),
            find: ["Translations"],
          },
        ],
      },
      {
        name: "Reputation",
        // Only a faction players have a standing with: nobody's standing starts anywhere else.
        when: (c) => place(c) >= 0,
        sections: [
          {
            title: "Reputation",
            help: "Where each new character's standing with it starts.",
            after: (c) => {
              const ref = factionRef(c);
              return ref ? <StartsBox rc={rowCtx(c, ref)} /> : null;
            },
            find: ["Starting standing"],
          },
        ],
      },
      {
        name: "Templates",
        sections: [
          {
            title: "Template",
            help: "What a creature or object names (its faction in the creature and gameobject editors) is a template of a faction: how it reacts. A faction can have several (guards that help players, ones that don't). One is shown at a time: pick it here.",
            row: templateRef,
            before: (c) => <TemplatePicker c={c} st={st} />,
            none: () => <div className="weak">It has no template: no creature or object can be of it yet.</div>,
            fields: [
              maskField("our_mask", "Belongs to", "The groups its creatures count as: Players, Alliance, Horde, Monsters. Others' Friendly to and Hostile to name these. None = a creature that never starts a fight.", GROUPS),
              maskField("friendly_mask", "Friendly to", "The groups its creatures never fight and help.", GROUPS),
              maskField("hostile_mask", "Hostile to", "The groups its creatures attack on sight (Players = every player, whichever side).", GROUPS),
              maskField("faction_flags", "Behaviour", "How its creatures call and answer for help, look for enemies and friends, and whether they help players or attack ones flagged for PvP.", TEMPLATE_FLAGS, true),
            ],
            after: (c) => {
              const ref = templateRef(c);
              if (!ref) return null;
              const rc = rowCtx(c, ref);
              return (
                <>
                  <SideBox rc={rc} n={n} enemies />
                  <SideBox rc={rc} n={n} enemies={false} />
                </>
              );
            },
            find: ["Enemies", "Friends"],
          },
        ],
      },
      {
        name: "Advanced",
        advanced: [
          { table: FACTIONS, title: "faction", fixed: ["id", "build"] },
          { table: TEMPLATES, title: "faction_template", fixed: ["id", "build", "faction_id"] },
          { table: LOCALES, title: "locales_faction", fixed: ["entry"] },
        ],
      },
    ],
  };
}
