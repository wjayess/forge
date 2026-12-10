// The bar along the top: everything forge does, one menu away.
//
//   Edit ▾ │ World ▾ │ Windows ▾ (Editors ⏵, Minimap, Settings…) │ Help ▾ │ … │
//   where you are ▾ │ Changes (N) │ ▶ Play  ↻  ■
//
// forge keeps the "bar" topic current (`src/web/bar.rs`); the buttons open the page's windows
// or call `bar.*`.

import { useEffect, useState } from "react";
import { call, NEEDS_DATABASE, useTopic } from "../bridge";
import { Copy, Menu, MenuItem, SubMenu, Surface } from "../kit/basics";
import { Check, TextBox } from "../kit/boxes";
import { notify } from "../kit/toasts";
import { openWindow } from "../kit/windows";

type Game = {
  state: "idle" | "waiting" | "running" | "failed";
  error?: string | null;
  /** The game is open or opening: ▶ Play is off. */
  playing: boolean;
  /** Something forge started is running that Restart / Stop would act on. */
  restart: boolean;
  stop: boolean;
  /** The server hasn't read forge's latest changes: Restart is yellow. */
  stale: boolean;
};
export type Bar = {
  /** The database is connected: editing works. */
  ready: boolean;
  selected: boolean;
  tool_busy: boolean;
  show: { creatures: boolean; gameobjects: boolean; names: boolean; object_names: boolean };
  /** Spawns on this map: creatures, gameobjects. */
  counts: [number, number];
  cities: string[];
  /** Saved places: name, where (shown on hover). */
  saved: [string, string][];
  zone: string | null;
  map: string | null;
  play: Game;
  /** Changed records in the changes folder. */
  changes: number;
  /** Rows changed outside forge, waiting for an answer in the Changes window. */
  clashes: number;
};
type Where = { map: string | null; zone: string | null; position: string; facing: string; tile: string };

/** A `bar.*` call; a refusal or an answer in words is shown as a toast. */
const run = (fn: string, args: object = {}) =>
  void call<string | null>(fn, args).then(
    (said) => typeof said === "string" && notify(said),
    (e) => notify((e as Error).message),
  );

const EDITORS: [string, string, string][] = [
  ["Creatures", "creatures", "NPCs and monsters: who they are, how they fight, what they drop, what they say"],
  ["Gameobjects", "gameobjects", "Chests, doors, quest objects, herbs and veins"],
  ["Items", "items", "Everything a player can carry"],
  ["Item sets", "itemsets", "Sets of items: their pieces, and what wearing several gives"],
  ["Random suffixes", "suffixes", 'What an item can drop with after its name ("of the Owl"), and what each gives'],
  ["Enchantments", "enchants", 'What a random suffix or an enchanting spell puts on an item ("+3 Intellect")'],
  ["Spells", "spells", "What is cast: by players, creatures, items and enchantments"],
  ["Quests", "quests", "Quests: who gives them, what they ask, what they give"],
  ["Displays", "displays", "Creature looks: model, skins, humanoid look, voice, sizes"],
  ["Factions", "factions", "Who sides with whom: names, reputation, friends and enemies"],
  ["Scripts", "scripts", "Every script (AI events', quests', gossip's…): its steps and who runs it"],
  ["Conditions", "conditions", "The checks loot, gossip, AI events, scripts and quests name: what each checks, and who uses it"],
];


const edit = (fn: string) => void call(fn).catch((e) => notify((e as Error).message));

function EditMenu({ bar }: { bar: Bar }) {
  const off = bar.ready ? null : NEEDS_DATABASE;
  return (
    <Menu label="Edit" hover="Undo and redo" width={260}>
      {(close) => (
        <>
          <MenuItem label="Undo" keys="Ctrl/⌘+Z" off={off} hover="Take back the last change made since forge opened" onPick={() => (close(), edit("edit.undo"))} />
          <MenuItem label="Redo" keys="Ctrl/⌘+Shift+Z" off={off} hover="Make the last undone change again" onPick={() => (close(), edit("edit.redo"))} />
        </>
      )}
    </Menu>
  );
}

function WindowsMenu() {
  return (
    <Menu label="Windows" hover="The editors, the minimap and forge's settings" width={220}>
      {(close) => (
        <>
          <SubMenu label="Editors" hover="Creatures, gameobjects, items, item sets, quests, displays, factions, scripts and conditions" width={200}>
            {EDITORS.map(([label, window, hover]) => (
              <MenuItem key={window} label={label} hover={hover} onPick={() => (close(), void openWindow(window))} />
            ))}
          </SubMenu>
          <MenuItem label="Minimap" keys="M" hover="The map from above: click it to go there" onPick={() => (close(), toggleMinimap())} />
          <div className="hline" />
          <MenuItem label="Settings…" hover="forge's window, keys, folders, database and servers" onPick={() => (close(), void openWindow("settings"))} />
        </>
      )}
    </Menu>
  );
}

