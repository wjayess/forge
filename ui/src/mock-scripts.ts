// Scripts' and texts' part of the stand-in for forge (mock.ts): what a step can do (a few of
// forge's commands, src/records/scripts/commands.rs), Hogger's two AI event scripts, a quest's
// start script, a lever's event script and two generic ones, the texts their Say steps show
// and a few stock lines, and how a script box, the Scripts window and the Texts window read
// and save them. Only reached outside forge.

type Cell = null | { i: number } | { u: number } | { f: number } | { s: string };
type WRow = [string, Cell][];

const TABLES: [string, string, string, boolean][] = [
  ["creature_ai_scripts", "AI event script", "What an AI event does (creature_ai_scripts): its steps, all at once, in order.", false],
  ["quest_start_scripts", "Quest start script", "What happens when a quest is taken (quest_start_scripts).", true],
  ["quest_end_scripts", "Quest end script", "What happens when a quest is turned in (quest_end_scripts).", true],
  ["gossip_scripts", "Gossip script", "What happens when a gossip menu shows, or an option of it is picked (gossip_scripts).", true],
  ["creature_spells_scripts", "Spell list script", "What happens when a spell of a creature's spell list is cast.", true],
  ["event_scripts", "Event script", "What happens when an event is sent (event_scripts).", true],
  ["generic_scripts", "Generic script", "A script other scripts start (generic_scripts).", true],
];

const COMMANDS = {
  commands: [
    [0, "Say", "Says, yells, whispers or emotes a text.", true, [
      ["datalong", "how", "choice:talk", "Say, yell, emote, whisper…"],
      ["dataint", "text", "text", "The words (broadcast_text)."],
      ["dataint2", "or", "text", "Another text to pick from at random; 0 = none."],
      ["dataint3", "or", "text", "Another text to pick from at random; 0 = none."],
      ["dataint4", "or", "text", "Another text to pick from at random; 0 = none."],
    ]],
    [1, "Emote", "Plays an emote.", false, [["datalong", "emote", "emote", "The emote played."], ["dataint", "at the target", "yesno", "Turns to the target first."]]],
    [15, "Cast a spell", "Casts a spell at the target.", true, [["datalong", "spell", "spell", "The spell."], ["datalong2", "flags", "flags:cast", "How it's cast."]]],
    [39, "Start a script", "Starts one of up to four generic scripts, by chance.", false, [], {
      kind: "script",
      help: "A generic_scripts id; 0 = none.",
      columns: [["datalong", "dataint"], ["datalong2", "dataint2"], ["datalong3", "dataint3"], ["datalong4", "dataint4"]],
    }],
  ],
  targets: [
    [0, "The one given", ["", ""], ["", ""]],
    [1, "Its current target", ["", ""], ["", ""]],
    [6, "The nearest enemy", ["select flags", "num"], ["", ""]],
  ],
  flags: [[1, "Swap source and target (before)"], [4, "Target itself"], [8, "Stop the script if it fails"]],
  options: {
    chat: [[0, "Say"], [1, "Yell"], [2, "Emote"]],
    talk: [[0, "As its text says"], [1, "Yell"], [2, "Emote"]],
    cast: [[1, "Interrupts its cast"], [2, "Triggered (free, instant)"]],
  },
  tables: TABLES,
};

const COLUMNS = ["id", "delay", "priority", "command", "datalong", "datalong2", "datalong3", "datalong4", "target_param1", "target_param2", "target_type", "data_flags", "dataint", "dataint2", "dataint3", "dataint4"];
function step(id: number, command: number, set: Record<string, number> = {}, comments = ""): WRow {
  const r: WRow = COLUMNS.map((c) => [c, c.startsWith("dataint") ? { i: set[c] ?? 0 } : { u: c === "id" ? id : c === "command" ? command : (set[c] ?? 0) }]);
  for (const c of ["x", "y", "z", "o"]) r.push([c, { f: 0 }]);
  r.push(["condition_id", { u: 0 }], ["comments", { s: comments }]);
  return r;
}
const text = (entry: number, male: string, chat = 0): WRow => [
  ["entry", { u: entry }],
  ["male_text", { s: male }],
  ["female_text", { s: "" }],
  ["chat_type", { u: chat }],
  ["sound_id", { u: 0 }],
  ["language_id", { u: 0 }],
  ...[1, 2, 3].flatMap((k): WRow => [[`emote_id${k}`, { u: 0 }], [`emote_delay${k}`, { u: 0 }]]),
];
const textLocales = (entry: number): WRow => [["entry", { u: entry }], ...[1, 2, 3, 4, 5, 6, 7, 8].flatMap((k): WRow => [[`male_text_loc${k}`, null], [`female_text_loc${k}`, null]])];

