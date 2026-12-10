// A stand-in for forge, used only outside it (`npm run dev`, then http://localhost:5173 in a
// browser): a handful of made-up displays, so the UI can be worked on without forge running.
// Saves are kept in memory. Nothing here ships to forge's users (it's only reached when the
// page isn't inside forge).

import type { Msg } from "./bridge";
import { CONDITION_TOPICS, conditionCall } from "./mock-conditions";
import { CREATURE_TOPICS, creatureCall } from "./mock-creatures";
import { addQuest, deleteQuest, QUEST_TOPICS, questCall, undoQuestAdd } from "./mock-quests";
import { FACTION_TOPICS, factionCall } from "./mock-factions";
import { GO_TOPICS, goCall } from "./mock-gameobjects";
import { saveScripts, SCRIPT_TOPICS, scriptCall, textCall } from "./mock-scripts";
import { addItem, ITEM_TOPICS, itemCall, undoAdd } from "./mock-items";
import { ITEMSET_TOPICS, itemSetCall } from "./mock-itemsets";
import { SUFFIX_TOPICS, suffixCall } from "./mock-suffixes";
import { ENCHANT_TOPICS, enchantCall } from "./mock-enchants";
import { SPELL_TOPICS, spellCall } from "./mock-spells";
import { SHELL_TOPICS, shellCall } from "./mock-shell";

type Cell = null | { i: number } | { u: number } | { f: number } | { s: string };
type WRow = [string, Cell][];

const info = (id: number, model: number, extra: number, scale: number, skin: string, voice: number): WRow => [
  ["ID", { u: id }],
  ["ModelID", { u: model }],
  ["SoundID", { u: 0 }],
  ["ExtendedDisplayInfoID", { u: extra }],
  ["CreatureModelScale", { f: scale }],
  ["CreatureModelAlpha", { u: 255 }],
  ["TextureVariation0", { s: skin }],
  ["TextureVariation1", { s: "" }],
  ["TextureVariation2", { s: "" }],
  ["SizeClass", { i: -1 }],
  ["BloodLevel", { u: 0 }],
  ["NPCSoundID", { u: voice }],
];
const extra = (id: number, race: number, sex: number, bake: string): WRow => [
  ["ID", { u: id }],
  ["Race", { u: race }],
  ["Sex", { u: sex }],
  ["SkinColor", { u: 2 }],
  ["FaceType", { u: 1 }],
  ["HairStyle", { u: 3 }],
  ["HairColor", { u: 0 }],
  ["FacialHair", { u: 0 }],
  ...Array.from({ length: 10 }, (_, i): [string, Cell] => [`Equipment${i}`, { u: i === 3 ? 700 : 0 }]),
  ["BakeName", { s: bake }],
];
const addon = (id: number): WRow => [
  ["display_id", { u: id }],
  ["build", { u: 0 }],
  ["bounding_radius", { f: 0.306 }],
  ["combat_reach", { f: 1.5 }],
  ["speed_walk", { f: 1 }],
  ["speed_run", { f: 1.14286 }],
  ["gender", { u: 0 }],
  ["display_id_other_gender", { u: 0 }],
];

type Display = { info: WRow; extra: WRow | null; addon: WRow | null; users: [number, string][]; shared: number[] };
const displays = new Map<number, Display>([
  [11, { info: info(11, 5, 0, 1.2, "GnollSkinRed", 0), extra: null, addon: addon(11), users: [[448, "Hogger"], [500, "Riverpaw Gnoll"]], shared: [] }],
  [12, { info: info(12, 6, 90, 1, "", 2), extra: extra(90, 1, 0, ""), addon: null, users: [[197, "Marshal McBride"]], shared: [13] }],
  [13, { info: info(13, 6, 90, 1, "", 2), extra: extra(90, 1, 0, ""), addon: addon(13), users: [], shared: [12] }],
  [14, { info: info(14, 7, 0, 1, "WolfSkinGrey", 0), extra: null, addon: addon(14), users: [[299, "Young Wolf"]], shared: [] }],
  [15, { info: info(15, 8, 0, 1, "", 3), extra: null, addon: null, users: [], shared: [] }],
]);
const models: [number, string, string, number][] = [
  [5, "Gnoll", "Creature\\Gnoll\\Gnoll.mdx", 1],
  [6, "HumanMale", "Character\\Human\\Male\\HumanMale.mdx", 1],
  [7, "Wolf", "Creature\\Wolf\\Wolf.mdx", 1.5],
  [8, "OrcFemale", "Character\\Orc\\Female\\OrcFemale.mdx", 1],
];

