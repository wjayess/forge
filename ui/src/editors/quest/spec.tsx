// The quest editor as data: its tabs, sections and fields (editor/spec.ts says what each
// part means), with what blocks Save and what follows an edit.

import { ReactNode } from "react";
import { float, fromWire, int, RecordData, rows, rowsMut, setFloat, setInt, text } from "../../data/record";
import * as R from "../../data/questRewards";
import { Slots, SlotsBox } from "../../editor/slots";
import { GoTo } from "../../editor/spawns";
import type { EditorSpec, Loaded } from "../../editor/spec";
import { Translations } from "../../editor/translations";
import { Choice, IdBox, MoneyBox, NumberBox, Tags, options } from "../../kit/boxes";
import { scriptsAttachment } from "../../lists/scripts";
import { textsAttachment } from "../../lists/text";
import { Importance, Zone } from "./general";
import { OFFER_EMOTES, Scripts, TURNIN_EMOTES } from "./more";
import { itemCells, Objectives, RowsBox } from "./objectives";
import { WhoCanTake } from "./requirements";
import { CHOICE, GIVEN, MaxLevelMoney, REPUTATION, RewardMoney, Xp } from "./rewards";
import { All, C, EVENTS, Extra, Id, LOCALE_TEXTS, LOCALES, METHODS, Names, Num, QUEST_FLAGS, range, row, rowCtx, setRow, SPECIAL_FLAGS, State, T, TRIGGERS } from "./shared";
import { starters, STARTERS, WhoList } from "./startEnd";
import { NewQuest } from "./wizard";

/** Why it can't be saved yet: a starter, ender, trigger, event or slot with nothing picked. */
export function blocker(c: C): string | null {
  for (const [table, what] of [
    ["creature_questrelation", "A starter"],
    ["gameobject_questrelation", "A starter"],
    ["creature_involvedrelation", "An ender"],
    ["gameobject_involvedrelation", "An ender"],
    [TRIGGERS, "An explore objective"],
  ])
    if (rows(c.rec, table).some((r) => int(r, "id") === 0)) return `${what} has nothing picked`;
  if (rows(c.rec, EVENTS).some((r) => int(r, "event") === 0)) return "A game event has no event picked";
  const r = row(c);
  if (!r) return null;
  if (text(r, "Title").trim() === "") return "It needs a title";
  for (const [id, count, what] of [
    ["ReqCreatureOrGOId", "ReqCreatureOrGOCount", "A kill or use objective"],
    ["ReqItemId", "ReqItemCount", "A collect objective"],
    ["ReqSourceId", "ReqSourceCount", "A carried item"],
    ["RewChoiceItemId", "RewChoiceItemCount", "A choice reward"],
    ["RewItemId", "RewItemCount", "A reward item"],
    ["RewRepFaction", "RewRepValue", "A reputation reward"],
  ])
    for (let i = 1; i <= 6; i++) if (`${id}${i}` in r && int(r, `${id}${i}`) === 0 && int(r, `${count}${i}`) !== 0) return `${what} has nothing picked`;
  return null;
}

/** After an edit moved a quest row's level: XP and money on Blizzard's tables follow it (an
 *  unusual value stays as it is). */
function followLevel(t: R.RewardTables, before: RecordData, after: RecordData) {
  const was = rows(before, T);
  rowsMut(after, T).forEach((q, i) => {
    const b = was[i];
    if (!b) return;
    const [old, level] = [int(b, "QuestLevel"), int(q, "QuestLevel")];
    if (old === level) return;
    const step = R.stepOf(t, old, int(b, "RewXP"));
    if (step !== null && R.xp(t, level, 1) !== null) {
      setInt(q, "RewXP", R.xp(t, level, step) ?? int(q, "RewXP"));
      setInt(q, "RewMoneyMaxLevel", R.maxLevelMoney(t, level, step) ?? int(q, "RewMoneyMaxLevel"));
    }
    const money = R.moneyChoice(t, old, int(b, "RewOrReqMoney"));
    const m = money !== null && money > 0 ? R.money(t, level, money) : null;
    if (m !== null) setInt(q, "RewOrReqMoney", m);
  });
}