/** Every script by table/id, and its users. */
const scripts = new Map<string, { rows: WRow[]; users: [string, number, string][] }>([
  ["creature_ai_scripts/44801", { rows: [step(44801, 15, { datalong: 8599, target_type: 1 }, "Hogger - Cast Enrage"), step(44801, 0, { dataint: 1001 }, "Hogger - Emote"), step(44801, 39, { datalong: 1, dataint: 50, datalong2: 2, dataint2: 50 }, "Hogger - Cheer or wave")], users: [["creature", 448, "Event 44801 of Hogger (448)"]] }],
  ["creature_ai_scripts/44802", { rows: [step(44802, 0, { dataint: 1002 }, "Hogger - Yell on Aggro")], users: [["creature", 448, "Event 44802 of Hogger (448)"]] }],
  ["quest_start_scripts/176", { rows: [step(176, 0, { datalong: 0, dataint: 1003 }, "Dughan - Say"), step(176, 1, { delay: 2, datalong: 25 }, "Dughan - Point")], users: [["quest", 176, "Quest Wanted: \"Hogger\" (176)"]] }],
  ["event_scripts/77", { rows: [step(77, 1, { datalong: 4 }, "Lever - Open the gate")], users: [["object", 300, "Rusty Lever (300)"]] }],
  ["generic_scripts/1", { rows: [step(1, 1, { datalong: 5 }, "Cheer")], users: [] }],
  ["generic_scripts/2", { rows: [step(2, 1, { datalong: 3 }, "Wave")], users: [] }],
]);
const texts = new Map<number, WRow>([
  [1001, text(1001, "%s becomes enraged!", 2)],
  [1002, text(1002, "Grrrr... fresh meat!", 1)],
  [1003, text(1003, "Be careful out there, $N.")],
  [1191, text(1191, "%s goes into a frenzy!", 2)],
  [1925, text(1925, "I'll crush you!", 1)],
  [1926, text(1926, "Me smash! You die!", 1)],
]);
const nextText = () => Math.max(...texts.keys()) + 1;
const cellOf = (r: WRow, col: string) => r.find((c) => c[0] === col)?.[1] as { u: number; s: string; i: number } | undefined;
const idOf = (r: WRow) => (r[0][1] as { u: number }).u;
const sayTexts = (rows: WRow[]) =>
  rows.flatMap((r) => (cellOf(r, "command")!.u === 0 ? ["dataint", "dataint2", "dataint3", "dataint4"].map((c) => cellOf(r, c)!.i).filter((b) => b > 0) : []));
const keyOf = (table: string, id: number) => (TABLES.findIndex(([t]) => t === table) + 1) * 100_000_000 + id;

function read(table: string, id: number) {
  const s = scripts.get(`${table}/${id}`) ?? { rows: [], users: [] };
  return {
    table,
    id,
    record: { parts: [{ table, rows: s.rows }], defaults: [[table, step(0, 0)]], limits: [] },
    users: s.users,
  };
}

/** Write a script's rows as the page sent them. */
function write(table: string, id: number, record: any) {
  const rows: WRow[] = record.parts.find((p: any) => p.table === table)?.rows ?? [];
  const users = scripts.get(`${table}/${id}`)?.users ?? [];
  if (rows.length === 0) scripts.delete(`${table}/${id}`);
  else scripts.set(`${table}/${id}`, { rows, users });
}

// ── Texts ─────────────────────────────────────────────────────────────────────────────────

/** Stock lines said in many places besides these scripts (forge counts them over the world). */
const SAID_ELSEWHERE: [number, [string, number, string][]][] = [
  [1191, [["creature", 448, "Greets with it: Hogger (448)"], ["note", 0, "npc_text 4180 (no gossip menu shows it)"]]],
  [1925, [["creature", 1286, "Offers it as a gossip option: Edna Mullby (1286)"]]],
];
const wordsOf = (r: WRow) => cellOf(r, "male_text")?.s || cellOf(r, "female_text")?.s || "";
export const textCatalog = () => [...texts].map(([id, r]) => [id, wordsOf(r).replace(/\s+/g, " "), cellOf(r, "chat_type")?.u ?? 0]);
const textLocaleRows = new Map<number, WRow>();

/** Who shows text `id`: the scripts whose Say steps name it, and the stock places. */
function textUsers(id: number): [string, number, string][] {
  const out: [string, number, string][] = [];
  for (const [k, s] of scripts) {
    if (!sayTexts(s.rows).includes(id)) continue;
    const [table, sid] = [k.split("/")[0], Number(k.split("/")[1])];
    const title = TABLES.find(([t]) => t === table)?.[1] ?? table;
    const note = cellOf(s.rows[0], "comments")?.s;
    out.push(["script", keyOf(table, sid), `Says it: ${title} ${sid}${note ? `: ${note}` : ""}`]);
  }
  return out.concat(SAID_ELSEWHERE.find(([b]) => b === id)?.[1] ?? []);
}