function HelpMenu() {
  return (
    <Menu label="Help" hover="How to get around" width={200}>
      {(close) => <MenuItem label="Controls…" hover="Every key and mouse action (Settings › Keybinds)" onPick={() => (close(), void openWindow("settings", { tab: "keybinds" }))} />}
    </Menu>
  );
}

function WorldMenu({ bar }: { bar: Bar }) {
  const [go, setGo] = useState("");
  const [name, setName] = useState("");
  const spawn = !bar.ready ? NEEDS_DATABASE : !bar.selected ? "Select a spawn first" : null;
  const show = (key: keyof Bar["show"], label: string, title: string) => (
    <div className="menu-note">
      <Check value={bar.show[key]} label={label} title={title} onChange={(on) => run("bar.show", { key, on })} />
    </div>
  );
  return (
    <Menu label="World" hover="Spawns, going places and what the world shows" width={300}>
      {(close) => {
        const jump = (fn: string, args: object) => (close(), run(fn, args));
        return (
          <>
            <div className="menu-sub">Spawns</div>
            <MenuItem label="✚ Add spawn…" keys="N" off={bar.ready ? null : NEEDS_DATABASE} hover="Pick a creature or gameobject, then place it in the world" onPick={() => (close(), void openWindow("add-spawn"))} />
            <MenuItem label="Snap to ground" keys="B" off={spawn ?? (bar.tool_busy ? "Press B while moving it" : null)} hover="Drop the selected spawn onto the floor under it" onPick={() => jump("bar.snap", {})} />
            <MenuItem label="🗑 Delete spawn" keys="Del" off={spawn} hover="Delete the selected spawn and everything hanging off it (Undo brings it back)" onPick={() => jump("bar.delete", {})} />
            <div className="hline" />
            <div className="menu-sub">Go to</div>
            <MenuItem label="🔍 Find spawn…" keys="Ctrl/⌘+F" hover="This map's spawns by name, entry or guid" onPick={() => (close(), void openWindow("find"))} />
            <div className="menu-note row">
              <TextBox value={go} placeholder="x y z [map]" onChange={setGo} />
              <button
                disabled={go.trim() === ""}
                title="Go to the position typed or pasted in the box: x y z, and a map's number to change map"
                onClick={() =>
                  void call("bar.go", { text: go }).then(
                    () => (setGo(""), close()),
                    (e) => notify((e as Error).message),
                  )
                }
              >
                Go
              </button>
            </div>
            <div className="menu-note bar-places">
              {bar.cities.map((city, i) => (
                <button key={city} className="small" onClick={() => jump("bar.city", { i })}>
                  {city}
                </button>
              ))}
            </div>
            {bar.saved.map(([place, where], i) => (
              <div key={i} className="menu-item menu-line" title={where} onClick={() => jump("bar.saved", { i })}>
                <span className="cut">{place}</span>
                <button
                  className="icon"
                  title={`Forget ${place}`}
                  onClick={(e) => {
                    e.stopPropagation();
                    run("bar.unsave", { i });
                  }}
                >
                  🗑
                </button>
              </div>
            ))}
            <div className="menu-note row">
              <TextBox value={name} placeholder={bar.zone ?? "A name for this place"} onChange={setName} />
              <button title="Save where the camera is now, to come back to it from this menu" onClick={() => (run("bar.save", { name }), setName(""))}>
                ✚ Save place
              </button>
            </div>
            <div className="hline" />
            <div className="menu-sub">Show</div>
            {show("creatures", `Creatures (${bar.counts[0].toLocaleString()})`, "Creature spawns on this map")}
            {show("gameobjects", `Gameobjects (${bar.counts[1].toLocaleString()})`, "Gameobject spawns on this map")}
            {show("names", "Names", "Names over the spawns near the camera, as in game")}
            {show("object_names", "Gameobject names", "Names over gameobjects too (the game never shows these)")}
          </>
        );
      }}
    </Menu>
  );
}

/** Opens or closes the minimap (it listens for this, as it does for M). */
const toggleMinimap = () => window.dispatchEvent(new Event("forge-minimap"));

/** Where the camera is: the zone (or map) as the button, every value with its 📋 under it. */
function WhereMenu({ bar }: { bar: Bar }) {
  const [open, setOpen] = useState(0);
  return (
    <Menu label={<>{bar.zone ?? bar.map ?? "Nowhere"} <span className="weak">⏷</span></>} hover="Where the camera is" width={340} onOpen={() => setOpen((n) => n + 1)}>
      {() => <WhereCard key={open} />}
    </Menu>
  );
}

