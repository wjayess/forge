// The stand-in's side of forge's own interface (the bar, the status line, Settings, Servers,
// Publish, Find spawn, History, Add spawn, the minimap, the selection's card): made-up values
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

const CONF = { use_server_conf: true, host: "127.0.0.1", port: 3306, world_db: "mangos", patch: 10, user: "forge", password: "", auto_connect: true };
const database = { form: { ...CONF }, conf: CONF, conf_error: null, state: "connected", text: "Connected: 127.0.0.1:3306/forge_world (patch 1.12)" };

const sandbox = {
  state: "ready",
  built: "2026-12-01 21:14",
  progress: null as { stage: string; done: number; total: number } | null,
  realm_busy: false,
};

type Entry = { id: number; created: string; label: string; state: string; note: string | null; targets: [string, number, number, number][] };
const entries: Entry[] = [
  { id: 14, created: "2026-12-05 01:12", label: "Edit creature Hogger (448)", state: "applied", note: null, targets: [["creature_template", 0, 1, 0], ["creature_loot_template", 2, 1, 0]] },
  { id: 13, created: "2026-12-05 00:58", label: "Move creature Hogger (guid 80000)", state: "applied", note: null, targets: [["creature", 0, 1, 0]] },
  { id: 12, created: "2026-12-04 23:40", label: "Add quest A Stand-in Quest (9000)", state: "undone", note: null, targets: [["quest_template", 1, 0, 0], ["creature_questrelation", 1, 0, 0]] },
  { id: 11, created: "2026-12-04 22:02", label: "Edit display 11 (Gnoll)", state: "broken", note: "the patch file changed outside forge", targets: [["client/Data/patch-F.MPQ", 0, 1, 0]] },
];
const published: Entry[] = [{ id: 3, created: "2026-12-03 19:20", label: "Publish 4 records", state: "applied", note: null, targets: [["creature", 1, 2, 0], ["custom-sql/creature/80000-hogger.sql", 1, 0, 0]] }];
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
const SPAWNS: [number, string, string, number, number, number][] = [
  [0, "NPC", "Hogger", 448, 80000, 12],
  [1, "NPC", "Marshal McBride", 197, 79948, 240],
  [2, "GO", "Battered Chest", 2843, 30110, 310],
  [3, "NPC", "Murloc Forager", 46, 80410, 505],
];

const bar = {
  sandbox: true,
  selected: true,
  tool_busy: false,
  show: { creatures: true, gameobjects: true, names: true, object_names: false },
  counts: [48213, 20114],
  cities: ["Stormwind", "Ironforge", "Undercity", "Orgrimmar", "Thunder Bluff", "GM Island"],
  saved: [["Hogger's hill", "Eastern Kingdoms · -10266.00 630.00 26.00"]] as [string, string][],
  zone: "Elwynn Forest",
  map: "Eastern Kingdoms",
  play: { state: "idle" },
  live: { state: "idle" },
  pending: null as number | null,
};
const status = {
  left: [["Database: forge@127.0.0.1:3306/forge_world", "ok", ""], ["Sandbox", "ok", "forge reads and edits the sandbox, never the real server"], ["Login server: running", "ok", ""]],
  right: [["48213 creatures · 20114 gameobjects", "", "Spawns on this map"], ["Tiles 25/25 · 100% loaded", "", ""], ["Speed 30 yd/s", "", ""], ["120 fps", "", ""]],
};
const part = (text: string, tone: string, more: object = {}) => ({ text, tone, tag: null, paths: [["Conf", "/Users/someone/WoWServer/server/etc/mangosd.conf"]], log: ["World initialized.", "SERVER STARTUP TIME: 0 minutes 21 seconds"], ...more });
const servers = {
  login: part("Running", "ok", { tag: "port 3724", start: "Already running", stop: null }),
  realm: part("Stopped", "weak", { name: "Forge Test", tag: "realm 2, port 8086", changes: 0, progress: null, start: null, stop: "Not running", restart: "Not running", reset: null, missing: null, log: [] }),
  world: part("Stopped", "weak", { tag: "port 8085", start: null, stop: "Not running", log: [] }),
  sandbox_game: part("Not running", "weak", { warn: null, log: [] }),
  live_game: part("Not running", "weak", { paths: [], log: [] }),
};
const publish = {
  sql_dir: "/Users/someone/WoWServer/custom-sql",
  real_up: true,
  state: "ready",
  error: null,
  about: { can_write: true, real_db: "mangos", grant: null, skipped: [], files: false },
  busy: false,
};
let records: [string, string, number, boolean, string | null][] = [
  ["creature_template/448", "Change creature Hogger (448)", 3, false, "creature_template/448-hogger.sql"],
  ["creature/80000", "Move creature Hogger (guid 80000)", 1, false, "creature/80000-hogger.sql"],
  ["quest/9000", "Add quest A Stand-in Quest (9000)", 2, false, "quest/9000-a-stand-in-quest.sql"],
  ["item_template/25", "Change item Worn Shortsword (25)", 1, true, "item_template/25-worn-shortsword.sql"],
];

