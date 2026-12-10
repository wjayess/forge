// The creature editor as data: its tabs, sections and fields (editor/spec.ts says what each
// part means), with what blocks Save and what follows an edit.

import { float, followPair, fromWire, int, RecordData, rows, rowsMut, setFloat, setInt, setText, text } from "../../data/record";
import { FactionBox, Seconds } from "../../editor/fields";
import type { EditorSpec, Loaded, SectionSpec } from "../../editor/spec";
import { Translations } from "../../editor/translations";
import { Check, Choice, IdBox, MoneyBox, NumberBox, Option, Tags, options } from "../../kit/boxes";
import { AiEventsBox } from "../../lists/ai";
import { GossipBox } from "../../lists/gossip";
import { listsAttachment } from "../../lists/attached";
import { LootBox } from "../../lists/loot";
import { scriptsAttachment } from "../../lists/scripts";
import { textsAttachment } from "../../lists/text";
import { SpellListBox } from "../../lists/spells";
import { SELLS, TEACHES, TradeBox } from "../../lists/trade";
import { WeaponsBox } from "../../lists/weapons";
import { ARMOR, DAMAGE, followUsual, HEALTH, MANA, StatRow } from "./combat";
import { DROPS, Reputation } from "./drops";
import { Displays } from "./general";
import { NpcFlags, Quests, Trains } from "./interactions";
import { CreaturePreview, looks, PREVIEW_HELP } from "./preview";
import { AIS, CLASS_HELP, CLASSES, classProblem, Extra, FAMILIES, host, INHABIT, isElite, killXp, levels, LOCALES, MECHANIC_BITS, MOVEMENT, displayFrom, Names, RANKS, row, SCHOOL_BITS, SCHOOLS, setRow, State, T, TYPES } from "./shared";
import { NewCreature } from "./wizard";

