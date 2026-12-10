// The item editor as data: its tabs, sections and fields (editor/spec.ts says what each part
// means), with what blocks Save and what follows an edit.

import { float, followPair, fromWire, int, rows, rowsMut, setFloat, setInt, text } from "../../data/record";
import { Translations } from "../../editor/translations";
import { SlotsBox } from "../../editor/slots";
import type { EditorSpec, Loaded } from "../../editor/spec";
import { Choice, IdBox, MoneyBox, NumberBox, Tags, options } from "../../kit/boxes";
import { FieldRow } from "../../kit/layout";
import { listsAttachment } from "../../lists/attached";
import { lockAttachment } from "../../lists/lock";
import { PAGES_HELP, PagesBox, pagesAttachment } from "../../lists/pages";
import { scriptsAttachment } from "../../lists/scripts";
import { SuffixesBox } from "../../lists/suffixes";
import { textsAttachment } from "../../lists/text";
import { ComesFrom, Contents } from "./contents";
import { SoundButton, WhoCanUse } from "./general";
import { DAMAGE_N, Extra, host, isWeapon, LOCALES, Names, RC, row, setRow, State, T } from "./shared";
import { DAMAGE, PerSecond, SPELLS, STATS, UseLines } from "./stats";
import { ItemTip } from "./tooltip";
import { WORN_HELP, wornLook, WornPreview } from "./worn";
import { NewItem } from "./wizard";

export const money = (col: string) => (c: RC) => (
  <MoneyBox value={int(c.row, col)} max={c.loaded.record.limits[`${T}.${col}`]?.[1]} onChange={(v) => c.setRow((r) => setInt(r, col, v))} />
);