function WhereCard() {
  const [w, setW] = useState<Where | null>(null);
  // Read again a few times a second while the card is open (the camera may be flying).
  useEffect(() => {
    let live = true;
    const read = () => void call<Where>("bar.where").then((v) => live && setW(v), () => {});
    read();
    const timer = setInterval(read, 400);
    return () => {
      live = false;
      clearInterval(timer);
    };
  }, []);
  if (!w) return <div className="menu-note weak">…</div>;
  const line = (name: string, value: string | null, copy = value) =>
    value && (
      <div className="menu-line menu-note" key={name}>
        <span className="weak">{name}</span>
        <span className="row">
          <span className="mono">{value}</span>
          {copy && <Copy text={copy} />}
        </span>
      </div>
    );
  return (
    <>
      {line("Map", w.map)}
      {line("Zone", w.zone)}
      {line("Position", w.position)}
      {line("Facing", w.facing)}
      {line("Tile", w.tile)}
    </>
  );
}

/** ▶ Play (the servers, started if they're off, and the game), ↻ Restart (the server and the
 *  game, back as the character you were on) and ■ Stop (the game and both servers). */
/** The three icons, drawn alike (font glyphs for them come in different sizes). */
const ICON = { width: 14, height: 14, viewBox: "0 0 16 16", "aria-hidden": true } as const;
const PlayIcon = () => (
  <svg {...ICON}>
    <path d="M4 2.5v11l9.5-5.5z" fill="currentColor" />
  </svg>
);
const RestartIcon = () => (
  <svg {...ICON}>
    <path d="M13 8a5 5 0 1 1-1.5-3.6" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" />
    <path d="M13.8 1.6v4.6H9.2z" fill="currentColor" />
  </svg>
);
const StopIcon = () => (
  <svg {...ICON}>
    <rect x="3" y="3" width="10" height="10" rx="1" fill="currentColor" />
  </svg>
);

function PlayButtons({ game, ready }: { game: Game; ready: boolean }) {
  const tone = { idle: "", waiting: " amber", running: " ok", failed: " red" }[game.state];
  const play = !ready
    ? NEEDS_DATABASE
    : {
        idle: "Play: starts the servers if they're off and opens the game",
        waiting: "Waiting for the servers… (Settings › Servers shows them)",
        running: "The game is open",
        failed: game.error ?? "It didn't start",
      }[game.state];
  const restart = !game.restart
    ? "Restart: nothing forge started is running"
    : game.stale
      ? "Restart: the server hasn't read your latest changes. Restarts it and the game, back on your character."
      : "Restart the server and the game, back on your character";
  return (
    <>
      <button className={"bar-button play-icon" + tone} disabled={!ready || game.playing} title={play} onClick={() => run("bar.play")}>
        <PlayIcon />
      </button>
      <button className={"bar-button play-icon" + (game.stale && game.restart ? " amber" : "")} disabled={!ready || !game.restart} title={restart} onClick={() => run("bar.restart")}>
        <RestartIcon />
      </button>
      <button className="bar-button play-icon" disabled={!game.stop} title={game.stop ? "Stop the game, the server and the login server" : "Stop: nothing forge started is running"} onClick={() => run("bar.stop")}>
        <StopIcon />
      </button>
    </>
  );
}

export function TopBar() {
  const bar = useTopic<Bar>("bar");
  if (!bar) return <Surface className="bar" fill="bar-fill" hit />;
  const changes =
    bar.clashes > 0
      ? `${bar.clashes.toLocaleString()} row${bar.clashes === 1 ? " was" : "s were"} changed outside forge: keep or discard each`
      : bar.changes === 0
        ? "Nothing is changed yet"
        : `${bar.changes.toLocaleString()} changed record${bar.changes === 1 ? "" : "s"}: see them, or restore one`;
  return (
    <Surface className="bar" fill="bar-fill" hit>
      <EditMenu bar={bar} />
      <WorldMenu bar={bar} />
      <WindowsMenu />
      <HelpMenu />
      <span className="grow" />
      <WhereMenu bar={bar} />
      <span className="vline" />
      <button className={"bar-button" + (bar.clashes > 0 ? " amber" : "")} disabled={!bar.ready} title={bar.ready ? changes : NEEDS_DATABASE} onClick={() => void openWindow("changes")}>
        Changes{bar.changes ? ` (${bar.changes.toLocaleString()})` : ""}
      </button>
      <span className="vline" />
      <PlayButtons game={bar.play} ready={bar.ready} />
    </Surface>
  );
}