export function spec(n: Names, st: State): Omit<EditorSpec<Extra>, "key"> {
  void n;
  const general: SectionSpec<Extra> = {
    title: "General",
    table: T,
    aside: (c) => <CreaturePreview c={c} />,
    fields: [
      { kind: "text", col: "name", label: "Name", help: "Shown over its head, on the target frame and in chat when it speaks." },
      { kind: "text", col: "subname", label: "Subname", help: "The line in angle brackets under its name, such as <Weapon Merchant> or <Stormwind Guard>. Empty = none." },
      {
        kind: "custom",
        label: "Level",
        help: "Each spawn gets a level picked at random in this range (the same number twice = always that level). Its health, damage, armor and mana come from its class at that level, times the multipliers under Combat.",
        draw: (c) => (
          <span className="row">
            <NumberBox value={int(c.row, "level_min")} min={1} max={255} onChange={(v) => c.setRow((r) => setInt(r, "level_min", v))} />
            to
            <NumberBox value={int(c.row, "level_max")} min={1} max={255} onChange={(v) => c.setRow((r) => setInt(r, "level_max", v))} />
          </span>
        ),
      },
      {
        kind: "custom",
        label: "Faction",
        help: "Its faction template (FactionTemplate.dbc): whom it's friendly, neutral or hostile to, and so the colour of its name. The word beside it is how players see it: Hostile attacks both sides, Unfriendly and Neutral are that to both, Friendly is friendly to at least one side (green in the world).",
        draw: (c) => <FactionBox c={c} factions={st.factions} />,
      },
      { kind: "choice", col: "rank", label: "Rank", help: "Normal; Elite (gold dragon on the portrait, double kill XP); Rare elite (silver dragon, elite); Boss (a skull instead of a level, elite); Rare (silver dragon, normal XP).", options: options(RANKS) },
      { kind: "choice", col: "type", label: "Creature type", help: "Beast, Humanoid, Undead and so on. Spells and abilities check it (Hibernate takes beasts, Shackle Undead undead, Polymorph humanoids and beasts), as do hunters' tracking and skinning (beasts).", options: options(TYPES) },
      { kind: "choice", col: "pet_family", label: "Beast family", help: "For beasts: its family (Wolf, Cat, Bear …), which decides whether hunters can tame it and which abilities it can learn as a pet. None for everything else.", options: options(FAMILIES) },
      {
        kind: "custom",
        label: "Class",
        help: CLASS_HELP,
        draw: (c) => {
          const k = int(c.row, "unit_class");
          const bad = classProblem(k);
          return (
            <span className="row">
              <Choice value={k} options={bad ? [...options(CLASSES), { value: k, label: k === 0 ? "None" : `Class ${k}`, off: "The server won't start with it" }] : options(CLASSES)} onChange={(v) => c.setRow((r) => setInt(r, "unit_class", v))} />
              {bad && <span className="red">{bad}</span>}
            </span>
          );
        },
      },
      {
        kind: "custom",
        label: "Civilian",
        help: "Killing it as a player of the other side is a dishonorable kill (it costs honor). Civilians also don't attack players on sight.",
        draw: (c) => <Check value={int(c.row, "civilian") !== 0} onChange={(on) => c.setRow((r) => setInt(r, "civilian", on ? 1 : 0))} />,
      },
      {
        kind: "custom",
        label: "Racial leader",
        help: "A racial leader (Thrall, Magni …): killing it gives the other side's players the racial leader honor reward.",
        draw: (c) => <Check value={int(c.row, "racial_leader") !== 0} onChange={(on) => c.setRow((r) => setInt(r, "racial_leader", on ? 1 : 0))} />,
      },
    ],
  };

  return {
    title: "Creature editor",
    noun: "creature",
    plural: "creatures",
    patches: { table: T, effective: (l) => l.effective ?? 0 },
    attachments: [listsAttachment<Extra>("creature"), scriptsAttachment<Extra>(), textsAttachment<Extra>()],
    canDelete: true,
    spawns: "creature",
    newHover: "Make a creature step by step",
    tabs: [
      {
        name: "General",
        sections: [
          general,
          {
            title: "Display",
            table: T,
            before: (c) => <Displays c={c} st={st} />,
            fields: [
              {
                kind: "custom",
                label: "Rides",
                help: "A mount it sits on (a creature display: a horse, a wolf, a kodo …). 0 = it's on foot.",
                draw: (c) => {
                  const m = int(c.row, "mount_display_id");
                  return (
                    <span className="row">
                      <IdBox value={m} lookup={st.displays.lookup} openWith={displayFrom(c, "mount_display_id")} onChange={(v) => c.setRow((r) => setInt(r, "mount_display_id", v))} />
                    </span>
                  );
                },
              },
            ],
            find: ["Displays"],
          },
          {
            title: "Translations",
            help: "Its name and subname in the other clients' languages: pick a language, then type. Empty = the English text.",
            before: (c) => (
              <Translations
                c={c}
                table={LOCALES}
                fields={[
                  ["name", "Name", "Its name in the picked language. Empty = the English name."],
                  ["subname", "Subname", "Its subname in the picked language. Empty = the English one."],
                ]}
              />
            ),
            find: ["Translations"],
          },
        ],
      },
      {
        name: "Combat",
        sections: [
          {
            title: "Combat",
            table: T,
            fields: [
              {
                kind: "custom",
                label: "Health multiplier",
                help: "What its class has at its level, times this, is the health it has in game (the number after it). Usual is Blizzard's for its rank and level: 1 for normal and rare creatures up to level 20, rising to 1.35 at 60; 3 for elites; 300 for racial leaders. The other lines are the values Blizzard most often gave by hand. Custom shows a box for a multiplier of its own; bosses were each set by hand, so they have only Custom. A value on Usual follows when its level, rank or Racial leader changes.",
                draw: (c) => <StatRow c={c} st={st} stat={HEALTH} />,
              },
              {
                kind: "custom",
                label: "Damage multiplier",
                help: "Its class's average melee hit at its level, times this, is its own average hit (after it). A hit lands between average × (1 − variance) and average × (1 + variance) (Other › Damage variance), and per second is by its attack speed. An off-hand hit does half; a ranged shot is worked out the same way from the class's ranged damage. Suggest sets Blizzard's usual for its rank and level: 1 for normal and rare creatures; for elites 1.7 up to level 37, rising to 5 at 60; 15 for racial leaders; bosses were each set by hand. A value on the usual follows when its level, rank or Racial leader changes.",
                draw: (c) => <StatRow c={c} st={st} stat={DAMAGE} />,
              },
              {
                kind: "custom",
                label: "Armor multiplier",
                help: "What its class has at its level, times this, is the armor it has in game (the number after it). Armor lowers the physical damage it takes.",
                draw: (c) => <StatRow c={c} st={st} stat={ARMOR} />,
              },
              {
                kind: "custom",
                label: "Mana multiplier",
                help: "What its class has at its level, times this, is the mana it has in game (the number after it). Only Paladins and Mages have mana.",
                draw: (c) => <StatRow c={c} st={st} stat={MANA} />,
              },
              { kind: "choice", col: "damage_school", label: "Damage school", help: "The kind of damage its melee hits do: physical (lowered by armor) or a magic school (lowered by that resistance).", options: options(SCHOOLS) },
              {
                kind: "custom",
                label: "Attack speed",
                help: "Seconds between its melee swings, and between its ranged shots. Its damage per hit doesn't change with it.",
                draw: (c) => (
                  <span className="row">
                    <Seconds c={c} col="base_attack_time" />
                    s, ranged
                    <Seconds c={c} col="ranged_attack_time" />
                    s
                  </span>
                ),
              },
              { kind: "decimal", col: "damage_variance", rare: true, label: "Damage variance", help: "How far its hits spread: each lands between average × (1 − this) and average × (1 + this). Nearly every creature has 0.14." },
              {
                kind: "decimal",
                col: "xp_multiplier",
                rare: true,
                label: "Experience ×",
                help: "Kill XP is worked out by the server at each kill (VMaNGOS Formulas.h): player level × 5 + 45, plus 5% per level the creature is above the player (up to +20%), less as it turns grey; ×2 for an elite, ×2.5 for an elite in a 5-man dungeon; then × this multiplier and the server's XP rate. 0 = no XP. The number after the box is what a player of its own level gets.",
                note: (c) => {
                  const [lo, hi] = [Math.max(1, int(c.row, "level_min")), Math.max(1, int(c.row, "level_max"))];
                  const [rank, mult] = [int(c.row, "rank"), float(c.row, "xp_multiplier")];
                  let t = hi > lo ? `= ${killXp(lo, rank, mult, false)}–${killXp(hi, rank, mult, false)} XP to a player of its level` : `= ${killXp(lo, rank, mult, false)} XP to a player of its level`;
                  if (isElite(rank)) t += ` (${killXp(lo, rank, mult, true)} in a 5-man dungeon)`;
                  return <span className="weak">{t}</span>;
                },
              },
              {
                kind: "custom",
                rare: true,
                label: "Resistances",
                help: "Its resistance to each magic school: less damage taken from that school, and its spells resisted more often.",
                draw: (c) => (
                  <span className="row wrap">
                    {(["holy", "fire", "nature", "frost", "shadow", "arcane"] as const).map((s) => (
                      <span className="row nowrap" key={s}>
                        {s}
                        <NumberBox value={int(c.row, `${s}_res`)} min={-32768} max={32767} onChange={(v) => c.setRow((r) => setInt(r, `${s}_res`, v))} />
                      </span>
                    ))}
                  </span>
                ),
              },
              {
                kind: "custom",
                rare: true,
                label: "Immune to schools",
                help: "Schools of magic that can't hurt or affect it at all.",
                draw: (c) => <Tags value={int(c.row, "school_immune_mask")} bits={SCHOOL_BITS} onChange={(v) => c.setRow((r) => setInt(r, "school_immune_mask", v))} />,
              },
              {
                kind: "custom",
                rare: true,
                label: "Immune to",
                help: "Effects that never work on it: stuns, fear, roots, slows, silences, polymorph and so on. Bosses are usually immune to most.",
                draw: (c) => <Tags value={int(c.row, "mechanic_immune_mask")} bits={MECHANIC_BITS} onChange={(v) => c.setRow((r) => setInt(r, "mechanic_immune_mask", v))} />,
              },
              { kind: "id", col: "pet_spell_list_id", lookup: st.dbc.petSpells, rare: true, label: "Pet spell list", help: "When it's a player's pet (tamed, summoned or charmed): the spells on its pet bar (a CreatureSpellData.dbc id), named by them. 0 = none." },
              { kind: "id", col: "spawn_spell_id", rare: true, label: "Casts on spawn", help: "A spell it casts on itself as it spawns (a visual, a shield, a stealth). 0 = none.", lookup: st.dbc.spells },
              { kind: "id", col: "totem_spell_id", rare: true, label: "Totem spell", help: "For a totem: the spell the totem casts when placed. 0 = none.", lookup: st.dbc.spells },
              { kind: "text", col: "auras", rare: true, label: "Auras", help: "Spells it always has on it (an aura of light, a permanent buff), as spell ids separated by spaces. Empty = none." },
            ],
            after: (c) => {
              const r = row(c);
              if (!r) return null;
              return (
                <>
                  <WeaponsBox h={host(c, st)} row={r} setColumn={(id) => setRow(c, (x) => setInt(x, "equipment_id", id))} />
                  <SpellListBox h={host(c, st)} row={r} setColumn={(id) => setRow(c, (x) => setInt(x, "spell_list_id", id))} spells={st.dbc.spells} />
                </>
              );
            },
            find: ["Weapons", "Spell list"],
          },
        ],
      },
      {
        name: "Drops",
        sections: [
          {
            title: "Drops",
            table: T,
            before: (c) => {
              const r = row(c);
              if (!r) return null;
              const h = host(c, st);
              return DROPS.map(([kind, col, title, help]) => (
                <LootBox key={kind} h={kind === "loot" ? h : { ...h, rank: undefined }} kind={kind} column={col} title={title} help={help} row={r} setColumn={(id) => setRow(c, (x) => setInt(x, col, id))} />
              ));
            },
            fields: [
              {
                kind: "custom",
                label: "Money",
                help: "Money its corpse drops, picked at random between the two amounts. 0 = none.",
                draw: (c) => {
                  const max = (k: string) => c.loaded.record.limits[`${T}.${k}`]?.[1];
                  return (
                    <span className="row wrap">
                      <MoneyBox value={int(c.row, "gold_min")} max={max("gold_min")} onChange={(v) => c.setRow((r) => setInt(r, "gold_min", v))} />
                      to
                      <MoneyBox value={int(c.row, "gold_max")} max={max("gold_max")} onChange={(v) => c.setRow((r) => setInt(r, "gold_max", v))} />
                    </span>
                  );
                },
              },
            ],
            after: (c) => <Reputation c={c} st={st} />,
            find: DROPS.map((d) => d[2]).concat(["Reputation on kill"]),
          },
        ],
      },
      {
        name: "Interactions",
        sections: [
          {
            title: "Interactions",
            before: (c) => {
              const r = row(c);
              if (!r) return null;
              const h = host(c, st);
              const names = { spells: st.dbc.spells, skills: st.dbc.skills };
              return (
                <>
                  <NpcFlags c={c} />
                  <TradeBox h={h} t={SELLS} row={r} setRow={(fn) => setRow(c, fn)} names={names} />
                  <TradeBox h={h} t={TEACHES} row={r} setRow={(fn) => setRow(c, fn)} names={names} top={<Trains c={c} st={st} />} />
                </>
              );
            },
            find: ["NPC flags", "Sells", "Teaches", "Trains", "Trains class", "Trains race", "Needs spell"],
          },
          {
            title: "Gossip",
            when: (c) => {
              const r = row(c);
              return !!r && ((int(r, "npc_flags") & 0x1) !== 0 || int(r, "gossip_menu_id") !== 0);
            },
            before: (c) => {
              const r = row(c);
              return r ? <GossipBox h={host(c, st)} column="gossip_menu_id" row={r} setColumn={(id) => setRow(c, (x) => setInt(x, "gossip_menu_id", id))} /> : null;
            },
            find: ["Gossip"],
          },
          {
            title: "Quests",
            help: "Who starts and ends a quest is changed in the quest editor.",
            before: (c) => <Quests c={c} st={st} />,
            find: ["Starts quests", "Ends quests", "Quest objectives"],
          },
        ],
      },
      {
        name: "Behaviour",
        sections: [
          {
            title: "Behaviour",
            table: T,
            fields: [
              { kind: "choice", col: "movement_type", label: "Spawns", help: "How new spawns of it move: stand still, wander about their spawn point, or follow their waypoints. Each spawn keeps its own setting once placed.", options: options(MOVEMENT) },
              {
                kind: "custom",
                label: "Speed",
                help: "How fast it walks and runs, as multipliers (1 = the usual walking or running speed).",
                draw: (c) => (
                  <span className="row">
                    walk
                    <NumberBox decimal value={float(c.row, "speed_walk")} onChange={(v) => c.setRow((r) => setFloat(r, "speed_walk", v))} />
                    run
                    <NumberBox decimal value={float(c.row, "speed_run")} onChange={(v) => c.setRow((r) => setFloat(r, "speed_run", v))} />
                  </span>
                ),
              },
              {
                kind: "custom",
                label: "Lives on",
                help: "Where it can go: on the ground, in water, in the air. A creature can't chase players anywhere else; it gives up and goes back instead.",
                draw: (c) => <Tags value={int(c.row, "inhabit_type")} bits={INHABIT} onChange={(v) => c.setRow((r) => setInt(r, "inhabit_type", v))} />,
              },
              { kind: "decimal", col: "detection_range", label: "Aggro range", help: "How close a hostile player must come before it attacks (in yards). 0 = it never starts a fight.", note: () => <span>yd</span> },
              {
                kind: "custom",
                label: "AI",
                help: "What drives it in combat. Default: the server picks (most creatures melee and cast their spell list). EventAI: runs its AI events. GuardAI: city guards. NullAI: does nothing. TotemAI: totems. BasicAI: plain melee.",
                draw: (c) => {
                  const now = text(c.row, "ai_name");
                  const known = AIS.findIndex(([n]) => n === now);
                  const options: Option[] = AIS.map(([, label], i) => ({ value: i, label }));
                  if (known < 0) options.push({ value: AIS.length, label: now });
                  return <Choice value={known < 0 ? AIS.length : known} options={options} onChange={(i) => i < AIS.length && c.setRow((r) => setText(r, "ai_name", AIS[i][0]))} />;
                },
              },
              { kind: "decimal", col: "call_for_help_range", rare: true, label: "Calls for help", help: "When it's attacked, friends of its faction within this many yards join in. 0 = it never calls.", note: () => <span>yd</span> },
              { kind: "decimal", col: "leash_range", rare: true, label: "Leash range", help: "How far it chases from where it started fighting before giving up and running home (in yards). 0 = the server's default.", note: () => <span>yd</span> },
              { kind: "text", col: "script_name", rare: true, label: "Script", help: "The name of a C++ script compiled into the server (VMaNGOS' scripts) that takes it over. Empty = none." },
            ],
            after: (c) => {
              const r = row(c);
              return r ? <AiEventsBox h={host(c, st)} ai={text(r, "ai_name")} useEventAi={() => setRow(c, (x) => setText(x, "ai_name", "EventAI"))} spells={st.dbc.spells} /> : null;
            },
            find: ["AI events"],
          },
        ],
      },
      {
        name: "Advanced",
        advanced: [
          { table: T, title: "Every column", fixed: ["entry", "patch"], money: ["gold_min", "gold_max"] },
        ],
      },
    ],

    parse: (raw): Loaded<Extra> => ({ ...raw, record: fromWire(raw.record) }),
    name: (c) => text(row(c) ?? {}, "name"),
    subname: (c) => text(row(c) ?? {}, "subname").trim(),
    preview: {
      help: PREVIEW_HELP,
      inline: true,
      look: (c) => {
        const { ids, at } = looks(c);
        return ids[at] ?? 0;
      },
    },
    summary: (c) => {
      const r = row(c);
      if (!r) return [];
      const level = `Level ${levels(int(r, "level_min"), int(r, "level_max"))}`;
      const t = int(r, "type");
      const kind = t === 0 || t === 10 ? "" : ` ${(TYPES.find((x) => x[0] === t)?.[1] ?? "").toLowerCase()}`;
      return [{ text: `${level}${kind}`, tab: "General" }];
    },
    blocker: (c) => {
      const r = row(c);
      if (!r) return null;
      if (text(r, "name").trim() === "") return "It needs a name";
      if (classProblem(int(r, "unit_class"))) return "It needs a class (General › Class): the server won't start without one";
      if ([1, 2, 3, 4].every((k) => int(r, `display_id${k}`) === 0)) return "It needs a look (a display under General › Displays)";
      if ([1, 2, 3, 4].some((k) => int(r, `display_id${k}`) === 0 && int(r, `display_probability${k}`) !== 0)) return "Pick the display in the empty row under Displays";
      return null;
    },
    onChange: (before, after) => follow(before, after, st),
    // When a box is left: the top level never under the bottom one, nor the most money under
    // the least (the box edited wins); a bottom level moved so takes its usual multipliers
    // along.
    settle: (before, after) => {
      const was = rows(before, T);
      rowsMut(after, T).forEach((r, i) => {
        followPair(was[i], r, "level_min", "level_max");
        followPair(was[i], r, "gold_min", "gold_max");
        followUsual(st.stats, was[i], r);
      });
    },
    label: (c) => `Edit creature ${text(row(c) ?? {}, "name")} (${c.loaded.id})`,
    wizard: (p) => <NewCreature {...p} st={st} />,
  };
}

/** Rules that follow an edit, on the template rows it changed: the display chances' total (the
 *  server picks by chance / total) follows the chances, and multipliers on Blizzard's usual
 *  follow the level, rank and Racial leader. */
function follow(before: RecordData, after: RecordData, st: State) {
  const was = rows(before, T);
  rowsMut(after, T).forEach((r, i) => {
    const b = was[i];
    if (b && JSON.stringify(b) === JSON.stringify(r)) return;
    followUsual(st.stats, b, r);
    const total = [1, 2, 3, 4].filter((k) => int(r, `display_id${k}`) !== 0).reduce((s, k) => s + int(r, `display_probability${k}`), 0);
    if (int(r, "display_total_probability") !== total) setInt(r, "display_total_probability", total);
  });
}