export function spec(n: Names, st: State): Omit<EditorSpec<Extra>, "key"> {
  const t = n.t;
  return {
    title: "Item editor",
    noun: "item",
    plural: "items",
    patches: { table: T, effective: (l) => l.effective ?? 0 },
    attachments: [listsAttachment<Extra>("item"), lockAttachment<Extra>("item", "lock_id"), pagesAttachment<Extra>("item", "page_text"), scriptsAttachment<Extra>(), textsAttachment<Extra>()],
    canDelete: true,
    newHover: "Make an item step by step (starting from the one open)",
    tabs: [
      {
        name: "General",
        sections: [
          {
            title: "General",
            table: T,
            aside: (c) => (
              <div className="item-aside">
                <ItemTip c={c} n={n} st={st} />
                <WornPreview c={c} n={n} />
              </div>
            ),
            fields: [
              { kind: "text", col: "name", label: "Name", help: "What players see in bags, tooltips, chat links and loot windows. It shows in the colour of its quality." },
              {
                kind: "choice",
                col: "quality",
                label: "Quality",
                help: "Poor (grey), Common (white), Uncommon (green), Rare (blue), Epic (purple), Legendary (orange) or Artifact. It colours the name, sets the group loot threshold it rolls under, and decides what disenchanting gives (only Uncommon and better can be disenchanted).",
                options: n.qualities,
              },
              {
                kind: "custom",
                label: "Kind",
                help: "Its class and subclass (Weapon › Sword, Armor › Plate, Consumable › Potion …). The game uses it for the tooltip's type line, for which weapon and armour skills a player needs to use it, and for the auction house's categories.",
                draw: (c) => {
                  const cl = int(c.row, "class");
                  const subs = n.subs(cl);
                  return (
                    <span className="row wrap">
                      <Choice
                        value={cl}
                        options={n.classOptions}
                        onChange={(v) =>
                          v !== cl &&
                          c.setRow((r) => {
                            setInt(r, "class", v);
                            setInt(r, "subclass", n.subs(v)[0]?.value ?? 0);
                          })
                        }
                      />
                      {subs.length > 1 && <Choice value={int(c.row, "subclass")} options={subs} onChange={(v) => c.setRow((r) => setInt(r, "subclass", v))} />}
                    </span>
                  );
                },
              },
              {
                kind: "choice",
                col: "inventory_type",
                label: "Worn in",
                help: 'Where it\'s worn or held (Head, Chest, One-hand, Two-hand, Ranged, Bag …). "Non-equippable" for anything that isn\'t worn. One-hand, Main hand and Off hand also decide which hands a weapon can go in.',
                options: options(t.slots),
              },
              {
                kind: "id",
                col: "display_id",
                label: "Model",
                help: "Its look: the icon in bags and, for things that are worn or held, the model on the character (an ItemDisplayInfo.dbc id). The name after the box is the icon file and the first item using the same look.",
                lookup: n.displays,
              },
              { kind: "int", col: "item_level", label: "Item level", help: "How powerful it is, used by the server for disenchanting results and random suffix stats, and by forge's damage Suggest. The 1.12 tooltip doesn't show it." },
              { kind: "int", col: "required_level", label: "Required level", help: "The level a player needs to equip or use it. 0 = any level." },
              {
                kind: "custom",
                label: "Buy price",
                help: 'What a vendor charges for it (for a whole lot when "Sold in lots of" is more than 1). Friendly reputation and better lower it, as in the game.',
                draw: money("buy_price"),
              },
              { kind: "custom", label: "Sell price", help: "What a vendor pays a player for it. 0 = vendors won't buy it.", draw: money("sell_price") },
              {
                kind: "choice",
                col: "bonding",
                label: "Binds",
                help: "When it becomes soulbound (can't be traded): when picked up, when equipped, when used, or as a quest item. Quest items are also soulbound.",
                options: options(t.bonding),
              },
              { kind: "int", col: "stackable", label: "Stacks to", help: "How many fit in one bag slot. 1 = each takes its own slot." },
              { kind: "text", col: "description", label: "Description", help: "The yellow line in quotes at the bottom of its tooltip. Empty = none." },
              {
                kind: "custom",
                label: "Flags",
                help: t.flag_help,
                draw: (c) => <Tags value={int(c.row, "flags")} bits={t.flags} onChange={(v) => c.setRow((r) => setInt(r, "flags", v))} />,
              },
              {
                kind: "custom",
                label: "Equipment sound",
                help: "The sounds it makes while equipped, picked by what it's made of: a weapon's or shield's sound when drawn and put away (metal or wood), whether its hits ring as metal, and, for chest armor, the rustle of walking in it (chain, plate and leather; cloth is silent). ▶ plays it. Only equipped items make these sounds: for an item that isn't worn (Worn in: Not equipped) it's greyed out. Picking it up and putting it down sound by its model, not this.",
                draw: (c) => (
                  <span className="row">
                    <Choice
                      value={int(c.row, "material")}
                      options={options(t.materials)}
                      disabled={int(c.row, "inventory_type") === 0}
                      onChange={(v) => c.setRow((r) => setInt(r, "material", v))}
                    />
                    <SoundButton r={c.row} />
                  </span>
                ),
              },
              {
                kind: "int",
                col: "buy_count",
                rare: true,
                label: "Sold in lots of",
                help: "How many a vendor hands over per purchase (arrows come 200 at a time). The buy price is for the whole lot.",
              },
              {
                kind: "int",
                col: "max_count",
                rare: true,
                label: "Unique",
                help: 'How many of it one character may carry at once. 0 = no limit; 1 = the tooltip says "Unique"; more = "Unique (N)". Looting, buying or a quest reward fails once a player has that many.',
                note: (c) => {
                  const m = int(c.row, "max_count");
                  return m <= 0 ? "no limit" : m === 1 ? '"Unique"' : `"Unique (${m})"`;
                },
              },
              { kind: "int", col: "duration", rare: true, label: "Lasts", help: "Seconds until it vanishes from the player's bags. 0 = it lasts for ever.", note: () => "s" },
              {
                kind: "custom",
                rare: true,
                label: "Server flags",
                help: "Flags only the server reads. Mail stationery: it can be used as a letter's background. Drops whatever the quest status: a quest drop that drops even for players not on the quest. Not obtainable: kept out of loot and vendors (a test or removed item).",
                draw: (c) => <Tags value={int(c.row, "extra_flags")} bits={t.extra_flags} onChange={(v) => c.setRow((r) => setInt(r, "extra_flags", v))} />,
              },
            ],
            after: (c) => <WhoCanUse c={c} n={n} st={st} />,
            find: ["Who can use it"],
          },
          {
            title: "Translations",
            help: "Its name and description in the other clients' languages",
            before: (c) => <Translations c={c} table={LOCALES} fields={[["name", "Name", "Its name in the picked language, for players whose client uses it. Empty = the English name."], ["description", "Description", "Its description in the picked language. Empty = the English one."]]} />,
            find: ["Translations"],
          },
        ],
      },
      {
        name: "Stats",
        sections: [
          {
            title: "Weapon",
            table: T,
            when: isWeapon,
            before: (c) => {
              const ref = c.rowOf(T);
              if (!ref) return null;
              const rc: RC = {
                ...c,
                table: T,
                row: ref.row,
                setRow: (fn) => setRow(c, fn),
              };
              return (
                <>
                  <div className="grid">
                    <FieldRow name="Speed" help="Seconds between its swings or shots. Faster weapons hit more often for less; the damage per second stays the same.">
                      <NumberBox decimal value={int(ref.row, "delay") / 1000} min={0} max={65} onChange={(v) => setRow(c, (r) => setInt(r, "delay", Math.round(v * 1000)))} />
                      <span>s</span>
                    </FieldRow>
                  </div>
                  <SlotsBox
                    s={DAMAGE}
                    c={rc}
                    cells={(k) => {
                      const [lo, hi] = [float(ref.row, `dmg_min${k}`), float(ref.row, `dmg_max${k}`)];
                      return [
                        <span className="row" key="d">
                          <NumberBox decimal value={lo} onChange={(v) => rc.setRow((r) => setFloat(r, `dmg_min${k}`, v))} />–
                          <NumberBox decimal value={hi} onChange={(v) => rc.setRow((r) => setFloat(r, `dmg_max${k}`, v))} />
                        </span>,
                        <Choice key="s" value={int(ref.row, `dmg_type${k}`)} options={options(t.schools)} onChange={(v) => rc.setRow((r) => setInt(r, `dmg_type${k}`, v))} />,
                      ];
                    }}
                  />
                </>
              );
            },
            fields: [
              {
                kind: "custom",
                label: "Per second",
                help: "Its damage per second: the average hit of all its damage ranges divided by its speed. Amber Unusual: more than 10% off what Blizzard's weapons of its quality, hand and item level do. Suggest sets the first damage range to Blizzard's usual at its speed (hover it for the numbers); the other ranges stay.",
                draw: (c) => <PerSecond c={c} />,
              },
              {
                kind: "choice",
                col: "ammo_type",
                label: "Fires",
                help: "For bows, guns and crossbows: the ammo it fires (arrows or bullets). For ammo itself: what kind it is.",
                options: options(t.ammo),
              },
              {
                kind: "choice",
                col: "sheath",
                label: "Carried",
                help: "How the model carries it when it isn't drawn: on the back, at the hip, a shield on the back.",
                options: options(t.sheaths),
              },
              {
                kind: "decimal",
                col: "range_mod",
                rare: true,
                label: "Range bonus",
                help: "Raises a ranged weapon's range by this percentage. Blizzard's bows and guns leave it at 0 or 100.",
                note: () => "%",
              },
            ],
            find: ["Speed", "Damage"],
          },
          {
            title: "Defence",
            table: T,
            fields: [
              { kind: "int", col: "armor", label: "Armor", help: "Armor it adds when worn: it lowers the physical damage the wearer takes." },
              { kind: "int", col: "block", label: "Block", help: "For shields: how much damage a successful block stops." },
              { kind: "int", col: "holy_res", rare: true, label: "Holy resistance", help: "Holy resistance it adds when worn." },
              ...(
                [
                  ["fire_res", "Fire resistance", "fire"],
                  ["nature_res", "Nature resistance", "nature"],
                  ["frost_res", "Frost resistance", "frost"],
                  ["shadow_res", "Shadow resistance", "shadow"],
                  ["arcane_res", "Arcane resistance", "arcane"],
                ] as const
              ).map(([col, label, school]) => ({
                kind: "int" as const,
                col,
                rare: true,
                label,
                help: `${label[0] + label.slice(1)} it adds when worn: less ${school} damage taken, and ${school} spells resisted more often.`,
              })),
            ],
          },
          {
            title: "Stat bonuses",
            table: T,
            before: (c) => {
              const ref = c.rowOf(T);
              if (!ref) return null;
              const rc: RC = { ...c, table: T, row: ref.row, setRow: (fn) => setRow(c, fn) };
              return (
                <>
                  <SlotsBox
                    s={STATS}
                    c={rc}
                    fill={(r, k) => {
                      // Stamina +1 to start with: both can be changed in the row.
                      setInt(r, `stat_type${k}`, t.stats[0]?.[0] ?? 0);
                      setInt(r, `stat_value${k}`, 1);
                    }}
                    cells={(k) => {
                      const lim = c.loaded.record.limits[`${T}.stat_value${k}`] ?? [-32768, 32767];
                      return [
                        <NumberBox key="v" value={int(ref.row, `stat_value${k}`)} min={lim[0]} max={lim[1]} onChange={(v) => rc.setRow((r) => setInt(r, `stat_value${k}`, v))} />,
                        <Choice key="s" value={int(ref.row, `stat_type${k}`)} options={options(t.stats)} onChange={(v) => rc.setRow((r) => setInt(r, `stat_type${k}`, v))} />,
                      ];
                    }}
                  />
                  <SuffixesBox h={host(c, n, st)} row={ref.row} suffixes={st.dbc.suffixes} setColumn={(id) => rc.setRow((r) => setInt(r, "random_property", id))} />
                </>
              );
            },
            find: ["Random suffix"],
          },
        ],
      },
      {
        name: "Spells",
        sections: [
          {
            title: "Spells",
            before: (c) => {
              const ref = c.rowOf(T);
              if (!ref) return null;
              const rc: RC = { ...c, table: T, row: ref.row, setRow: (fn) => setRow(c, fn) };
              const d = c.rec.defaults[T] ?? {};
              return (
                <SlotsBox
                  s={SPELLS}
                  c={rc}
                  cells={(k) => {
                    const col = (x: string) => `${x}_${k}`;
                    const trigger = int(ref.row, col("spelltrigger"));
                    const useCols = ["spellcharges", "spellcooldown", "spellcategory", "spellcategorycooldown"];
                    const set = useCols.some((x) => int(ref.row, col(x)) !== int(d, col(x)));
                    return [
                      <IdBox key="s" value={int(ref.row, col("spellid"))} lookup={st.dbc.spells} onChange={(v) => rc.setRow((r) => setInt(r, col("spellid"), v))} />,
                      <span key="w" className="col">
                        <Choice value={trigger} options={options(t.triggers)} onChange={(v) => rc.setRow((r) => setInt(r, col("spelltrigger"), v))} />
                        {trigger === 2 && (
                          <span className="row">
                            <NumberBox decimal value={float(ref.row, col("spellppmrate"))} min={0} onChange={(v) => rc.setRow((r) => setFloat(r, col("spellppmrate"), v))} />
                            times a minute
                          </span>
                        )}
                      </span>,
                      trigger === 0 || set ? <UseLines key="u" c={rc} k={k} n={n} /> : <span key="u" className="weak">—</span>,
                    ];
                  }}
                />
              );
            },
            find: ["Uses", "Cooldown", "Shares a cooldown with"],
          },
        ],
      },
      {
        name: "Contents",
        sections: [
          {
            title: "Contents",
            help: "What opening it gives (a bag of goodies, a lockbox, a clam) and what disenchanting it gives.",
            before: (c) => <Contents c={c} n={n} st={st} />,
            find: ["Money inside", "Lock", "Opens into", "Disenchants into"],
          },
        ],
      },
      {
        name: "More",
        sections: [
          {
            title: "More",
            table: T,
            fields: [
              {
                kind: "custom",
                label: "Starts quest",
                help: 'Right-clicking the item offers this quest (its tooltip says "This Item Begins a Quest"). 0 = none.',
                draw: (c) => {
                  const q = int(c.row, "start_quest");
                  return (
                    <span className="row">
                      <IdBox value={q} lookup={st.quests} onChange={(v) => c.setRow((r) => setInt(r, "start_quest", v))} />
                    </span>
                  );
                },
              },
              {
                kind: "custom",
                label: "Set",
                help: "The item set it belongs to: wearing several pieces of the set gives its bonuses. Saving also adds it to that set's pieces (at the end; their order is set in the item set editor) and takes it out of the set it was in. 0 = none.",
                draw: (c) => (
                  <span className="row">
                    <IdBox
                      value={int(c.row, "set_id")}
                      lookup={st.dbc.itemSets}
                      onChange={(v) => c.setRow((r) => setInt(r, "set_id", v))}
                      newWith={{ piece: c.loaded.id }}
                    />
                  </span>
                ),
              },
              {
                kind: "int",
                col: "max_durability",
                label: "Durability",
                help: "How much wear it takes before it breaks; it loses some on death and in combat, and repairs cost more the higher it is. 0 = it never wears out.",
              },
              {
                kind: "custom",
                label: "Bag slots",
                help: "For bags: how many slots it has, and what it may hold (any item, or only arrows, bullets, soul shards, herbs, enchanting materials …). 0 = not a bag.",
                draw: (c) => {
                  const lim = c.loaded.record.limits[`${T}.container_slots`] ?? [0, 255];
                  return (
                    <span className="row">
                      <NumberBox value={int(c.row, "container_slots")} min={lim[0]} max={lim[1]} onChange={(v) => c.setRow((r) => setInt(r, "container_slots", v))} />
                      for
                      <Choice value={int(c.row, "bag_family")} options={options(t.bag_families)} onChange={(v) => c.setRow((r) => setInt(r, "bag_family", v))} />
                    </span>
                  );
                },
              },
              {
                kind: "choice",
                col: "food_type",
                label: "Pet food",
                help: "What a hunter's pet eats it as (meat, fish, cheese, bread, fungus, fruit, raw meat, raw fish). None = pets won't eat it.",
                options: options(t.foods),
              },
            ],
          },
          {
            title: "Text",
            help: "What it shows when read (letters, books, notes): its pages, and what they're drawn on.",
            table: T,
            fields: [
              {
                kind: "choice",
                col: "page_material",
                label: "Drawn on",
                help: "The background its pages are drawn on when read (parchment, stone, marble …).",
                options: options(t.page_materials),
              },
            ],
            after: (c) => {
              const r = row(c);
              if (!r) return null;
              return (
                <PagesBox
                  c={c}
                  me={{ kind: "item", id: c.loaded.id }}
                  name={text(r, "name")}
                  row={r}
                  column="page_text"
                  setColumn={(id) => setRow(c, (x) => setInt(x, "page_text", id))}
                  help={PAGES_HELP}
                />
              );
            },
            find: ["Text"],
          },
        ],
      },
      {
        name: "Comes from",
        sections: [
          {
            title: "Where it comes from",
            help: "Read when the item opened. Loot, vendor lists and quests are edited in their own editors.",
            before: (c) => <ComesFrom c={c} st={st} />,
            find: ["Where it comes from"],
          },
        ],
      },
      {
        name: "Advanced",
        advanced: [
          {
            table: T,
            title: "Every column",
            fixed: ["entry", "patch"],
            money: ["buy_price", "sell_price", "min_money_loot", "max_money_loot"],
          },
        ],
      },
    ],

    parse: (raw): Loaded<Extra> => ({ ...raw, record: fromWire(raw.record) }),
    name: (c) => text(row(c) ?? {}, "name"),
    preview: { help: WORN_HELP, inline: true, look: (c) => wornLook(c, n) },
    color: (c) => n.quality.get(int(row(c) ?? {}, "quality"))?.color,
    summary: (c) => {
      const r = row(c);
      if (!r) return [];
      const q = n.quality.get(int(r, "quality"))?.name ?? "?";
      const out = [{ text: `${q} ${n.kindShort(int(r, "class"), int(r, "subclass")).toLowerCase()}`, tab: "General" }];
      const slot = int(r, "inventory_type");
      if (slot !== 0) out.push({ text: n.slotName(slot), tab: "General" });
      const need = int(r, "required_level");
      if (need > 0) out.push({ text: `Level ${need}`, tab: "General" });
      else if (int(r, "item_level") > 0) out.push({ text: `Item level ${int(r, "item_level")}`, tab: "General" });
      return out;
    },
    blocker: (c) => {
      const r = row(c);
      if (!r) return null;
      if (text(r, "name").trim() === "") return "It needs a name";
      if (int(r, "display_id") === 0) return "It needs a model (a display under General)";
      return null;
    },
    // When a box is left: each damage range's least never above its most (the box edited wins).
    settle: (before, after) => {
      const was = rows(before, T);
      rowsMut(after, T).forEach((r, i) => {
        for (let k = 1; k <= DAMAGE_N; k++) followPair(was[i], r, `dmg_min${k}`, `dmg_max${k}`, true);
      });
    },
    label: (c) => `Edit item ${text(row(c) ?? {}, "name")} (${c.loaded.id})`,
    wizard: (p) => <NewItem {...p} n={n} />,
  };
}
