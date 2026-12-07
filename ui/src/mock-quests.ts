// The quest editor's part of the stand-in for forge (mock.ts): one made-up quest ("Wanted:
// Hogger", started by an NPC and a wanted poster, with a kill and a collect objective and two
// choice rewards) and the catalog the editor reads. Only reached outside forge.

type Cell = null | { i: number } | { u: number } | { f: number } | { s: string };
type WRow = [string, Cell][];

const n4 = (p: string) => [1, 2, 3, 4].map((i) => `${p}${i}`);
const n5 = (p: string) => [1, 2, 3, 4, 5].map((i) => `${p}${i}`);
const n6 = (p: string) => [1, 2, 3, 4, 5, 6].map((i) => `${p}${i}`);
const INTS = [
  "Method", "ZoneOrSort", "MinLevel", "MaxLevel", "QuestLevel", "Type", "RequiredClasses", "RequiredRaces", "RequiredSkill", "RequiredSkillValue",
  "RepObjectiveFaction", "RepObjectiveValue", "RequiredMinRepFaction", "RequiredMinRepValue", "RequiredMaxRepFaction", "RequiredMaxRepValue",
  "SuggestedPlayers", "LimitTime", "QuestFlags", "SpecialFlags", "PrevQuestId", "NextQuestId", "ExclusiveGroup", "NextQuestInChain", "BreadcrumbForQuestId",
  "SrcItemId", "SrcItemCount", "SrcSpell", "RequiredCondition",
  ...n4("ReqItemId"), ...n4("ReqItemCount"), ...n4("ReqSourceId"), ...n4("ReqSourceCount"), ...n4("ReqCreatureOrGOId"), ...n4("ReqCreatureOrGOCount"), ...n4("ReqSpellCast"),
  ...n6("RewChoiceItemId"), ...n6("RewChoiceItemCount"), ...n4("RewItemId"), ...n4("RewItemCount"), ...n5("RewRepFaction"), ...n5("RewRepValue"),
  "RewRepSpilloverMask", "RewXP", "RewOrReqMoney", "RewMoneyMaxLevel", "RewSpell", "RewSpellCast", "RewMailTemplateId", "RewMailDelaySecs", "RewMailMoney",
  "PointMapId", "PointOpt", ...n4("DetailsEmote"), ...n4("DetailsEmoteDelay"), "IncompleteEmote", "CompleteEmote", ...n4("OfferRewardEmote"), ...n4("OfferRewardEmoteDelay"),
  "StartScript", "CompleteScript",
];
const TEXTS = ["Title", "Details", "Objectives", "OfferRewardText", "RequestItemsText", "EndText", ...n4("ObjectiveText")];

function quest(entry: number, set: Record<string, number | string>): WRow {
  const r: WRow = [["entry", { u: entry }], ["patch", { u: 0 }]];
  for (const c of INTS) r.push([c, { i: (set[c] as number) ?? 0 }]);
  r.push(["PointX", { f: 0 }], ["PointY", { f: 0 }]);
  for (const c of TEXTS) r.push([c, { s: (set[c] as string) ?? "" }]);
  return r;
}
const rel = (id: number, q: number): WRow => [["id", { u: id }], ["quest", { u: q }], ["patch_min", { u: 0 }], ["patch_max", { u: 10 }]];
const event = (e: number, q: number): WRow => [["event", { u: e }], ["quest", { u: q }], ["patch_min", { u: 0 }], ["patch_max", { u: 10 }]];
const locale: WRow = [["entry", { u: 0 }], ...[1, 2, 3, 4, 5, 6, 7, 8].flatMap((n): WRow => ["Title", "Details", "Objectives", "OfferRewardText", "RequestItemsText", "EndText", ...n4("ObjectiveText")].map((c): [string, Cell] => [`${c}_loc${n}`, { s: "" }]))];

// Made-up reward tables in the real ones' shape (levels 1–60 × steps 10–150%).
const xpRow = (l: number) => [0.1, 0.25, 0.5, 0.75, 1, 1.25, 1.5].map((k) => Math.round((l * 45 + 40) * k / 5) * 5);
const REWARDS = {
  xp: [...Array(60).keys()].map((l) => xpRow(l + 1)),
  max_money: [...Array(60).keys()].map((l) => xpRow(l + 1).map((x) => x * 6)),
  usual_money: [...Array(60).keys()].map((l) => (l + 1) * 60),
  shapes: [[2, 0, 0, [5, 10, 20, 30, 20, 400, 30, 10], 300], [0, 1, 0, [2, 80, 20, 10, 5, 30, 0, 0], 40]],
};

const quests = new Map<number, WRow>([
  [176, quest(176, {
    Title: 'Wanted: "Hogger"', Method: 2, ZoneOrSort: 12, MinLevel: 6, QuestLevel: 11, Type: 1, QuestFlags: 8, RewXP: xpRow(11)[4], RewMoneyMaxLevel: xpRow(11)[4] * 6, RewOrReqMoney: 660,
    ReqCreatureOrGOId1: 448, ReqCreatureOrGOCount1: 1, ReqItemId1: 1931, ReqItemCount1: 1, RewChoiceItemId1: 2236, RewChoiceItemCount1: 1, RewChoiceItemId2: 2237, RewChoiceItemCount2: 1,
    RewRepFaction1: 72, RewRepValue1: 250, CompleteEmote: 2, StartScript: 176,
    Details: "A huge gnoll grazes the hills of Elwynn Forest. His name is Hogger, and he's been terrorizing the farmers.\n\nBring me his claw, $N.",
    Objectives: "Kill Hogger and bring his claw to Marshal Dughan in Goldshire.", OfferRewardText: "Hogger is dead? Well done, $N!", RequestItemsText: "Have you dealt with Hogger yet?",
  })],
  [177, quest(177, { Title: "Hogger's Lair", Method: 2, ZoneOrSort: 12, MinLevel: 8, QuestLevel: 10, NextQuestInChain: 176, RewXP: 1234 })],
]);