function catalog() {
  return {
    displays: [...displays].map(([id, d]) => {
      const model = models.find((m) => m[0] === (d.info[1][1] as { u: number }).u)?.[1] ?? "";
      return [id, d.users[0] ? `${model} · ${d.users[0][1]}` : model, d.users.length, d.extra !== null];
    }),
    models,
    voices: [
      [2, "Human Male Standard", 201, 202, 203],
      [3, "Orc Female Standard", 301, 302, 0],
    ],
    sound_sets: [[40, "Wolf"]],
    kits: [201, 202, 203, 301],
    skins: [[7, [["WolfSkinGrey", "", ""], ["WolfSkinBlack", "", ""]]]],
    item_looks: [[700, "Chest_Plate_A_01"], [701, "Helm_Plate_B_02"]],
    looks: [
      { race: 1, sex: 0, skins: 10, faces: [[2, 12]], hair_styles: 12, hair_colors: [[3, 10]], facial_hair: 9 },
      { race: 2, sex: 1, skins: 9, faces: [], hair_styles: 7, hair_colors: [], facial_hair: 6 },
    ],
  };
}

function record(id: number) {
  const d = displays.get(id);
  if (!d) throw new Error(`there is no display ${id}`);
  return {
    id,
    users: d.users,
    extra_shared: d.extra ? d.shared : [],
    next_extra: 900,
    record: {
      parts: [
        { table: "dbc:CreatureDisplayInfo", rows: [d.info] },
        { table: "dbc:CreatureDisplayInfoExtra", rows: d.extra ? [d.extra] : [] },
        { table: "creature_display_info_addon", rows: d.addon ? [d.addon] : [] },
      ],
      defaults: [
        ["dbc:CreatureDisplayInfoExtra", extra(0, 0, 0, "")],
        ["creature_display_info_addon", addon(0)],
      ],
      limits: [["dbc:CreatureDisplayInfo", "CreatureModelAlpha", 0, 4294967295]],
    },
  };
}

let history = 0;
const app = () => ({ connected: true, history, selection: { kind: "creature", entry: 448, guid: 80000, name: "Hogger", display: 11, faction: 14 } });

