// Windows › Settings…: everything about forge itself, in one window. General = its window,
// how far spawns show, the frame cap, the volume, how edits behave; Keybinds = every key;
// Folders = where the client and server are (Browse…, Apply); Database = the connection;
// Sandbox = what forge edits, and rebuilding it (it lives beside forge; where is never
// shown); Servers = the servers and games forge runs. Each General change is saved to forge.toml at once (`settings.set {key,
// value}`); forge keeps the "settings", "start", "database", "sandbox" and "servers" topics
// current. `openWindow("settings", {tab})` opens on a tab.

import { useEffect, useRef, useState } from "react";
import { call, useTopic } from "../bridge";
import { Copy, Cut, Warn } from "../kit/basics";
import { Check, Choice, Slider } from "../kit/boxes";
import { FieldRow, Section, Tabs } from "../kit/layout";
import { notify } from "../kit/toasts";
import { defineWindow, Window } from "../kit/windows";
import { KEYBINDS } from "../data/keys";
import { DatabaseFields, DbForm } from "./dbform";
import { ServersTab } from "./servers";
import { confirmRebuild, confirmStartOver, FolderFields, Start, startCall } from "./start";

type Size = [number, number];
type Settings = {
  error: string | null;
  /** forge's window size; null = the screen's own (maximized). */
  resolution: Size | null;
  native: Size | null;
  choices: Size[];
  view_distance: number;
  max_fps: number;
  volume: number;
  waypoints_follow: boolean;
};

/** The caps offered (a typed number ran forge at every value on the way: "60" was 6 first). */
const FPS = [0, 30, 60, 90, 120, 144, 240].map((n) => ({ value: n, label: n ? `${n}` : "No cap" }));

const set = (key: string, value: unknown) => void call("settings.set", { key, value }).catch((e) => notify((e as Error).message));

/** A slider that shows the value as it's dragged and tells forge once it has rested a moment
 *  (each change is a write to forge.toml). */
function SavedSlider(p: { value: number; min?: number; max: number; unit: string; onSave(v: number): void }) {
  const [now, setNow] = useState<number | null>(null);
  const timer = useRef(0);
  useEffect(() => () => clearTimeout(timer.current), []);
  // forge has caught up with what was dragged.
  useEffect(() => {
    if (now === p.value) setNow(null);
  }, [now, p.value]);
  return (
    <Slider
      value={now ?? p.value}
      min={p.min}
      max={p.max}
      unit={p.unit}
      onChange={(v) => {
        setNow(v);
        clearTimeout(timer.current);
        timer.current = window.setTimeout(() => p.onSave(v), 200);
      }}
    />
  );
}

function General({ s }: { s: Settings }) {
  const text = (r: Size | null) => (r ? `${r[0]} × ${r[1]}` : s.native ? `${s.native[0]} × ${s.native[1]} (screen, maximized)` : "Screen (maximized)");
  const sizes: (Size | null)[] = [null, ...s.choices];
  const current = Math.max(0, sizes.findIndex((r) => r !== null && s.resolution !== null && r[0] === s.resolution[0] && r[1] === s.resolution[1]));
  return (
    <>
      <Section title="View">
        <div className="grid">
          <FieldRow name="Resolution" help="forge's window size. The screen's own resolution maximizes it; any other is a window of that size in the middle of the screen.">
            <Choice value={current} width={240} options={sizes.map((r, i) => ({ value: i, label: text(r) }))} onChange={(i) => set("resolution", sizes[i])} />
          </FieldRow>
          <FieldRow name="View distance" help="Spawns closer than this show their models and names.">
            <SavedSlider value={s.view_distance} min={50} max={600} unit="yd" onSave={(v) => set("view_distance", v)} />
          </FieldRow>
          <FieldRow name="Max FPS" help={"No cap: frames follow the display's refresh (smoothest).\nA cap that doesn't divide the refresh rate makes motion stutter."}>
            <Choice value={s.max_fps} width={240} options={FPS} onChange={(v) => set("max_fps", v)} />
          </FieldRow>
        </div>
      </Section>
      <Section title="Sound">
        <div className="grid">
          <FieldRow name="Volume" help="How loud forge plays its sounds (the ▶ buttons in the editors).">
            <SavedSlider value={s.volume} max={100} unit="%" onSave={(v) => set("volume", v)} />
          </FieldRow>
        </div>
      </Section>
      <Section title="Editing">
        <div className="grid">
          <FieldRow
            name="Waypoints follow"
            help="When you move or turn a creature, its waypoints (creature_movement) move and turn with it by the same amount. Snap to ground leaves them alone."
          >
            <Check value={s.waypoints_follow} label="Waypoints follow moved spawns" onChange={(on) => set("waypoints_follow", on)} />
          </FieldRow>
        </div>
      </Section>
      <span className="weak small">Changes are saved to forge.toml as you make them.</span>
    </>
  );
}

