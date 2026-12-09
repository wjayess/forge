// The stand-in's side of forge's own interface (the bar, the status line, Settings, Servers,
// Changes, Find spawn, Add spawn, the minimap, the selection's card): made-up values
// kept in memory, so it can all be worked on in a browser.

type Topics = Record<string, () => unknown>;

const settings = {
  error: null as string | null,
  resolution: null as [number, number] | null,
  native: [1728, 1117],
  choices: [
    [1280, 720],
    [1440, 900],
    [1600, 900],
  ],
  view_distance: 200,
  max_fps: 0,
  volume: 50,
  waypoints_follow: true,
};

const CONF = { use_server_conf: true, host: "127.0.0.1", port: 3306, world_db: "mangos", patch: 10, user: "mangos", password: "", auto_connect: true };
const database = { form: { ...CONF }, conf: CONF, conf_error: null, state: "connected", text: "Connected: 127.0.0.1:3306/mangos (patch 1.12)" };

type Affected = { label: string; time: number; whole: boolean; cols: string[] };
type Change = { id: string; label: string; time: number; affected: Affected[]; rows: { head: string; how: string; cols: string[] }[] };
type Rec = { key: string; title: string; time: number; affected: Affected[]; changes: Change[] };
const changes = {
  folder: "/Users/someone/WoWServer/changes",
  records: [
    {
      key: "other creature_template 448 / 1", title: "creature_template 448 / 1", time: 1796550000, affected: [],
      changes: [{ id: "5", label: "Keep: creature_template 448 / 1", time: 1796550000, affected: [], rows: [{ head: "", how: "changed", cols: ["level_min 11 → 12", "level_max 11 → 12"] }] }],
    },
    {
      key: "creature 448", title: "Creature Hogger the Great (448)", time: 1796549500, affected: [],
      changes: [
        {
          id: "6", label: "Edit creature Hogger the Great (448)", time: 1796549500, affected: [],
          rows: [{ head: "", how: "changed", cols: ["faction 16 → 17"] }],
        },
        {
          id: "4", label: "Edit creature Hogger (448)", time: 1796549000,
          affected: [{ label: "Edit creature Hogger the Great (448)", time: 1796549500, whole: true, cols: ["faction"] }],
          rows: [
            { head: "creature_template 448 / 0", how: "changed", cols: ["name \"Hogger\" → \"Hogger the Great\""] },
            { head: "creature_template 448 / 1", how: "changed", cols: ["name \"Hogger\" → \"Hogger the Great\"", "faction 14 → 16"] },
          ],
        },
      ],
    },
    {
      key: "creature guid 80000", title: "Creature spawn Hogger (guid 80000)", time: 1796548000, affected: [],
      changes: [{ id: "3", label: "Move creature Hogger (guid 80000)", time: 1796548000, affected: [], rows: [{ head: "", how: "changed", cols: ["position_x -10125.3 → -10120.1", "position_y 656.4 → 660.2"] }] }],
    },
    {
      key: "quest 9000", title: "Quest A Stand-in Quest (9000)", time: 1796547000, affected: [],
      changes: [{ id: "2", label: "Add quest A Stand-in Quest (9000)", time: 1796547000, affected: [], rows: [{ head: "", how: "added", cols: [] }] }],
    },
    {
      key: "display 11", title: "Display 11 (Gnoll)", time: 1796540000, affected: [],
      changes: [{ id: "file:client/CreatureDisplayInfo/11.toml", label: "Edit display 11 (Gnoll)", time: 1796540000, affected: [], rows: [{ head: "", how: "changed", cols: ["ModelScale 1 → 1.2"] }] }],
    },
  ] as Rec[],
  outside: [
    { token: "a1", what: "item_template 25 / 0", how: "changed", detail: "forge changed this row too", clash: true, update: false },
    { token: "b1", what: "creature_template 299 / 0", how: "changed", detail: "faction 32 → 35, name \"Young Wolf\" → \"Tame Wolf\"", clash: false, update: false },
    { token: "b2", what: "creature 4000123", how: "added", detail: "", clash: false, update: false },
    { token: "b3", what: "npc_vendor 54 / 2488", how: "deleted", detail: "", clash: false, update: false },
    { token: "b4", what: "creature_template 448 / 0", how: "changed", detail: "dmg_min 30 → 34", clash: false, update: true },
  ],
  outside_total: 5,
  notes: [] as string[],
  scan: "",
  snapshot: { taken: 1796565780, rows: 967572, tables: 174 } as { taken: number; rows: number; tables: number } | null,
  busy: false,
  updates: {
    folder: "/Users/someone/WoWServer/src/VMaNGOS/sql/migrations",
    error: "",
    running: "",
    pending: [
      ["20261201093012", "world", "Fix Hogger's damage."],
      ["20261202120000", "characters", "Add a column for pet talents."],
      ["20261203105642", "world", "Fix Baron Rivendare only summoning one skeleton at a time."],
    ] as [string, string, string][],
  },
};
let conflict: unknown = null;

