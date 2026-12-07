// ✚ New gameobject: the one-page wizard.

import { useState } from "react";
import { float, int, rows, text } from "../../data/record";
import type { Loaded, WizardProps } from "../../editor/spec";
import { useWizard, Wizard } from "../../editor/wizard";
import { Choice, IdBox, NumberBox, TextBox } from "../../kit/boxes";
import { FieldRow } from "../../kit/layout";
import { Extra, Names, State, T } from "./shared";

/** A new gameobject: name, type, model, size, faction; starts from the open object's type,
 *  model, size and faction (else the selected gameobject's model). */
export function NewGameobject(p: WizardProps & { n: Names; st: State }) {
  const { n, st } = p;
  const from = p.open as Loaded<Extra> | null;
  const src = from ? rows(from.record, T)[from.effective ?? 0] : undefined;
  const picked = p.app.selection?.kind === "gameobject" ? p.app.selection : null;
  const [v, setV] = useState(() => ({
    name: "",
    type: src ? int(src, "type") : 5,
    display: src ? int(src, "displayId") : (picked?.display ?? 0),
    size: src ? float(src, "size") : 1,
    faction: src ? int(src, "faction") : 0,
  }));
  const w = useWizard("gameobject", p);
  const set = (k: keyof typeof v, x: number | string) => setV((o) => ({ ...o, [k]: x }));
  const blocker = v.name.trim() === "" ? "Give it a name" : v.display === 0 ? "Pick its model" : v.size <= 0 ? "Its size must be more than 0" : null;
  const started = src ? `Started from ${text(src, "name")} (${p.openId}): its type, model, size and faction` : picked ? `Model from ${picked.name}, selected in the world` : null;
  return (
    <Wizard title="New gameobject" noun="gameobject" w={w} p={p} blocker={blocker} after="What it does (its type's settings), loot and quests are set in the editor afterwards." onCreate={() => w.create(v)}>
      <FieldRow name="Name" help="What players see over it and in its tooltip.">
        <TextBox value={v.name} onChange={(x) => set("name", x)} />
      </FieldRow>
      <FieldRow name="Type" help="What kind of object it is: a chest is looted, a door opens, a goober casts a spell. Its settings are set in the editor afterwards.">
        <Choice value={v.type} options={n.typeOptions} onChange={(x) => set("type", x)} />
      </FieldRow>
      <FieldRow name="Model" help="How it looks: a GameObjectDisplayInfo.dbc id." under={started ? <span className="weak">{started}</span> : undefined}>
        <IdBox value={v.display} lookup={st.displays} onChange={(x) => set("display", x)} />
      </FieldRow>
      <FieldRow name="Size" help="How big it's drawn: 1 = the model's own size.">
        <NumberBox decimal value={v.size} min={0} max={100} onChange={(x) => set("size", x)} />
      </FieldRow>
      <FieldRow name="Faction" help="Whose side it's on; 0 = a wild object (hostile to everyone: its traps hit anyone).">
        <IdBox value={v.faction} lookup={st.factions.lookup} onChange={(x) => set("faction", x)} />
      </FieldRow>
    </Wizard>
  );
}