function readText(id: number) {
  const r = texts.get(id);
  if (!r) throw new Error(`there is no text ${id}`);
  const loc = textLocaleRows.get(id);
  return {
    id,
    users: textUsers(id),
    record: {
      parts: [{ table: "broadcast_text", rows: [r] }, { table: "locales_broadcast_text", rows: loc ? [loc] : [] }],
      defaults: [["broadcast_text", text(0, "")], ["locales_broadcast_text", textLocales(0)]],
      limits: [],
    },
  };
}

export const scriptCatalog = () => ({
  tables: TABLES,
  scripts: [...scripts].map(([k, s]) => {
    const [table, id] = [k.split("/")[0], Number(k.split("/")[1])];
    const note = (s.rows[0]?.find((c) => c[0] === "comments")?.[1] as { s: string } | undefined)?.s ?? "";
    return [keyOf(table, id), table, id, s.rows.length, note, s.users.length, s.users[0]?.[2] ?? ""];
  }),
});

/** The calls script boxes and the Scripts window make; `changed`: the list changed. */
export function scriptCall(fn: string, args: any, changed: () => void): { value: unknown } | null {
  const unpack = (key: number): [string, number] => [TABLES[Math.floor(key / 100_000_000) - 1][0], key % 100_000_000];
  switch (fn) {
    case "script.commands":
      return { value: COMMANDS };
    case "script.texts":
      return { value: textCatalog() };
    case "script.read":
      return { value: read(args.table, args.id) };
    case "script.free": {
      const taken = (id: number) => scripts.has(`${args.table}/${id}`) || (args.avoid ?? []).includes(id);
      let id = args.prefer > 0 && !taken(args.prefer) ? args.prefer : 1;
      while (taken(id)) id++;
      return { value: id };
    }
    case "script.index":
      return { value: scriptCatalog().scripts.filter(([, t]) => t === args.table).map(([, , id, n, note, users, first]) => [id, n, note, users, first]) };
    case "script.load": {
      const [table, id] = unpack(args.id);
      return { value: { ...read(table, id), id: args.id } };
    }
    case "script.save": {
      const [table, id] = unpack(args.id);
      write(table, id, args.record);
      console.info("forge (mock) history:", args.label);
      changed();
      return { value: { saved: true, record: { ...read(table, id), id: args.id } } };
    }
    case "script.next_id": {
      let id = 1;
      while (scripts.has(`generic_scripts/${id}`)) id++;
      return { value: id };
    }
    case "script.add": {
      let id = 1;
      while (scripts.has(`generic_scripts/${id}`)) id++;
      scripts.set(`generic_scripts/${id}`, { rows: [step(id, args.command, {}, args.comment)], users: [] });
      changed();
      return { value: keyOf("generic_scripts", id) };
    }
  }
  return null;
}

/** The calls the Texts window makes; `changed`: the list changed. */
export function textCall(fn: string, args: any, changed: () => void): { value: unknown } | null {
  switch (fn) {
    case "text.load":
      return { value: readText(args.id) };
    case "text.save": {
      const rows = (t: string): WRow[] => args.record.parts.find((p: any) => p.table === t)?.rows ?? [];
      texts.set(args.id, rows("broadcast_text")[0]);
      const loc = rows("locales_broadcast_text")[0];
      if (loc) textLocaleRows.set(args.id, loc);
      console.info("forge (mock) history:", args.label);
      changed();
      return { value: { saved: true, record: readText(args.id) } };
    }
    case "text.next_id":
      return { value: nextText() };
    case "text.add": {
      const id = nextText();
      texts.set(id, text(id, args.words, args.chat_type));
      changed();
      return { value: id };
    }
    case "text.plan_delete": {
      const users = textUsers(args.id);
      const words = wordsOf(texts.get(args.id)!);
      return { value: { entry: args.id, name: `text "${words.length > 40 ? `${words.slice(0, 40)}…` : words}"`, spawns: 0, blockers: users.map(([, , line]) => `${line}.`), fixable: [], always: ["its words (1 row)"], notes: [], lists: [], quests: [] } };
    }
    case "text.delete":
      texts.delete(args.id);
      textLocaleRows.delete(args.id);
      changed();
      return { value: { kept: [] } };
  }
  return null;
}

/** The scripts a record's save carries (`args.scripts`), written as forge would. */
export function saveScripts(list: any[] | undefined) {
  for (const s of list ?? []) write(s.table, s.id, s.after);
}

export const SCRIPT_TOPICS: Record<string, () => unknown> = {
  "script.catalog": scriptCatalog,
  "text.catalog": textCatalog,
  "names.objects": () => [[1731, "Copper Vein"], [2843, "Battered Chest"]],
};