const card: unknown = { kind: "creature", name: "Hogger", subname: "", line: "Level 11  ·  Elite", entry: 448, guid: 80000, color: "rgb(255, 0, 0)" };

const TEMPLATES = [
  [0, 448, "Hogger", "", 11, 11, ""],
  [0, 197, "Marshal McBride", "", 20, 20, ""],
  [0, 1250, "Drake Lindgren", "General Goods Vendor", 10, 10, ""],
  [0, 46, "Murloc Forager", "", 9, 10, ""],
  [1, 2843, "Battered Chest", "", 0, 0, "Chest"],
  [1, 1731, "Copper Vein", "", 0, 0, "Chest"],
  [1, 176296, "Portal to Stormwind", "", 0, 0, "Spell caster"],
];
const SPAWNS: [string, string, number, number, string, number | null, number, number, number, number, string][] = [
  ["NPC", "Hogger", 448, 80000, "Eastern Kingdoms", 12, 0, -10125.3, 656.4, 36.1, "Elwynn Forest"],
  ["NPC", "Marshal McBride", 197, 79948, "Eastern Kingdoms", 240, 0, -8902.6, -162.6, 81.9, "Elwynn Forest"],
  ["GO", "Battered Chest", 2843, 30110, "Eastern Kingdoms", 310, 0, -9051.2, -322.8, 73.5, "Elwynn Forest"],
  ["NPC", "Yugrek", 11139, 80410, "Kalimdor", null, 1, 6723.0, -4649.0, 721.0, "Winterspring"],
];

const bar = {
  ready: true,
  selected: true,
  tool_busy: false,
  show: { creatures: true, gameobjects: true, names: true, object_names: false },
  counts: [48213, 20114],
  cities: ["Stormwind", "Ironforge", "Undercity", "Orgrimmar", "Thunder Bluff", "GM Island"],
  saved: [["Hogger's hill", "Eastern Kingdoms · -10266.00 630.00 26.00"]] as [string, string][],
  zone: "Elwynn Forest",
  map: "Eastern Kingdoms",
  play: { state: "running", error: null, playing: true, restart: true, stop: true, stale: true },
  changes: changes.records.reduce((n, r) => n + r.changes.length, 0),
  clashes: changes.outside_total,
};
const status = {
  left: [["Database: mangos@127.0.0.1:3306/mangos", "ok", ""], ["Login server: running", "ok", ""]],
  right: [["48213 creatures · 20114 gameobjects", "", "Spawns on this map"], ["Tiles 25/25 · 100% loaded", "", ""], ["Speed 30 yd/s", "", ""], ["120 fps", "", ""]],
};
const part = (text: string, tone: string, more: object = {}) => ({ text, tone, tag: null, paths: [["Conf", "/Users/someone/WoWServer/server/etc/mangosd.conf"]], log: ["World initialized.", "SERVER STARTUP TIME: 0 minutes 21 seconds"], ...more });
const servers = {
  login: part("Running", "ok", { tag: "port 3724", start: "Already running", stop: null }),
  world: part("Running", "ok", { tag: "port 8085", stale: true, start: "Already running", stop: null, restart: null }),
  game: part("Not running", "weak", { warn: null, paths: [], log: [], account: "", password: "" }),
};
// `#start` in the address shows the start menu (outside forge, to work on it).
const held = location.hash === "#start";
const start = {
  held,
  changed: false,
  restart: false,
  config: "/Users/someone/WoWServer/forge/forge.toml",
  client: { text: "../client", ok: true, note: "Client found: 12 MPQs in /Users/someone/WoWServer/client/Data" },
  server: { text: "../server", ok: true, note: "Server found: /Users/someone/WoWServer/server/bin/mangosd" },
  changes: held ? { text: "", ok: false, note: "" } : { text: "../changes", ok: true, note: "4 changed records" },
  ready: held ? { state: "waiting", note: "" } : { state: "ready", note: "4 changed records" },
  database: { form: { ...CONF }, conf: CONF, conf_error: null, ok: true },
  why: (held ? "Choose the changes folder." : null) as string | null,
  error: null,
};

