// ✚ New item: the one-page wizard.

import { useState } from "react";
import { int, rows, text } from "../../data/record";
import type { Loaded, WizardProps } from "../../editor/spec";
import { useWizard, Wizard } from "../../editor/wizard";
import { Choice, IdBox, NumberBox, TextBox, options } from "../../kit/boxes";
import { FieldRow } from "../../kit/layout";
import { Extra, Names, T } from "./shared";

/** A new item: name, kind, slot, quality, levels and model; starts from the open item's kind,
 *  slot, model and how it's carried (never its stats). */
export function NewItem(p: WizardProps & { n: Names }) {
  const { n } = p;
  const from = p.open as Loaded<Extra> | null;
  const src = from ? rows(from.record, T)[from.effective ?? 0] : undefined;
  const [v, setV] = useState(() => ({
    name: "",
    class: src ? int(src, "class") : 0,
    subclass: src ? int(src, "subclass") : 0,
    inventory_type: src ? int(src, "inventory_type") : 0,
    quality: src ? int(src, "quality") : 1,
    item_level: src ? int(src, "item_level") : 1,
    required_level: src ? int(src, "required_level") : 0,
    display_id: src ? int(src, "display_id") : 0,
  }));
  const w = useWizard("item", p);
  const set = (k: keyof typeof v, x: number | string) => setV((o) => ({ ...o, [k]: x }));
  const blocker = v.name.trim() === "" ? "Give it a name" : v.display_id === 0 ? "Pick its model (a display)" : null;
  const subs = n.subs(v.class);
  return (
    <Wizard title="New item" noun="item" w={w} p={p} blocker={blocker} after="Stats, damage, spells and prices are set in the editor afterwards." onCreate={() => w.create({ ...v, like: src ? p.openId : null })}>
      <FieldRow name="Name" help="The item's name, in its quality's colour.">
        <TextBox value={v.name} onChange={(x) => set("name", x)} />
      </FieldRow>
      <FieldRow name="Kind" help="Its class and subclass: weapon › sword, armor › plate, consumable › potion …">
        <Choice
          value={v.class}
          options={n.classOptions}
          onChange={(x) => x !== v.class && setV((o) => ({ ...o, class: x, subclass: n.subs(x)[0]?.value ?? 0 }))}
        />
        {subs.length > 1 && <Choice value={v.subclass} options={subs} onChange={(x) => set("subclass", x)} />}
      </FieldRow>
      <FieldRow name="Worn in" help="The slot it's equipped in; Not equipped for anything else.">
        <Choice value={v.inventory_type} options={options(n.t.slots)} onChange={(x) => set("inventory_type", x)} />
      </FieldRow>
      <FieldRow name="Quality" help="Poor (grey) to Legendary (orange): its name's colour, and how loot rules and disenchanting treat it.">
        <Choice value={v.quality} options={n.qualities} onChange={(x) => set("quality", x)} />
      </FieldRow>
      <FieldRow name="Item level" help="How strong it is meant to be; Blizzard's usual weapon damage follows it.">
        <NumberBox value={v.item_level} min={0} max={255} onChange={(x) => set("item_level", x)} />
      </FieldRow>
      <FieldRow name="Required level" help="The level a player needs to use it; 0 = any.">
        <NumberBox value={v.required_level} min={0} max={255} onChange={(x) => set("required_level", x)} />
      </FieldRow>
      <FieldRow
        name="Model"
        help="How it looks (and its icon): an ItemDisplayInfo.dbc id. Open an item before making a new one to start from its kind, slot, model and how it's carried."
        under={src ? <span className="weak">{`Started from ${text(src, "name")} (${p.openId}): its kind, slot, model and how it's carried`}</span> : undefined}
      >
        <IdBox value={v.display_id} lookup={n.displays} onChange={(x) => set("display_id", x)} />
      </FieldRow>
    </Wizard>
  );
}