/** Every key, by what it is for (read only: the keys are forge's own). */
function Keybinds() {
  return (
    <>
      {KEYBINDS.map((g) => (
        <Section key={g.group} title={g.group}>
          <div className="keybinds">
            {g.keys.map((k) => (
              <div className="keybind" key={k.does}>
                <span>{k.does}</span>
                <span className="strong">{k.keys}</span>
                <span className="weak small">{k.note ?? ""}</span>
              </div>
            ))}
          </div>
        </Section>
      ))}
    </>
  );
}

/** Where the client and the server are. Typing or Browse… only looks; Apply
 *  puts them to use (another client folder: forge starts itself again). */
function Folders() {
  const s = useTopic<Start>("start");
  // It opens on the folders in use, whatever was typed and left last time.
  useEffect(() => void startCall("start.reset"), []);
  if (!s) return null;
  const apply = () =>
    void call("start.continue").then(
      () => !s.restart && notify("forge works with these folders now."),
      (e) => notify((e as Error).message),
    );
  return (
    <>
      <div className="grid">
        <FieldRow name="Config" help="forge.toml: where these settings are kept. The folders in it are written relative to it where they can be.">
          <Cut className="mono">{s.config}</Cut>
          <Copy text={s.config} />
        </FieldRow>
      </div>
      <FolderFields s={s} />
      <div className="shell-buttons">
        <button
          className="white"
          disabled={!s.changed || s.why !== null}
          title={!s.changed ? "These are the folders forge works with" : s.why ?? (s.restart ? "Saves the folders and starts forge again: the game's files are opened once, as forge starts" : "Saves the folders and works with them from now on")}
          onClick={apply}
        >
          {s.restart ? "Save and restart forge" : "Apply"}
        </button>
        <button disabled={!s.changed} title="Back to the folders forge works with" onClick={() => void startCall("start.reset")}>
          Revert
        </button>
      </div>
      {s.changed && s.why && <span className="amber">{s.why}</span>}
      {s.error && s.error !== s.why && <span className="red">{s.error}</span>}
    </>
  );
}

type Database = {
  /** What forge.toml (and mangosd.conf, when that is used) says now. */
  form: DbForm;
  conf: DbForm | null;
  conf_error: string | null;
  state: "disconnected" | "connecting" | "connected" | "failed";
  text: string;
};

function DatabaseTab() {
  const d = useTopic<Database>("database");
  const [form, setForm] = useState<DbForm | null>(null);
  // The form starts as forge has it and is the user's from then on.
  useEffect(() => {
    if (d && !form) setForm(d.form);
  }, [d, form]);
  if (!d || !form) return null;
  const send = (fn: string, done?: string) => void call(fn, { form }).then(() => done && notify(done), (e) => notify((e as Error).message));
  return (
    <>
      <DatabaseFields form={form} conf={d.conf} confError={d.conf_error} onChange={setForm} />
      <span className={d.state === "failed" ? "red" : d.state === "connected" ? "ok" : undefined}>{d.text}</span>
      <div className="shell-buttons">
        <button className="white" disabled={d.state === "connecting"} title="Connect with these settings now" onClick={() => send("database.connect")}>
          Connect
        </button>
        <button title="Keep these settings for the next start" onClick={() => send("database.save", "Database settings saved.")}>
          Save to forge.toml
        </button>
      </div>
    </>
  );
}