export const SHELL_TOPICS: Topics = {
  start: () => start,
  bar: () => bar,
  status: () => status,
  tool: () => null,
  servers: () => servers,
  minimap: () => ({ map: 0, x: -8913, y: -133, facing: 0.8 }),
  loading: () => ({ active: false }),
  settings: () => settings,
  database: () => database,
  changes: () => changes,
  conflict: () => conflict,
  card: () => card,
  "spawn.templates": () => TEMPLATES,
};

/** Answers a shell call; `push(topic)` sends that topic again. `undefined` = not one of these. */
export function shellCall(fn: string, args: any, push: (topic: string) => void): { value: unknown } | undefined {
  const [group] = fn.split(".");
  if (!["settings", "find", "database", "changes", "history", "bar", "servers", "minimap", "start"].includes(group)) return undefined;
  switch (fn) {
    case "start.set":
      (start as any)[args.field].text = args.text;
      if (args.field === "changes") {
        const ok = String(args.text).trim() !== "";
        start.changes = { text: args.text, ok, note: ok ? "A new folder: no changes yet" : "" };
        start.ready = ok ? { state: "ready", note: "No changes yet" } : { state: "waiting", note: "" };
        start.why = ok ? null : "Choose the changes folder.";
      }
      start.changed = true;
      start.restart = args.field === "client";
      push("start");
      break;
    case "start.reset":
      if (start.held) break;
      start.client.text = "../client";
      start.server.text = "../server";
      start.changes.text = "../changes";
      start.changed = start.restart = false;
      push("start");
      break;
    case "start.continue":
      start.held = start.changed = start.restart = false;
      push("start");
      break;
    case "bar.show":
      (bar.show as any)[args.key] = args.on;
      push("bar");
      break;
    case "bar.save":
      bar.saved.push([args.name || bar.zone, "Eastern Kingdoms · -8913.00 -133.00 82.00"]);
      push("bar");
      return { value: `Saved ${args.name || bar.zone}.` };
    case "bar.unsave":
      bar.saved.splice(args.i, 1);
      push("bar");
      break;
    case "bar.where":
      return { value: { map: "0 · Eastern Kingdoms", zone: "Elwynn Forest", position: "-8913.23 -133.50 82.10", facing: "0.800", tile: "32_48" } };
    case "minimap.maps":
      return { value: [[0, "Eastern Kingdoms"], [1, "Kalimdor"], [36, "Deadmines"]] };
    case "minimap.tiles":
      return { value: { tiles: [], box: null, entrances: args.map === 36 ? [["Entrance", "The Deadmines  (-16.4, -383.1, 61.8)", -16.4, -383.1, 61.8]] : [], connected: true } };
    case "settings.set":
      (settings as any)[args.key] = args.value;
      push("settings");
      break;
    case "find.search": {
      const q = String(args.q).toLowerCase();
      const hits = SPAWNS.filter((s) => s[1].toLowerCase().includes(q) || String(s[2]) === q || String(s[3]) === q);
      return { value: { count: hits.length, hits } };
    }
    case "database.connect":
    case "database.save":
      database.form = { ...database.form, ...args.form };
      push("database");
      break;
    case "changes.restore":
      changes.records = changes.records
        .map((r) => ({ ...r, changes: r.changes.filter((c) => !(args.ids as string[]).includes(c.id)) }))
        .filter((r) => r.changes.length > 0);
      bar.changes = changes.records.reduce((n, r) => n + r.changes.length, 0);
      push("changes");
      push("bar");
      break;
    case "changes.settle":
    case "changes.keep":
    case "changes.discard":
      changes.outside = changes.outside.filter((c) => c.token !== args.token);
      changes.outside_total = changes.outside.length;
      bar.clashes = changes.outside_total;
      push("changes");
      push("bar");
      break;
    case "changes.updates":
    case "changes.updates_browse":
      push("changes");
      break;
    case "changes.import":
      changes.updates.running = "Running update 1 of 2…";
      push("changes");
      setTimeout(() => {
        changes.updates.running = "";
        changes.updates.pending = [];
        push("changes");
      }, 1500);
      break;
    case "changes.check":
    case "changes.snapshot":
      changes.scan = fn === "changes.check" ? "Checking…" : "Taking a snapshot…";
      push("changes");
      setTimeout(() => {
        changes.scan = "";
        if (fn === "changes.snapshot") {
          changes.outside = changes.outside.filter((c) => c.clash);
          changes.outside_total = changes.outside.length;
          changes.snapshot = { taken: Math.floor(Date.now() / 1000), rows: 967572, tables: 174 };
          bar.clashes = changes.outside_total;
          push("bar");
        }
        push("changes");
      }, 1200);
      break;
    case "history.undo":
    case "history.redo":
      break;
    case "history.conflict_done":
      conflict = null;
      push("conflict");
      break;
  }
  return { value: null };
}
