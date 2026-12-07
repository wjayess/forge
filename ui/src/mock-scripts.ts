// Scripts' part of the stand-in for forge (mock.ts): what a step can do (a few of forge's
// commands, src/records/scripts/commands.rs), Hogger's two AI event scripts, a quest's start
// script, a lever's event script and a generic one, with the words their Say steps show (Hogger's
// yell is said in other places too), and how a script box and the Scripts window read and save
// them. Only reached outside forge.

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
      ["datalong", "how", "choice:chat", "Say, yell, emote, whisper…"],
      ["dataint", "text", "text", "The words (broadcast_text)."],
      ["dataint2", "or", "text", "Another text to pick from at random; 0 = none."],
      ["dataint3", "or", "text", "Another text to pick from at random; 0 = none."],
      ["dataint4", "or", "text", "Another text to pick from at random; 0 = none."],
    ]],
    [1, "Emote", "Plays an emote.", false, [["datalong", "emote", "emote", "The emote played."], ["dataint", "at the target", "yesno", "Turns to the target first."]]],
    [15, "Cast a spell", "Casts a spell at the target.", true, [["datalong", "spell", "spell", "The spell."], ["datalong2", "flags", "flags:cast", "How it's cast."]]],
    [39, "Start a script", "Starts one of up to four generic scripts, by chance.", false, [["datalong", "1st", "script", "A generic_scripts id."], ["dataint", "chance", "pct", "Its chance."]]],
  ],
  targets: [
    [0, "The one given", ["", ""], ["", ""]],
    [1, "Its current target", ["", ""], ["", ""]],
    [6, "The nearest enemy", ["select flags", "num"], ["", ""]],
  ],
  flags: [[1, "Swap source and target (before)"], [4, "Target itself"], [8, "Stop the script if it fails"]],
  options: {
    chat: [[0, "Say"], [1, "Yell"], [2, "Emote"]],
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
const text = (entry: number, male: string): WRow => [["entry", { u: entry }], ["male_text", { s: male }], ["female_text", { s: "" }]];

/** Every script by table/id, and its users. */
const scripts = new Map<string, { rows: WRow[]; users: [string, number, string][] }>([
  ["creature_ai_scripts/44801", { rows: [step(44801, 15, { datalong: 8599, target_type: 1 }, "Hogger - Cast Enrage"), step(44801, 0, { datalong: 2, dataint: 1001 }, "Hogger - Emote")], users: [["creature", 448, "Event 44801 of Hogger (448)"]] }],
  ["creature_ai_scripts/44802", { rows: [step(44802, 0, { datalong: 1, dataint: 1002 }, "Hogger - Yell on Aggro")], users: [["creature", 448, "Event 44802 of Hogger (448)"]] }],
  ["quest_start_scripts/176", { rows: [step(176, 0, { datalong: 0, dataint: 1003 }, "Dughan - Say"), step(176, 1, { delay: 2, datalong: 25 }, "Dughan - Point")], users: [["quest", 176, "Quest Wanted: \"Hogger\" (176)"]] }],
  ["event_scripts/77", { rows: [step(77, 1, { datalong: 4 }, "Lever - Open the gate")], users: [["object", 300, "Rusty Lever (300)"]] }],
  ["generic_scripts/1", { rows: [step(1, 1, { datalong: 5 }, "Cheer")], users: [] }],
]);
const texts = new Map<number, WRow>([
  [1001, text(1001, "%s becomes enraged!")],
  [1002, text(1002, "Grrrr... fresh meat!")],
  [1003, text(1003, "Be careful out there, $N.")],
]);
/** How many places outside a script say each text, as forge counts them. */
const SAID_ELSEWHERE = new Map([[1002, 3]]);
const nextText = () => Math.max(...texts.keys()) + 1;
const idOf = (r: WRow) => (r[0][1] as { u: number }).u;
const sayTexts = (rows: WRow[]) =>
  rows.flatMap((r) => (r.find((c) => c[0] === "command")![1] as { u: number }).u === 0 ? ["dataint", "dataint2", "dataint3", "dataint4"].map((c) => (r.find((x) => x[0] === c)![1] as { i: number }).i).filter((b) => b > 0) : []);
const keyOf = (table: string, id: number) => (TABLES.findIndex(([t]) => t === table) + 1) * 100_000_000 + id;

function read(table: string, id: number) {
  const s = scripts.get(`${table}/${id}`) ?? { rows: [], users: [] };
  const say = [...new Set(sayTexts(s.rows))];
  return {
    table,
    id,
    record: {
      parts: [{ table, rows: s.rows }, { table: "broadcast_text", rows: say.map((b) => texts.get(b)).filter((r) => r) }, { table: "locales_broadcast_text", rows: [] }],
      defaults: [[table, step(0, 0)], ["broadcast_text", text(0, "")], ["locales_broadcast_text", [["entry", { u: 0 }]]]],
      limits: [],
    },
    users: s.users,
    elsewhere: say.filter((b) => SAID_ELSEWHERE.has(b)).map((b) => [b, SAID_ELSEWHERE.get(b)]),
    next_broadcast: nextText(),
  };
}

/** Write a script's rows and the texts they show as the page sent them. */
function write(table: string, id: number, record: any) {
  const rows: WRow[] = record.parts.find((p: any) => p.table === table)?.rows ?? [];
  const users = scripts.get(`${table}/${id}`)?.users ?? [];
  if (rows.length === 0) scripts.delete(`${table}/${id}`);
  else scripts.set(`${table}/${id}`, { rows, users });
  for (const r of record.parts.find((p: any) => p.table === "broadcast_text")?.rows ?? []) texts.set(idOf(r), r);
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

/** The scripts a record's save carries (`args.scripts`), written as forge would. */
export function saveScripts(list: any[] | undefined) {
  for (const s of list ?? []) write(s.table, s.id, s.after);
}

export const SCRIPT_TOPICS: Record<string, () => unknown> = {
  "script.catalog": scriptCatalog,
  "names.objects": () => [[1731, "Copper Vein"], [2843, "Battered Chest"]],
};