type Sandbox = {
  state: "unknown" | "missing" | "building" | "ready";
  built: string | null;
  progress: { stage: string; done: number; total: number } | null;
  /** The test realm runs on the sandbox: it can't be rebuilt under it. */
  realm_busy: boolean;
};

const build = () => void call("sandbox.build").catch((e) => notify((e as Error).message));

async function rebuild() {
  if (await confirmRebuild()) build();
}

async function startOver() {
  if (await confirmStartOver()) void call("sandbox.build", { fresh: true }).catch((e) => notify((e as Error).message));
}

function SandboxTab() {
  const s = useTopic<Sandbox>("sandbox");
  return (
    <>
      <span>
        forge edits a sandbox, never your real server or client: a copy of the world database, and the client and server data as hard links (no extra disk space). Every
        change is in the history and can be undone; Publish sends it to the real server.
      </span>
      <div className="shell-divider" />
      {(!s || s.state === "unknown") && <span className="amber">forge isn't connected to the database (the Database tab).</span>}
      {s?.state === "missing" && (
        <>
          <span className="amber">The sandbox is gone or incomplete, so nothing can be edited. Building it copies the world database (about a minute) and links the data folders.</span>
          <div className="shell-buttons">
            <button className="white" onClick={build}>
              Build the sandbox
            </button>
            <button title="Forget every change in the history and build a clean sandbox from the real server (asks first)" onClick={() => void startOver()}>
              Start over…
            </button>
          </div>
        </>
      )}
      {s?.state === "building" && (
        <>
          <span>{s.progress?.stage ?? "Starting…"}</span>
          <div className="progress">
            <div style={{ width: `${s.progress && s.progress.total > 0 ? Math.round((100 * s.progress.done) / s.progress.total) : 0}%` }} />
          </div>
        </>
      )}
      {s?.state === "ready" && (
        <>
          <span>{`Ready, built ${s.built}. forge reads and edits the sandbox.`}</span>
          <div className="shell-buttons">
            <button
              disabled={s.realm_busy}
              title={s.realm_busy ? "Stop the test realm first (the Servers tab)" : "Copy the real world database and data again, then make every change in the history again on top"}
              onClick={() => void rebuild()}
            >
              Rebuild from the real server…
            </button>
            <button
              disabled={s.realm_busy}
              title={s.realm_busy ? "Stop the test realm first (the Servers tab)" : "Forget every change in the history and build a clean sandbox from the real server (asks first)"}
              onClick={() => void startOver()}
            >
              Start over…
            </button>
          </div>
        </>
      )}
    </>
  );
}

const TABS = ["General", "Keybinds", "Folders", "Database", "Sandbox", "Servers"];

function SettingsWindow({ close, tab: first }: { close: () => void; tab?: string }) {
  const s = useTopic<Settings>("settings");
  const [tab, setTab] = useState(TABS.find((t) => t.toLowerCase() === first?.toLowerCase()) ?? TABS[0]);
  return (
    <Window title="Settings" width={980} height={640} onClose={close}>
      <Tabs tabs={TABS} tab={tab} onTab={setTab} />
      <div className="scroll shell-rows">
        {s?.error && <Warn>{`forge.toml has an error: ${s.error}`}</Warn>}
        {s && tab === "General" && <General s={s} />}
        {tab === "Keybinds" && <Keybinds />}
        {tab === "Folders" && <Folders />}
        {tab === "Database" && <DatabaseTab />}
        {tab === "Sandbox" && <SandboxTab />}
        {tab === "Servers" && <ServersTab />}
      </div>
    </Window>
  );
}

defineWindow("settings", SettingsWindow);