/** Who starts it, for the summary: the first NPC or object (🎯 goes there), else an item. */
function firstStarter(c: C, all: All): { text: string; go: ["creature" | "gameobject", number] | null } | null {
  const ids = (t: string) => rows(c.rec, t).map((r) => int(r, "id")).filter((id) => id > 0);
  const npcs = ids("creature_questrelation");
  const objects = ids("gameobject_questrelation");
  const items = starters(c).filter((i) => i > 0);
  const count = npcs.length + objects.length + items.length;
  if (count === 0) return null;
  const more = count > 1 ? ` +${count - 1}` : "";
  if (npcs.length) return { text: `from ${all.st.creatures.name(npcs[0]) ?? `#${npcs[0]}`}${more}`, go: ["creature", npcs[0]] };
  if (objects.length) return { text: `from ${all.n.objects.name(objects[0]) ?? `#${objects[0]}`}${more}`, go: ["gameobject", objects[0]] };
  return { text: `from ${all.st.items.name(items[0]) ?? `#${items[0]}`}${more}`, go: null };
}

export function spec(n: Names, st: State): Omit<EditorSpec<Extra>, "key"> {
  const all: All = { n, st };
  const emotes = options([[0, "None"], ...st.dbc.emotes.all]);
  return {
    title: "Quest editor",
    noun: "quest",
    plural: "quests",
    patches: { table: T, effective: (l) => l.effective ?? 0 },
    attachments: [STARTERS, scriptsAttachment<Extra>(), textsAttachment<Extra>()],
    tabs: [
      {
        name: "General",
        sections: [
          {
            title: "General",
            table: T,
            fields: [
              { kind: "text", col: "Title", label: "Title", help: "The quest's name, in the quest log and over the giver's offer." },
              {
                kind: "custom",
                label: "Level",
                help: 'The quest\'s level (sets its colour in the log and its XP) and, after "from level", the lowest level that can take it. A quest level of -1 means always the player\'s own level.',
                draw: (c) => (
                  <span className="row">
                    <Num c={c} col="QuestLevel" /> from level <Num c={c} col="MinLevel" />
                  </span>
                ),
              },
              {
                kind: "custom",
                label: "Importance",
                help: "How much the quest matters in its story. It sets the XP to Blizzard's amount for that step at the quest's level (Rewards › XP): Breadcrumb 10%, Errand 25%, Minor 50%, Notable 75%, Normal 100%, Major 125%, Finale 150%, or No XP.\n\nAn XP that isn't one of Blizzard's steps shows as Unusual and is kept until you pick one. Hover the box for how Blizzard rated quests like this one.",
                draw: (c) => <Importance c={c} n={n} />,
              },
              {
                kind: "custom",
                label: "Zone or category",
                help: "Where the quest log files it: a zone (AreaTable.dbc), or a category such as a profession, a class or Seasonal (QuestSort.dbc).",
                draw: (c) => <Zone c={c} st={st} />,
              },
              {
                kind: "choice",
                col: "Type",
                label: "Quest type",
                help: "Shown in the quest log beside its title: Elite, Group, PvP, Raid, Dungeon and so on (QuestInfo.dbc); Normal = a plain quest.",
                options: options([[0, "Normal"], ...st.dbc.questTypes]),
              },
              {
                kind: "custom",
                label: "Flags",
                help: "Party accept: party members who can take it are asked to accept it too (escorts).\nSharable: can be shared with the party.\nHidden rewards: the rewards show only when it's turned in.\nAuto-rewarded: rewarded the moment it's done, never in the quest log.\nRepeatable: can be done again.\nExplore or event: done by an area trigger, a spell or a script rather than by the usual objectives.\n\nStay alive, Exploration, Epic, Raid and Deliver more do nothing in VMaNGOS.",
                // Two columns as one list of tags: SpecialFlags' bits ride above QuestFlags'.
                draw: (c) => (
                  <Tags
                    value={(int(c.row, "QuestFlags") & 0xffffff) | (int(c.row, "SpecialFlags") << 24)}
                    bits={[...QUEST_FLAGS, ...SPECIAL_FLAGS.map(([b, name]): [number, string] => [b << 24, name])]}
                    onChange={(v) =>
                      c.setRow((r) => {
                        setInt(r, "QuestFlags", (int(r, "QuestFlags") & ~0xffffff) | (v & 0xffffff));
                        setInt(r, "SpecialFlags", v >>> 24);
                      })
                    }
                  />
                ),
              },
              { kind: "int", col: "MaxLevel", rare: true, label: "Max level", help: "The highest level that can take it; 0 = no limit." },
              { kind: "int", col: "SuggestedPlayers", rare: true, label: "Suggested players", help: 'Shown in the quest log as "Suggested players"; 0 = not shown.' },
              { kind: "int", col: "LimitTime", rare: true, label: "Time limit", help: "Seconds the player has to finish it before it fails; 0 = no limit.", note: () => "s" },
              { kind: "choice", col: "Method", rare: true, label: "Status", help: "Normal: done by its objectives. Autocomplete: no objectives, done as soon as it's taken. Disabled: no one can take it.", options: options(METHODS) },
            ],
          },
        ],
      },
      {
        name: "Start & end",
        sections: [
          {
            title: "Start and end",
            help: "Who offers the quest, and who takes it back.",
            before: (c) => (
              <>
                <WhoList c={c} all={all} start />
                <WhoList c={c} all={all} start={false} />
              </>
            ),
            find: ["Started by", "Ended by"],
          },
        ],
      },
      {
        name: "Requirements",
        sections: [
          { title: "Requirements", before: (c) => <WhoCanTake c={c} all={all} />, find: ["Who can take it", "Classes", "Races", "Skill", "Previous quest", "Min reputation", "Max reputation", "Breadcrumb for", "Exclusive group", "Condition"] },
          {
            title: "Chain",
            help: "Which quests it opens.",
            table: T,
            fields: [
              { kind: "custom", label: "Unlocks quest", help: "A quest that needs this one done before it can be taken (the other way round from Previous quest).", draw: (c) => <Id c={c} col="NextQuestId" lookup={n.quests} /> },
              { kind: "custom", label: "Next in chain", help: "Offered straight after this one is turned in, at the same NPC or object. Also tells forge where the quest sits in its chain (Importance).", draw: (c) => <Id c={c} col="NextQuestInChain" lookup={n.quests} /> },
            ],
          },
          {
            title: "At start",
            help: "What taking it gives the player.",
            table: T,
            fields: [
              {
                kind: "custom",
                label: "Item given at start",
                help: "An item put in the player's bags when they take the quest (a letter, a tool), and how many. Taken back if they abandon it.",
                draw: (c) => (
                  <span className="row">
                    <Id c={c} col="SrcItemId" lookup={st.items} />×<Num c={c} col="SrcItemCount" />
                  </span>
                ),
              },
              { kind: "id", col: "SrcSpell", label: "Spell cast at start", help: "A spell cast on the player when they take it.", lookup: st.dbc.spells },
            ],
          },
        ],
      },
      {
        name: "Objectives",
        sections: [
          {
            title: "Objectives",
            help: "What the player has to do; the quest log lists each.",
            table: T,
            before: (c) => <Objectives c={c} all={all} />,
            fields: [
              {
                kind: "custom",
                rare: true,
                label: "Reach reputation",
                help: "An objective: reach this reputation with the faction (raw points: 3000 = Friendly, 9000 = Honored).",
                draw: (c) => (
                  <span className="row">
                    <Id c={c} col="RepObjectiveFaction" lookup={st.dbc.factions} /> at <Num c={c} col="RepObjectiveValue" />
                  </span>
                ),
              },
              {
                kind: "custom",
                rare: true,
                label: "Pay money",
                help: "An objective: the player pays this much when turning it in. It's stored where the money reward is, so a quest either costs money or gives it.",
                draw: (c) => {
                  const m = int(c.row, "RewOrReqMoney");
                  if (m > 0) return <span className="weak">None: it gives money (Rewards › Money)</span>;
                  return <MoneyBox value={-m} max={-range(c, "RewOrReqMoney")[0]} onChange={(v) => c.setRow((r) => setInt(r, "RewOrReqMoney", -v))} />;
                },
              },
            ],
            find: ["Kill or use", "Collect", "Carry", "Explore"],
          },
        ],
      },
      {
        name: "Texts",
        sections: [
          {
            title: "Texts",
            help: "$N name · $C class · $R race · $G male:female; · $B line break",
            table: T,
            fields: [
              { kind: "area", col: "Details", rows: 5, label: "Description", help: "The story shown when the quest is offered." },
              { kind: "area", col: "Objectives", rows: 2, label: "Quest log objectives", help: 'The short summary under "Quest Objectives" in the quest log and the offer.' },
              { kind: "area", col: "RequestItemsText", rows: 3, label: "Progress", help: "What the ender says when spoken to before the quest is done (or asking for the items)." },
              { kind: "area", col: "OfferRewardText", rows: 4, label: "Completion", help: "What the ender says when the quest is turned in, above the rewards." },
              { kind: "text", col: "EndText", rare: true, label: "End text", help: "A line the quest log shows once the objectives are done; rarely used." },
              ...[1, 2, 3, 4].map((i) => ({
                kind: "text" as const,
                col: `ObjectiveText${i}`,
                rare: true,
                label: `Objective line ${i}`,
                help: `Replaces the quest log's line for objective ${i} (e.g. "Investigate the cave"); empty = the creature or object's name and count.`,
              })),
            ],
          },
          {
            title: "Translations",
            help: "The quest's texts in the other clients' languages: pick a language, then type. Empty = the English text.",
            before: (c) => <Translations c={c} table={LOCALES} fields={LOCALE_TEXTS} />,
            find: ["Translations"],
          },
        ],
      },
      {
        name: "Rewards",
        sections: [
          {
            title: "Rewards",
            table: T,
            fields: [
              { kind: "custom", label: "XP", help: "The XP for turning it in, Blizzard's amount for its importance (General) at its level. Unusual = not one of Blizzard's steps, kept as it is. The raw number is in Advanced.", draw: (c) => <Xp c={c} n={n} /> },
              {
                kind: "custom",
                label: "Level 60 money",
                help: "Money paid only to a level 60 player, in place of the XP they can't earn (patch 1.10). It is Blizzard's amount for the quest's importance (General) at its level, which 94% of Blizzard's quests have exactly, so it isn't typed here. Unusual = another amount, kept as it is; the raw number is in Advanced.",
                draw: (c) => <MaxLevelMoney c={c} n={n} />,
              },
              {
                kind: "custom",
                label: "Money",
                help: "Money for turning it in. Suggest puts in what Blizzard's quests of this level usually gave when they gave money; its hover says how often quests like this one did. An amount on one of Blizzard's usual multiples (½×, 1×, 2×, 3×) follows when the quest's level changes.",
                draw: (c) => <RewardMoney c={c} n={n} />,
              },
              { kind: "id", col: "RewSpell", label: "Spell taught", help: "A spell taught when it's turned in.", lookup: st.dbc.spells },
              { kind: "id", col: "RewSpellCast", rare: true, label: "Spell cast on the player", help: "A spell cast on the player when it's turned in (a buff, a teleport).", lookup: st.dbc.spells },
              { kind: "id", col: "RewMailTemplateId", lookup: st.dbc.mails, rare: true, label: "Mail template", help: "A mail sent to the player after turning it in (MailTemplate.dbc), named by its subject; 0 = none." },
              { kind: "int", col: "RewMailDelaySecs", rare: true, label: "Mail sent after", help: "Seconds after turning it in before that mail arrives.", note: () => "s" },
              {
                kind: "custom",
                rare: true,
                label: "Mail money",
                help: "Money attached to that mail.",
                draw: (c) => <MoneyBox value={int(c.row, "RewMailMoney")} max={range(c, "RewMailMoney")[1]} onChange={(v) => c.setRow((r) => setInt(r, "RewMailMoney", v))} />,
              },
              { kind: "int", col: "RewRepSpilloverMask", rare: true, label: "Reputation spillover", help: "A bit mask that changes how its reputation reward spreads to related factions; 0 = the usual." },
            ],
            after: (c) => {
              const rc = rowCtx(c);
              if (!rc) return null;
              const r = rc.row;
              return (
                <>
                  <SlotsBox s={CHOICE} c={rc} fill={(x, k) => setInt(x, `RewChoiceItemCount${k}`, 1)} cells={(k) => itemCells(c, all, `RewChoiceItemId${k}`, `RewChoiceItemCount${k}`)} />
                  <SlotsBox s={GIVEN} c={rc} fill={(x, k) => setInt(x, `RewItemCount${k}`, 1)} cells={(k) => itemCells(c, all, `RewItemId${k}`, `RewItemCount${k}`)} />
                  <SlotsBox
                    s={REPUTATION}
                    c={rc}
                    cells={(k) => [
                      <IdBox key="f" value={int(r, `RewRepFaction${k}`)} lookup={st.dbc.factions} onChange={(v) => setRow(c, (x) => setInt(x, `RewRepFaction${k}`, v))} />,
                      <Num key="v" c={c} col={`RewRepValue${k}`} />,
                    ]}
                  />
                </>
              );
            },
            find: ["Choose one of", "Always given", "Reputation"],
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
              { kind: "choice", col: "IncompleteEmote", label: "Emote while not done", help: "The emote the ender plays when spoken to before the quest is done.", options: emotes },
              { kind: "choice", col: "CompleteEmote", label: "Emote when done", help: "The emote the ender plays when the quest is turned in.", options: emotes },
              {
                kind: "custom",
                rare: true,
                label: "Map point",
                help: "A point of interest for the quest: the map, x and y, and an option; no map = none.",
                draw: (c) => (
                  <span className="row wrap">
                    <IdBox value={int(c.row, "PointMapId")} lookup={st.dbc.maps} max={range(c, "PointMapId")[1]} onChange={(v) => c.setRow((r) => setInt(r, "PointMapId", v))} />x
                    <NumberBox decimal value={float(c.row, "PointX")} onChange={(v) => c.setRow((r) => setFloat(r, "PointX", v))} />y
                    <NumberBox decimal value={float(c.row, "PointY")} onChange={(v) => c.setRow((r) => setFloat(r, "PointY", v))} />
                    option <Num c={c} col="PointOpt" />
                  </span>
                ),
              },
            ],
            after: (c) => {
              const rc = rowCtx(c);
              if (!rc) return null;
              const r = rc.row;
              const emoteCells = (s: Slots) => (k: number) => [
                <Choice key="e" value={int(r, `${s.cols[0]}${k}`)} options={emotes} onChange={(v) => setRow(c, (x) => setInt(x, `${s.cols[0]}${k}`, v))} />,
                <Num key="d" c={c} col={`${s.cols[1]}${k}`} />,
              ];
              return (
                <>
                  {/* + starts at Talk, the usual one. */}
                  <SlotsBox s={OFFER_EMOTES} c={rc} fill={(x, k) => setInt(x, `DetailsEmote${k}`, 1)} cells={emoteCells(OFFER_EMOTES)} />
                  <SlotsBox s={TURNIN_EMOTES} c={rc} fill={(x, k) => setInt(x, `OfferRewardEmote${k}`, 1)} cells={emoteCells(TURNIN_EMOTES)} />
                  <RowsBox
                    c={c}
                    table={EVENTS}
                    title="Only during game events"
                    help="The quest can be taken only while one of these game events runs (holidays, fairs); none = always."
                    columns={[
                      { heading: "Event", help: "A game event (game_event).", fill: true },
                      { heading: "From patch", help: "The first patch (0–10) the link applies from." },
                    ]}
                    fresh={{ quest: c.loaded.id, event: 0 }}
                    cells={(e, set) => [
                      <IdBox key="e" value={int(e, "event")} lookup={st.world.events} max={65535} onChange={(v) => set((x) => setInt(x, "event", v))} />,
                      <NumberBox key="p" value={int(e, "patch_min")} min={0} max={10} onChange={(v) => set((x) => setInt(x, "patch_min", v))} />,
                    ]}
                  />
                </>
              );
            },
            find: ["Emotes when offered", "Emotes when turned in", "Game events"],
          },
          {
            title: "Scripts",
            help: "What the quest makes happen when it's taken and when it's turned in: steps the server runs, by the second. Custom is the quest's own; Shared… one other quests run too.",
            before: (c) => <Scripts c={c} />,
            find: ["Start script", "Complete script"],
          },
        ],
      },
      {
        name: "Advanced",
        advanced: [{ table: T, title: "Every column (raw XP and money too)", fixed: ["entry", "patch"], money: ["RewOrReqMoney", "RewMoneyMaxLevel", "RewMailMoney"] }],
      },
    ],

    parse: (raw): Loaded<Extra> => ({ ...raw, record: fromWire(raw.record) }),
    name: (c) => text(row(c) ?? {}, "Title"),
    summary: (c) => {
      const r = row(c);
      if (!r) return [];
      const [level, min] = [int(r, "QuestLevel"), int(r, "MinLevel")];
      const out: { text: string; tab?: string; after?: ReactNode }[] = [
        { text: level <= 0 ? "Any level" : min > 0 && min !== level ? `Level ${level} (from ${min})` : `Level ${level}`, tab: "General" },
      ];
      const from = firstStarter(c, all);
      out.push(
        from
          ? { text: from.text, tab: "Start & end", after: from.go && <GoTo kind={from.go[0]} entry={from.go[1]} leaveTo={c.leaveTo} /> }
          : { text: "no starter", tab: "Start & end" },
      );
      if (int(r, "Type") === 1) out.push({ text: "Elite", tab: "General" });
      return out;
    },
    blocker,
    onChange: (before, after) => followLevel(n.rewards, before, after),
    label: (c) => `Edit quest ${text(row(c) ?? {}, "Title")} (${c.loaded.id})`,
    wizard: (p) => <NewQuest {...p} n={n} st={st} />,
    newHover: "Make a simple quest step by step",
    canDelete: true,
  };
}