export function mock(m: Msg, receive: (m: Msg) => void) {
  const later = (r: Msg, ms = 120) => setTimeout(() => receive(r), ms);
  const push = (topic: string, value: unknown) => later({ t: "push", topic, value }, 30);
  if (m.t === "ready") push("app", app());
  if (m.t === "sub" && m.topic === "app") push("app", app());
  if (m.t === "sub" && m.topic === "display.catalog") later({ t: "push", topic: "display.catalog", value: catalog() }, 300);
  if (m.t === "sub" && m.topic === "preview") push("preview", { status: "ready", spin: false, moved: false });
  if (m.t === "preview.spin") push("preview", { status: "ready", spin: m.on, moved: false });
  if (m.t === "sub" && typeof m.topic === "string" && QUEST_TOPICS[m.topic]) later({ t: "push", topic: m.topic, value: QUEST_TOPICS[m.topic]() }, 200);
  else if (m.t === "sub" && typeof m.topic === "string" && CREATURE_TOPICS[m.topic]) later({ t: "push", topic: m.topic, value: CREATURE_TOPICS[m.topic]() }, 200);
  if (m.t === "sub" && typeof m.topic === "string" && GO_TOPICS[m.topic]) later({ t: "push", topic: m.topic, value: GO_TOPICS[m.topic]() }, 200);
  if (m.t === "sub" && typeof m.topic === "string" && ITEM_TOPICS[m.topic]) later({ t: "push", topic: m.topic, value: ITEM_TOPICS[m.topic]() }, 200);
  if (m.t === "sub" && typeof m.topic === "string" && ITEMSET_TOPICS[m.topic]) later({ t: "push", topic: m.topic, value: ITEMSET_TOPICS[m.topic]() }, 200);
  if (m.t === "sub" && typeof m.topic === "string" && SUFFIX_TOPICS[m.topic]) later({ t: "push", topic: m.topic, value: SUFFIX_TOPICS[m.topic]() }, 200);
  if (m.t === "sub" && typeof m.topic === "string" && ENCHANT_TOPICS[m.topic]) later({ t: "push", topic: m.topic, value: ENCHANT_TOPICS[m.topic]() }, 200);
  if (m.t === "sub" && typeof m.topic === "string" && SPELL_TOPICS[m.topic]) later({ t: "push", topic: m.topic, value: SPELL_TOPICS[m.topic]() }, 200);
  if (m.t === "sub" && typeof m.topic === "string" && FACTION_TOPICS[m.topic]) later({ t: "push", topic: m.topic, value: FACTION_TOPICS[m.topic]() }, 200);
  if (m.t === "sub" && typeof m.topic === "string" && SCRIPT_TOPICS[m.topic]) later({ t: "push", topic: m.topic, value: SCRIPT_TOPICS[m.topic]() }, 200);
  if (m.t === "sub" && typeof m.topic === "string" && CONDITION_TOPICS[m.topic]) later({ t: "push", topic: m.topic, value: CONDITION_TOPICS[m.topic]() }, 200);
  if (m.t === "sub" && typeof m.topic === "string" && SHELL_TOPICS[m.topic]) push(m.topic, structuredClone(SHELL_TOPICS[m.topic]()));
  if (m.t !== "call") return;
  // A record's save carries the scripts edited beside it, whatever the record.
  if (typeof m.fn === "string" && m.fn.endsWith(".save") && m.fn !== "script.save") saveScripts((m.args as any) ?? {});
  const args = m.args as any;
  const reply = (value: unknown) => later({ t: "reply", id: m.id, ok: true, value });
  try {
    switch (m.fn) {
      case "display.load":
        return void reply(record(args.id));
      case "display.save": {
        const rows = (t: string): WRow[] => args.record.parts.find((p: any) => p.table === t)?.rows ?? [];
        const d = displays.get(args.id)!;
        const id = args.how.kind === "all" ? args.id : Math.max(...displays.keys()) + 1;
        displays.set(id, {
          ...d,
          info: rows("dbc:CreatureDisplayInfo")[0],
          extra: rows("dbc:CreatureDisplayInfoExtra")[0] ?? null,
          addon: rows("creature_display_info_addon")[0] ?? null,
          users: id === args.id ? d.users : [],
        });
        console.info("forge (mock) history:", args.label);
        history++;
        push("app", app());
        if (id !== args.id) push("display.catalog", catalog());
        return void reply({ saved: true, record: record(id) });
      }
      case "display.next_id":
        return void reply(Math.max(...displays.keys()) + 1);
      case "display.add": {
        const id = Math.max(...displays.keys()) + 1;
        const base = displays.get(args.base);
        displays.set(id, { info: info(id, args.model || 5, 0, 1, "", 0), extra: null, addon: null, ...base, users: [], shared: [] });
        push("display.catalog", catalog());
        return void reply(id);
      }
      // A new item (and its undo): the history moves before the answer comes, as in forge.
      case "item.add": {
        const id = addItem(args.name);
        history++;
        push("app", app());
        push("item.catalog", ITEM_TOPICS["item.catalog"]());
        return void reply(id);
      }
      // The same for quests, and a delete.
      case "quest.add":
      case "quest.delete": {
        const value = m.fn === "quest.add" ? addQuest(args) : (deleteQuest(args.id), { kept: [] });
        history++;
        push("app", app());
        push("quest.catalog", QUEST_TOPICS["quest.catalog"]());
        return void reply(value);
      }
      // Other deletes: nothing kept (the stand-in doesn't take the record away).
      case "creature.delete":
      case "gameobject.delete":
      case "item.delete":
        return void reply({ kept: [] });
      case "edit.undo": {
        const topic = undoQuestAdd() ? "quest.catalog" : undoAdd() ? "item.catalog" : null;
        if (!topic) return void reply(null);
        history++;
        push("app", app());
        push(topic, { ...QUEST_TOPICS, ...ITEM_TOPICS }[topic]());
        return void reply(null);
      }
      default: {
        const it =
          questCall(m.fn as string, args) ??
          creatureCall(m.fn as string, args) ??
          goCall(m.fn as string, args) ??
          itemCall(m.fn as string, args) ??
          itemSetCall(m.fn as string, args, () => {
            history++;
            push("app", app());
            push("itemset.catalog", ITEMSET_TOPICS["itemset.catalog"]());
          }) ??
          suffixCall(m.fn as string, args, () => {
            history++;
            push("app", app());
            push("suffix.catalog", SUFFIX_TOPICS["suffix.catalog"]());
            push("names.dbc", ITEM_TOPICS["names.dbc"]());
          }) ??
          enchantCall(m.fn as string, args, () => {
            history++;
            push("app", app());
            push("enchant.catalog", ENCHANT_TOPICS["enchant.catalog"]());
            push("names.dbc", ITEM_TOPICS["names.dbc"]());
          }) ??
          spellCall(m.fn as string, args, () => {
            history++;
            push("app", app());
            push("spell.catalog", SPELL_TOPICS["spell.catalog"]());
            push("names.dbc", ITEM_TOPICS["names.dbc"]());
          }) ??
          factionCall(m.fn as string, args, () => {
            history++;
            push("app", app());
            push("faction.catalog", FACTION_TOPICS["faction.catalog"]());
          }) ??
          scriptCall(m.fn as string, args, () => {
            history++;
            push("app", app());
            push("script.catalog", SCRIPT_TOPICS["script.catalog"]());
          }) ??
          textCall(m.fn as string, args) ??
          conditionCall(m.fn as string, args, () => {
            history++;
            push("app", app());
            push("condition.catalog", CONDITION_TOPICS["condition.catalog"]());
          }) ??
          shellCall(m.fn as string, args, (topic) => push(topic, structuredClone(SHELL_TOPICS[topic]())));
        if (it) return void reply(it.value);
        console.info("forge (mock):", m.fn, args);
        return void reply(null);
      }
    }
  } catch (e) {
    later({ t: "reply", id: m.id, ok: false, error: (e as Error).message });
  }
}
