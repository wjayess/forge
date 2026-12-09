// ✚ New creature: the one-page wizard.

import { useState } from "react";
import { TARGETS } from "../../data/targets";
import { useListLookup } from "../../lists/attached";
import { int, rows, text } from "../../data/record";
import type { Loaded, WizardProps } from "../../editor/spec";
import { useWizard, Wizard } from "../../editor/wizard";
import { Choice, IdBox, NumberBox, Tags, TextBox, options } from "../../kit/boxes";
import { FieldRow } from "../../kit/layout";
import { startingMultipliers } from "./combat";
import { CLASS_HELP, CLASSES, classProblem, Extra, NPC_FLAGS, RANKS, State, T, TYPES } from "./shared";

/** A new creature: name, subname, level, faction, display, weapons, rank, type, class, NPC
 *  flags; starts from the open creature, else from the creature selected in the world. Its
 *  health and damage multipliers are Blizzard's usual for the rank and level picked. */
export function NewCreature(p: WizardProps & { st: State }) {
  const { st } = p;
  const from = p.open as Loaded<Extra> | null;
  const src = from ? rows(from.record, T)[from.effective ?? 0] : undefined;
  const picked = p.app.selection?.kind === "creature" ? p.app.selection : null;
  const [v, setV] = useState(() => ({
    name: "",
    subname: "",
    level_min: src ? int(src, "level_min") : 1,
    level_max: src ? int(src, "level_max") : 1,
    faction: src ? int(src, "faction") : 7,
    display: src ? int(src, "display_id1") : (picked?.display ?? 0),
    equipment: src ? int(src, "equipment_id") : 0,
    rank: src ? int(src, "rank") : 0,
    type: src ? int(src, "type") : 7,
    class: src && !classProblem(int(src, "unit_class")) ? int(src, "unit_class") : 1,
    npc_flags: src ? int(src, "npc_flags") : 0,
  }));
  const w = useWizard("creature", p);
  const weaponSets = useListLookup("equipment", TARGETS.weaponSet, (s) => `Weapon set ${s.id}`);
  const set = (k: keyof typeof v, x: number | string) => setV((o) => ({ ...o, [k]: x }));
  const blocker = v.name.trim() === "" ? "Give it a name" : v.display === 0 ? "Pick its display" : null;
  const started = src ? `Started from ${text(src, "name")} (${p.openId})` : picked ? `Display from ${picked.name}, selected in the world` : null;
  const [word, color] = st.factions.reaction.get(v.faction) ?? ["Friendly", undefined];
  return (
    <Wizard noun="creature" name={v.name} width={680} w={w} p={p} blocker={blocker} before={started && `${started}: change anything below.`} onCreate={() => w.create({ ...v, ...startingMultipliers(st.stats, v.rank, v.level_min) })}>
      <FieldRow name="Name" help="Shown over its head and on the target frame.">
        <TextBox value={v.name} onChange={(x) => set("name", x)} />
      </FieldRow>
      <FieldRow name="Subname" help="The line in angle brackets under its name (<Weapon Merchant>). Empty = none.">
        <TextBox value={v.subname} onChange={(x) => set("subname", x)} />
      </FieldRow>
      <FieldRow name="Level" help="Each spawn gets a level picked at random in this range.">
        <span className="row">
          <NumberBox value={v.level_min} min={1} max={255} onChange={(x) => setV((o) => ({ ...o, level_min: x, level_max: Math.max(o.level_max, x) }))} />
          to
          <NumberBox value={v.level_max} min={1} max={255} onChange={(x) => setV((o) => ({ ...o, level_max: x, level_min: Math.min(o.level_min, x) }))} />
        </span>
      </FieldRow>
      <FieldRow name="Faction" help="Whom it's friendly, neutral or hostile to (a faction template).">
        <span className="row">
          <IdBox value={v.faction} lookup={st.factions.lookup} onChange={(x) => set("faction", x)} />
          <span style={{ color }}>{`• ${word}`}</span>
        </span>
      </FieldRow>
      <FieldRow name="Display" help="How it looks: a CreatureDisplayInfo.dbc id (more can be added in the editor).">
        <IdBox value={v.display} lookup={st.displays.lookup} onChange={(x) => set("display", x)} />
      </FieldRow>
      <FieldRow name="Weapons" help="The weapon set it holds (creature_equip_template id), named by the first creature holding it, shared with the creature it started from. None = empty-handed; the editor's Weapons box gives it its own.">
        <IdBox value={v.equipment} lookup={weaponSets} max={16777215} onChange={(x) => set("equipment", x)} />
      </FieldRow>
      <FieldRow name="Rank" help="Normal, Elite, Rare elite, Boss or Rare.">
        <Choice value={v.rank} options={options(RANKS)} onChange={(x) => set("rank", x)} />
      </FieldRow>
      <FieldRow name="Creature type" help="Beast, Humanoid, Undead and so on (spells and skinning check it).">
        <Choice value={v.type} options={options(TYPES)} onChange={(x) => set("type", x)} />
      </FieldRow>
      <FieldRow name="Class" help={CLASS_HELP}>
        <Choice value={v.class} options={options(CLASSES)} onChange={(x) => set("class", x)} />
      </FieldRow>
      <FieldRow name="NPC flags" help="What players can do with it: talk, quests, vend, train, fly and so on.">
        <Tags value={v.npc_flags} bits={NPC_FLAGS.map(([b, n]) => [b, n])} onChange={(x) => set("npc_flags", x)} />
      </FieldRow>
    </Wizard>
  );
}
