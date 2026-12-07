// The display editor as data: its tabs, sections and fields (editor/spec.ts says what each
// part means), with what blocks Save and how a display several creatures wear is saved.

import { call } from "../../bridge";
import { float, int, newRow, RecordData, Row, rows, rowsMut, sameRow, setInt, setText, text, trim, fromWire } from "../../data/record";
import type { EditorSpec, Loaded } from "../../editor/spec";
import { EditMark, Warn } from "../../kit/basics";
import { PickMenu } from "../../kit/boxes";
import { ListBox } from "../../kit/listbox";
import { ask, openWindow } from "../../kit/windows";
import { ADDON, addonRow, C, EXTRA, Extra, followBake, From, INFO, Names, PREVIEW_HELP, RACES, raceSexOf, RC, sharedLookChanged, SLOTS } from "./shared";
import { NewDisplay } from "./wizard";

export function spec(n: Names, st: { lookChoice: boolean | null; setLookChoice(v: boolean | null): void; from(): From | null; saved(how: string): void; loadedId(id: number): void }): Omit<EditorSpec<Extra>, "key"> {
  const modelName = (c: C) => n.models.name(int(rows(c.rec, INFO)[0] ?? {}, "ModelID")) ?? "no model";
  const look = (c: RC) => n.looks.get(`${int(c.row, "Race")}/${int(c.row, "Sex")}`);
  const most = (pairs: [number, number][], key: number) => pairs.find(([k]) => k === key)?.[1] ?? Math.max(0, ...pairs.map(([, x]) => x));
  const baked = (c: RC) => text(c.row, "BakeName") !== "";

  const voiceButtons = (c: RC) => {
    const v = n.voice.get(int(c.row, "NPCSoundID"));
    if (!v) return null;
    return (
      <>
        {([["Hello", v.hello], ["Goodbye", v.goodbye], ["Annoyed", v.pissed]] as [string, number][]).map(([what, kit]) => (
          <button
            key={what}
            disabled={!n.kits.has(kit)}
            title={n.kits.has(kit) ? `Play its ${what.toLowerCase()} line` : "It has no such line"}
            onClick={() => void call("sound.kit", { kit })}
          >
            ▶ {what}
          </button>
        ))}
      </>
    );
  };

  const wornBy = (c: C) => {
    const users = c.loaded.users;
    return (
      <ListBox
        title="Worn by"
        help="Creatures that use this display in any of their display slots. A change here changes all of them."
        columns={[{ heading: "Creature", fill: true }, { heading: "Entry" }]}
        rows={users.slice(0, 100).map(([entry, name]) => [
          <span className="row">
            <span className="cut">{name || `Creature ${entry}`}</span>
            <EditMark
              hover="Open it in the creature editor"
              onClick={() => void openWindow("creatures", { id: entry })}
            />
          </span>,
          <span className="mono weak">{entry}</span>,
        ])}
        empty="No creature wears it."
        note={users.length > 100 ? <span className="weak">and {users.length - 100} more</span> : undefined}
      />
    );
  };

  const skinSet = (c: RC) => {
    const sets = n.skins.get(int(c.row, "ModelID")) ?? [];
    if (sets.length === 0) return <span className="weak">No other display of this model has skins</span>;
    return (
      <PickMenu
        label={`${sets.length} used with this model`}
        items={sets.map((set) => ({
          label: set.filter((s) => s !== "").join(" / "),
          pick: () => c.setRow((r) => set.forEach((s, i) => setText(r, `TextureVariation${i}`, s))),
        }))}
      />
    );
  };

  const noLook = (c: C) => {
    const info = rows(c.rec, INFO)[0];
    const path = n.model.get(info ? int(info, "ModelID") : 0)?.path ?? "";
    if (!path.toLowerCase().startsWith("character\\")) return <div className="weak">Not a player race's model: its look is the model and its skins.</div>;
    return (
      <>
        <div className="weak">It has no humanoid look yet: it shows a bare body.</div>
        <button
          title="Give it a body, face, hair and worn items of its own"
          onClick={() =>
            c.change((d) => {
              const [race, sex] = raceSexOf(path);
              const id = c.loaded.next_extra;
              const row = newRow(c.loaded.record, EXTRA, { ID: id, Race: race, Sex: sex });
              if (!row) return;
              rowsMut(d, EXTRA).push(row);
              setInt(rowsMut(d, INFO)[0], "ExtendedDisplayInfoID", id);
            })
          }
        >
          + Add a humanoid look
        </button>
      </>
    );
  };

  /** Shared with other displays: the first change asks whose look changes. */
  const sharedLook = (c: C) => {
    if (!sharedLookChanged(c) || st.lookChoice !== null) return null;
    const ids = c.loaded.extra_shared;
    return (
      <Warn>
        <div className="amber">
          This look is shared with {ids.length} other display{ids.length === 1 ? "" : "s"} ({ids.slice(0, 8).join(", ")}
          {ids.length > 8 ? ", …" : ""}).
        </div>
        <div className="row">
          <button onClick={() => st.setLookChoice(true)}>Change it for all {ids.length + 1}</button>
          <button
            title="It gets a look of its own; the others keep theirs"
            onClick={() => {
              st.setLookChoice(false);
              c.change((d) => {
                setInt(rowsMut(d, EXTRA)[0], "ID", c.loaded.next_extra);
                setInt(rowsMut(d, INFO)[0], "ExtendedDisplayInfoID", c.loaded.next_extra);
              });
            }}
          >
            Just for this display
          </button>
        </div>
      </Warn>
    );
  };

  /** The row the server uses, or one to fill (added once something differs from the defaults;
   *  a row this editor added and put back to the defaults goes again). */
  const serverRow = (c: C) => {
    const blank = newRow(c.loaded.record, ADDON, { display_id: c.loaded.id, build: 0 });
    if (!blank) return null;
    const at = addonRow(c.rec);
    return {
      table: ADDON,
      row: at >= 0 ? rows(c.rec, ADDON)[at] : blank,
      write(d: RecordData, row: Row) {
        const list = rowsMut(d, ADDON);
        const i = addonRow(d);
        if (i >= 0) {
          if (addonRow(c.loaded.record) < 0 && sameRow(row, blank)) list.splice(i, 1);
          else list[i] = row;
        } else if (!sameRow(row, blank)) list.push(row);
      },
    };
  };

  return {
    title: "Display editor",
    noun: "display",
    plural: "displays",
    // The display is what this editor is about: its preview is the big one (smaller in a small window).
    preview: { help: PREVIEW_HELP, size: "clamp(280px, 28vw, 480px)" },
    wizard: (p) => <NewDisplay {...p} n={n} />,
    newHover: "Make a display: a copy of one, or a plain one on a model",

    parse: (raw): Loaded<Extra> => ({ ...raw, record: fromWire(raw.record) }),
    name: (c) => n.displays.name(c.loaded.id) ?? `Display ${c.loaded.id}`,
    summary: (c) => {
      const info = rows(c.rec, INFO)[0];
      const model = (info && n.models.name(int(info, "ModelID"))) ?? "No model";
      const out = [{ text: `${model} model`, tab: "General" }];
      if (rows(c.rec, EXTRA).length > 0) out.push({ text: "Humanoid", tab: "Look" });
      return out;
    },

    blocker: (c) => {
      const info = rows(c.rec, INFO)[0];
      if (!info) return null;
      if (int(info, "ModelID") === 0) return "It needs a model (General)";
      if (float(info, "CreatureModelScale") <= 0) return "Its size must be above 0 (General)";
      const a = rows(c.rec, ADDON)[addonRow(c.rec)];
      if (a && (float(a, "speed_walk") <= 0 || float(a, "speed_run") <= 0)) return "Walk and run speed must be above 0 (Server)";
      if (sharedLookChanged(c) && st.lookChoice === null) return "Pick whether its look changes for every display sharing it (Look)";
      return null;
    },
    onChange: followBake,
    onLoaded: (l) => {
      st.setLookChoice(null);
      st.loadedId(l.id);
    },

    /** Save on a display several creatures wear: change it for all of them, save the changes
     *  as a new display, or (opened from a creature's ✏) make a copy that creature alone wears. */
    beforeSave: async (c) => {
      const users = c.loaded.users;
      if (users.length <= 1) return { how: { kind: "all" } };
      const from = st.from();
      const who = users.slice(0, 6).map(([, name]) => name).join(", ") + (users.length > 6 ? ` and ${users.length - 6} more` : "");
      const fromName = from && (from.name || `creature ${from.entry}`);
      const pick = await ask({
        title: "Other creatures wear this display",
        body: (
          <>
            <div>
              {users.length} creatures wear display {c.loaded.id}: {who}.
            </div>
            <div>Changing it changes how all of them look and sound.</div>
          </>
        ),
        esc: "cancel",
        buttons: [
          { key: "all", label: `Change it for all ${users.length}`, submit: true, hover: "Save the changes to this display" },
          ...(from ? [{ key: "just_for", label: `Just for ${fromName}`, hover: `A new display with the changes, which ${fromName} wears instead; the others keep this one` }] : []),
          { key: "new", label: "Save as a new display", hover: "A copy with the changes; this display stays as it is, and nothing wears the copy yet" },
          { key: "cancel", label: "Cancel" },
        ],
      });
      if (pick === "cancel") return null;
      st.saved(pick);
      return { how: pick === "just_for" ? { kind: pick, entry: from!.entry, column: from!.column } : { kind: pick } };
    },
    label: (c, extra) => {
      const how = (extra.how as { kind: string }).kind;
      const from = st.from();
      if (how === "new") return `Copy display ${c.loaded.id} (${modelName(c)}) with changes`;
      if (how === "just_for") return `Copy display ${c.loaded.id} (${modelName(c)}) with changes for ${from?.name ?? ""} (${from?.entry})`;
      return `Edit display ${c.loaded.id} (${modelName(c)})`;
    },

    tabs: [
      {
        name: "General",
        sections: [
          {
            title: "General",
            table: INFO,
            find: ["Worn by"],
            fields: [
              { kind: "id", col: "ModelID", lookup: n.models, label: "Model", help: "The 3D model it shows (a CreatureModelData.dbc id), named by its file. Changing it usually needs new skins too (Look): skins are texture names that belong to a model." },
              {
                kind: "decimal",
                col: "CreatureModelScale",
                label: "Size",
                help: "How big it's drawn, on top of the model's own size: 1 = as the model is, 2 = twice as big. A creature's own size (creature editor › General › Displays) multiplies this again.",
                note: (c) => {
                  const own = n.model.get(int(c.row, "ModelID"))?.scale ?? 1;
                  return Math.abs(own - 1) > 0.001 ? `× the model's ${trim(own)} = ${trim(own * float(c.row, "CreatureModelScale"))}` : null;
                },
              },
              { kind: "choice", col: "NPCSoundID", options: n.voices, under: voiceButtons, label: "Click voice", help: "What players hear when they click a creature wearing this display: a greeting, a goodbye when they close its window, and an annoyed line when they keep clicking. ▶ plays one of each (the game picks one of several at random)." },
              { kind: "int", col: "CreatureModelAlpha", rare: true, label: "Opacity", help: "How solid it's drawn: 255 = solid, 0 = invisible, in between see-through (ghosts, spirits). forge's world and preview draw every creature solid." },
              { kind: "choice", col: "SoundID", options: n.soundSets, rare: true, label: "Combat sounds", help: "The sounds it makes in a fight: attacks, getting hit, dying, its footsteps. \"The model's own\" uses the sounds that come with the model; any other borrows another model's." },
              {
                kind: "choice",
                col: "SizeClass",
                rare: true,
                label: "Footstep size",
                help: "How heavy it sounds when it walks and when it falls dead (the size of its footsteps and death thud). −1 = the model's own.",
                options: [-1, 0, 1, 2, 3, 4].map((value, i) => ({ value, label: ["The model's own", "Small", "Medium", "Large", "Giant", "Colossal"][i] })),
              },
              { kind: "int", col: "BloodLevel", rare: true, label: "Blood", help: "Which blood it bleeds when hit (a UnitBloodLevels.dbc row). 0 = the model's own." },
            ],
            after: wornBy,
          },
        ],
      },
      {
        name: "Look",
        sections: [
          {
            title: "Skins",
            help: "Texture names for the model's skin slots, found in the model's own folder (a wolf's grey or black fur, a murloc's colours). Most models use only the first. A humanoid look (below) is dressed by its body and items instead, so its skins are ignored.",
            table: INFO,
            fields: [
              ...[0, 1, 2].map((i) => ({ kind: "text" as const, col: `TextureVariation${i}`, label: `Skin ${i + 1}`, help: "A texture name in the model's folder, without its folder or .blp. Empty = none." })),
              { kind: "custom", draw: skinSet, label: "Skin set", help: "The skin combinations other displays of this model use, most used first: picking one fills the three skins." },
            ],
          },
          {
            title: "Humanoid look",
            help: "For displays on a player race's model (Character\\…): the body, face, hair and the items it wears, as a player is dressed (a CreatureDisplayInfoExtra.dbc row). Other models have none.",
            table: EXTRA,
            none: noLook,
            before: sharedLook,
            fields: [
              { kind: "choice", col: "Race", options: RACES, label: "Race", help: "Which race's body it has. Its model (General) should be that race's too." },
              { kind: "choice", col: "Sex", options: [{ value: 0, label: "Male" }, { value: 1, label: "Female" }], label: "Sex", help: "Male or female body." },
              { kind: "slider", col: "SkinColor", hold: baked, count: (c) => look(c)?.skins, label: "Skin colour", help: "Which of the race's skin colours, as on the character creation screen (0 = the first)." },
              { kind: "slider", col: "FaceType", hold: baked, count: (c) => look(c) && most(look(c)!.faces, int(c.row, "SkinColor")), label: "Face", help: "Which of the race's faces (0 = the first)." },
              { kind: "slider", col: "HairStyle", hold: baked, count: (c) => look(c)?.hair_styles, label: "Hair style", help: "Which of the race's hair styles (0 = the first)." },
              { kind: "slider", col: "HairColor", hold: baked, count: (c) => look(c) && most(look(c)!.hair_colors, int(c.row, "HairStyle")), label: "Hair colour", help: "Which of the race's hair colours (0 = the first)." },
              { kind: "slider", col: "FacialHair", hold: baked, count: (c) => look(c)?.facial_hair, label: "Facial hair", help: "Which of the race's beards, tusks, piercings or markings (0 = the first)." },
              { kind: "heading", label: "Worn items", help: "What it wears in each body slot: an item look (an ItemDisplayInfo.dbc id), named by an item that has that look. 0 = nothing. Weapons are the creature's own (creature editor › Fight)." },
              ...SLOTS.map((slot, i) => ({ kind: "id" as const, col: `Equipment${i}`, lookup: n.itemLooks, label: slot, help: "An item look worn there (an ItemDisplayInfo.dbc id). 0 = nothing." })),
            ],
          },
        ],
      },
      {
        name: "Server",
        sections: [
          {
            title: "Server",
            help: "What the server knows about it (creature_display_info_addon): sizes for fighting and default speeds. The game client doesn't read these.",
            row: serverRow,
            before: (c) => (addonRow(c.rec) < 0 ? <div className="weak">The server has no values for it yet: it uses these defaults until one changes.</div> : null),
            fields: [
              { kind: "decimal", col: "combat_reach", label: "Reach", help: "How far its melee attacks reach, in yards (from its edge)." },
              { kind: "decimal", col: "bounding_radius", label: "Hit size", help: "How wide it is for the server, in yards: how close others must stand to hit it, and how far apart a group spreads." },
              { kind: "decimal", col: "speed_walk", label: "Walk speed", help: "How fast it walks, 1 = the usual. Used when the creature's own walk speed is 0, and for any creature turned into or riding this display." },
              { kind: "decimal", col: "speed_run", label: "Run speed", help: "How fast it runs, 1 = the usual (about 7 yards a second). Used when the creature's own run speed is 0, and for any creature turned into or riding this display." },
              { kind: "choice", col: "gender", rare: true, options: ["Male", "Female", "Neither"].map((label, value) => ({ value, label })), label: "Gender", help: "Whether the server treats it as male, female or neither (for texts that say he or she)." },
              { kind: "id", col: "display_id_other_gender", rare: true, lookup: n.displays, label: "Other gender's display", help: "The same look for the other gender: a creature wearing this display may show that one instead. 0 = none." },
            ],
          },
        ],
      },
      {
        name: "Advanced",
        advanced: [
          { table: INFO, title: "CreatureDisplayInfo.dbc", fixed: ["ID", "ExtendedDisplayInfoID"] },
          { table: EXTRA, title: "CreatureDisplayInfoExtra.dbc", fixed: ["ID"] },
          { table: ADDON, title: "creature_display_info_addon", fixed: ["display_id", "build"] },
        ],
      },
    ],
  };
}