// `#start` in the address shows the start menu (outside forge, to work on it).
const held = location.hash === "#start";
const start = {
  held,
  changed: false,
  restart: false,
  config: "/Users/someone/WoWServer/forge/forge.toml",
  client: { text: "../client", ok: true, note: "Client found: 12 MPQs in /Users/someone/WoWServer/client/Data" },
  server: { text: "../server", ok: true, note: "Server found: /Users/someone/WoWServer/server/bin/mangosd" },
  sandbox: held
    ? { state: "missing", note: "The sandbox hasn't been built yet.", history: 3, progress: null as object | null }
    : { state: "waiting", note: "", history: 0, progress: null as object | null },
  database: { form: { ...CONF }, conf: CONF, conf_error: null, ok: true },
  why: (held ? "The sandbox hasn't been built yet." : null) as string | null,
  error: null,
};

export const SHELL_TOPICS: Topics = {
  start: () => start,
  bar: () => bar,
  status: () => status,
  tool: () => null,
  servers: () => servers,
  "play.ask": () => null,
  publish: () => publish,
  "publish.records": () => records,
  minimap: () => ({ map: 0, x: -8913, y: -133, facing: 0.8 }),
  loading: () => ({ active: false }),
  settings: () => settings,
  database: () => database,
  sandbox: () => sandbox,
  history: () => ({ entries, published, publish_busy: false }),
  conflict: () => conflict,
  card: () => card,
  "spawn.templates": () => TEMPLATES,
};

/** Answers a shell call; `push(topic)` sends that topic again. `undefined` = not one of these. */
export function shellCall(fn: string, args: any, push: (topic: string) => void): { value: unknown } | undefined {
  const [group] = fn.split(".");
  if (!["settings", "find", "database", "sandbox", "history", "bar", "servers", "publish", "minimap", "start"].includes(group)) return undefined;
  switch (fn) {
    case "start.set":
      (start as any)[args.field].text = args.text;
      start.changed = true;
      start.restart = args.field === "client";
      push("start");
      break;
    case "start.reset":
      if (start.held) break;
      start.client.text = "../client";
      start.server.text = "../server";
      start.changed = start.restart = false;
      push("start");
      break;
    case "start.continue":
      start.held = start.changed = start.restart = false;
      push("start");
      break;
    case "start.build":
      start.sandbox = { ...start.sandbox, state: "building", note: "Building the sandbox…", progress: { stage: "Copying mangos: creature_template", done: 40, total: 190 } };
      start.why = "The sandbox is being built…";
      push("start");
      setTimeout(() => {
        start.sandbox = { ...start.sandbox, state: "ready", note: "Built just now", progress: null };
        start.why = null;
        push("start");
      }, 2500);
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
    case "bar.pending":
      bar.pending = records.length;
      push("bar");
      break;
    case "bar.where":
      return { value: { map: "0 · Eastern Kingdoms", zone: "Elwynn Forest", position: "-8913.23 -133.50 82.10", facing: "0.800", tile: "32_48" } };
    case "publish.go":
      records = records.filter((r) => !args.picks.includes(r[0]));
      bar.pending = records.length;
      push("publish.records");
      push("bar");
      break;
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
      const hits = SPAWNS.filter((s) => s[2].toLowerCase().includes(q) || String(s[3]) === q || String(s[4]) === q);
      return { value: { count: hits.length, hits } };
    }
    case "database.connect":
    case "database.save":
      database.form = { ...database.form, ...args.form };
      push("database");
      break;
    case "sandbox.build": {
      const stages = ["Copying creature_template", "Copying quest_template", "Linking the client's data", "Making the history's changes again"];
      stages.forEach((stage, i) =>
        setTimeout(() => {
          sandbox.state = "building";
          sandbox.progress = { stage, done: i + 1, total: stages.length };
          push("sandbox");
        }, 600 * i),
      );
      setTimeout(() => {
        sandbox.state = "ready";
        sandbox.built = "just now";
        sandbox.progress = null;
        push("sandbox");
      }, 600 * stages.length);
      break;
    }
    case "history.undo":
    case "history.redo": {
      const ids: number[] = args.ids;
      // Undoing the move while the later edit stands is refused, as forge would.
      if (fn === "history.undo" && ids.length === 1 && ids[0] === 13 && entries[0].state === "applied") {
        conflict = { redo: false, id: 13, label: entries[1].label, message: "a later change touched the same rows", blockers: [[14, entries[0].label]] };
        push("conflict");
        break;
      }
      for (const e of entries) if (ids.includes(e.id)) e.state = fn === "history.undo" ? "undone" : "applied";
      push("history");
      break;
    }
    case "history.conflict_done":
      conflict = null;
      push("conflict");
      break;
    case "history.unpublish":
      for (const e of published) if (e.id === args.id) e.state = "undone";
      push("history");
      break;
  }
  return { value: null };
}