const catalog = () => ({
  quests: [...quests].map(([e, r]) => {
    const v = (c: string) => ((r.find(([k]) => k === c)?.[1] as any) ?? {}) as any;
    return [e, v("Title").s, v("QuestLevel").i, v("MinLevel").i, v("ZoneOrSort").i, v("NextQuestInChain").i];
  }),
  objects: [[156561, "Wanted Poster", 2], [1617, "Silverleaf", 3]],
  questgivers: [240],
  rewards: REWARDS,
});

function load(id: number) {
  const r = quests.get(id);
  if (!r) throw new Error(`there is no quest ${id}`);
  return {
    id,
    patch: 10,
    effective: 0,
    item_starters: id === 176 ? [1307] : [],
    scripts: id === 176 ? { quest_start_scripts: [["0", "0", "Dughan says a line"], ["2000", "1", "Dughan points"]] } : {},
    drops: id === 176 ? [[1931, false, 448, 100, true]] : [],
    record: {
      parts: [
        { table: "quest_template", rows: [r] },
        { table: "creature_questrelation", rows: id === 176 ? [rel(240, 176)] : [] },
        { table: "creature_involvedrelation", rows: id === 176 ? [rel(240, 176)] : [] },
        { table: "gameobject_questrelation", rows: id === 176 ? [rel(156561, 176)] : [] },
        { table: "gameobject_involvedrelation", rows: [] },
        { table: "areatrigger_involvedrelation", rows: [] },
        { table: "game_event_quest", rows: id === 177 ? [event(12, 177)] : [] },
        { table: "locales_quest", rows: [] },
      ],
      defaults: [
        ["quest_template", quest(0, {})],
        ["creature_questrelation", rel(0, 0)],
        ["creature_involvedrelation", rel(0, 0)],
        ["gameobject_questrelation", rel(0, 0)],
        ["gameobject_involvedrelation", rel(0, 0)],
        ["areatrigger_involvedrelation", [["id", { u: 0 }], ["quest", { u: 0 }]]],
        ["game_event_quest", event(0, 0)],
        ["locales_quest", locale],
      ],
      limits: [["quest_template", "QuestLevel", -1, 255], ["quest_template", "MinLevel", 0, 255], ["quest_template", "RewOrReqMoney", -2147483648, 2147483647]],
    },
  };
}

const title = (id: number) => (quests.get(id)?.find(([k]) => k === "Title")?.[1] as { s: string }).s;

const added: number[] = [];
/** ✚ New quest, as far as the mock goes. */
export function addQuest(args: any): number {
  const id = Math.max(...quests.keys()) + 1;
  quests.set(id, quest(id, { Title: args.title, QuestLevel: args.level, MinLevel: args.min_level, Method: 2, RewXP: args.xp, RewOrReqMoney: args.money }));
  console.info("forge (mock) add quest:", args);
  added.push(id);
  return id;
}
/** Undo: takes back the last quest added. */
export function undoQuestAdd(): boolean {
  const id = added.pop();
  return id !== undefined && quests.delete(id);
}
export const deleteQuest = (id: number) => quests.delete(id);

export function questCall(fn: string, args: any): { value: unknown } | null {
  switch (fn) {
    case "quest.load":
      return { value: load(args.id) };
    case "quest.save":
      quests.set(args.id, args.record.parts.find((p: any) => p.table === "quest_template").rows[args.row ?? 0]);
      console.info("forge (mock) history:", args.label, "starters", args.starters);
      return { value: { saved: true, record: load(args.id) } };
    case "quest.next_id":
      return { value: Math.max(...quests.keys()) + 1 };
    case "quest.plan_delete":
      load(args.id);
      return {
        value: {
          entry: args.id,
          name: title(args.id),
          // "Hogger's Lair" names the Hogger quest as its next in chain.
          spawns: 0,
          blockers: [],
          fixable: args.id === 176 && quests.has(177) ? ["Quest Hogger's Lair (177), Next in chain: this link will be cleared."] : [],
          always: ["its template rows (1 row)", ...(args.id === 176 ? ["NPC Marshal Dughan (240) no longer starts this quest", "NPC Marshal Dughan (240) no longer ends this quest", "Item Westfall Deed (1307) no longer starts this quest"] : [])],
          notes: [],
          lists: [],
          quests: [],
        },
      };
    case "quest.drops":
      return { value: (args.items as number[]).flatMap((i) => (i === 2209 ? [[2209, false, 448, 4.2, false], [2209, true, 1617, 12, false], [2209, false, 99, 3, false]] : [])) };
    case "app.zone":
      return { value: 12 };
    case "spawn.count":
      return { value: args.entry === 240 ? 1 : args.entry === 448 ? 1 : 0 };
  }
  return null;
}

export const QUEST_TOPICS: Record<string, () => unknown> = {
  "quest.catalog": catalog,
  "names.creatures": () => [[448, "Hogger"], [240, "Marshal Dughan"], [99, "Morgaine the Sly"]],
};
