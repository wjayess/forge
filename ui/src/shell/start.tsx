// What forge works with: the client and server folders, and its sandbox.
//
// `StartMenu` is the popup forge always opens on: the rest of the program is dimmed behind
// it and there is no world yet. It checks the two folders and the sandbox, builds the
// sandbox (or builds it again), and Continue starts the world behind the loading screen; the
// yellow line under Continue says what is still in the way. The sandbox lives beside forge:
// where it is never shows (Jacob's rule: nobody needs to know).
//
// `FolderFields` is the two folders themselves, which Settings › Folders shows too.
// forge keeps the "start" topic current and answers `start.*` (`src/setup.rs`).

import { ReactNode, useEffect, useState } from "react";
import { call, useTopic } from "../bridge";
import { Copy, Cut } from "../kit/basics";
import { TextBox } from "../kit/boxes";
import { Label } from "../kit/layout";
import { notify } from "../kit/toasts";
import { ask, Modal } from "../kit/windows";
import { DatabaseFields, DbForm } from "./dbform";

type Found = { text: string; ok: boolean; note: string };
export type Start = {
  /** forge is waiting on the start menu: there is no world yet. */
  held: boolean;
  /** forge.toml: where all of this is saved. */
  config: string;
  client: Found;
  server: Found;
  sandbox: {
    state: "waiting" | "checking" | "missing" | "building" | "ready";
    note: string;
    /** Entries in the history: Start over shows for a missing sandbox only when there are some. */
    history: number;
    progress: { stage: string; done: number; total: number } | null;
  };
  /** ok: forge's own database login works with these settings (null = not tried yet). */
  database: {
    form: DbForm;
    conf: DbForm | null;
    conf_error: string | null;
    ok: boolean | null;
  };
  /** Why Continue (or Apply) is greyed; null = it isn't. */
  why: string | null;
  /** Something typed differs from the folders in use. */
  changed: boolean;
  /** Another client folder: forge starts itself again to open its files. */
  restart: boolean;
  error: string | null;
};

export const startCall = (fn: string, args: object = {}) => call(fn, args).catch((e) => notify((e as Error).message));

/** A folder: its name and ?, the box with Browse…, then what was found there. */
function Folder(p: { name: string; field: string; help: string; hint: string; text: string; children?: ReactNode }) {
  // What's typed shows at once; forge answers with what it found there.
  const [typed, setTyped] = useState(p.text);
  useEffect(() => setTyped(p.text), [p.text]);
  return (
    <div className="start-field">
      <Label name={p.name} help={p.help} />
      <div className="row">
        <TextBox
          value={typed}
          placeholder={p.hint}
          onChange={(text) => {
            setTyped(text);
            void startCall("start.set", { field: p.field, text });
          }}
        />
        <button title="Pick the folder" onClick={() => void startCall("start.browse", { field: p.field })}>
          Browse…
        </button>
      </div>
      {p.children}
    </div>
  );
}

const Verdict = ({ f }: { f: Found }) => (f.note ? <span className={f.ok ? "ok" : "red"}>{f.ok ? `✔ ${f.note}` : f.note}</span> : null);

/** The two folders. */
export function FolderFields({ s }: { s: Start }) {
  return (
    <>
      <Folder
        name="Client folder"
        field="client"
        text={s.client.text}
        hint="the benilla folder that holds Data (e.g. WoWServer/client)"
        help="The WoW 1.12 client: the folder with Data in it. forge reads the game's models, maps and tables from its MPQs. They are opened once, as forge starts, so another client folder takes a restart (forge does it by itself)."
      >
        <Verdict f={s.client} />
      </Folder>
      <Folder
        name="Server folder"
        field="server"
        text={s.server.text}
        hint="the VMaNGOS folder with mangosd and mangosd.conf (e.g. WoWServer/server)"
        help="The VMaNGOS server: the folder with mangosd and mangosd.conf (directly in it, or in bin and etc). forge reads the database's address from the conf and runs the servers from here."
      >
        <Verdict f={s.server} />
      </Folder>
    </>
  );
}

/** "Build it again?": Settings › Sandbox and the start menu ask the same. */
export async function confirmRebuild() {
  const pick = await ask({
    title: "Rebuild the sandbox",
    body: "Copy the real world database and data folders again, then make every change in the history again on top. Changes that no longer fit are marked undone. Takes about a minute; the real server is only read.",
    esc: "cancel",
    buttons: [
      { key: "rebuild", label: "Rebuild", white: true },
      { key: "cancel", label: "Cancel" },
    ],
  });
  return pick === "rebuild";
}

const HELP_SANDBOX =
  "What forge edits instead of your real server and client: a copy of the world database, and the client's and server's data as hard links (no extra disk space). Every change is kept in the history; Publish sends changes to the real server. Building it again copies the real ones afresh and makes your changes again on top.";

/** "Forget everything?": Settings › Sandbox and the start menu ask the same. */
export async function confirmStartOver() {
  const pick = await ask({
    title: "Start over",
    body: "Forget every change in the history and build a clean sandbox: the real server and client exactly as they are now. Changes you haven't published are lost for good and can't be brought back. What you have published stays on the real server. Takes about a minute.",
    esc: "cancel",
    buttons: [
      { key: "over", label: "Start over" },
      { key: "cancel", label: "Cancel", white: true },
    ],
  });
  return pick === "over";
}

const HELP_START_OVER = "Forget every change in the history and build a clean sandbox from the real server (asks first)";

/** The sandbox on the start menu: how it is, and Build / Rebuild / Start over. */
function SandboxLine({ s }: { s: Start }) {
  const sb = s.sandbox;
  const folders = s.client.ok && s.server.ok;
  const build = () => void startCall("start.build");
  const startOver = () => void confirmStartOver().then((yes) => yes && startCall("start.build", { fresh: true }));
  return (
    <div className="start-field">
      <Label name="Sandbox" help={HELP_SANDBOX} />
      {sb.state === "building" ? (
        <>
          <span className="weak small">{sb.progress?.stage ?? "Starting…"}</span>
          <div className="progress">
            <div
              style={{
                width: `${sb.progress && sb.progress.total > 0 ? Math.round((100 * sb.progress.done) / sb.progress.total) : 0}%`,
              }}
            />
          </div>
        </>
      ) : (
        <>
          <div className="row">
            {sb.state === "ready" ? (
              <button
                title="Copy the real world database and data again, then make every change in the history again on top"
                onClick={() => void confirmRebuild().then((yes) => yes && build())}
              >
                Rebuild…
              </button>
            ) : (
              <button
                className="white"
                disabled={!folders || sb.state !== "missing"}
                title={
                  folders
                    ? "Copies the world database (about a minute) and links the client's and server's data. The real ones are only read."
                    : "Choose the client and server folders first"
                }
                onClick={build}
              >
                Build the sandbox
              </button>
            )}
            {folders && (sb.state === "ready" || (sb.state === "missing" && sb.history > 0)) && (
              <button title={HELP_START_OVER} onClick={startOver}>
                Start over…
              </button>
            )}
          </div>
          {sb.state === "ready" && <span className="ok">{`✔ ${sb.note}`}</span>}
          {sb.state === "missing" && sb.note !== s.why && <span className="amber">{sb.note}</span>}
          {(sb.state === "waiting" || sb.state === "checking") && (
            <span className="weak">{folders ? "Looking for it…" : "Needs the client and server folders first."}</span>
          )}
        </>
      )}
    </div>
  );
}

/** The start menu: a popup over the dimmed program, up until Continue. */
export function StartMenu() {
  const s = useTopic<Start>("start");
  const [db, setDb] = useState(false);
  if (!s?.held) return null;
  return (
    // Nothing closes it but Continue or Quit.
    <Modal title="forge" width={700} onClose={() => {}}>
      <div className="start scroll">
        <span className="start-lead">forge edits a sandbox of your server and client: it never changes the real ones until you publish.</span>
        <FolderFields s={s} />
        <SandboxLine s={s} />
        <div className="start-field">
          <div className="row weak" onClick={() => setDb(!db)}>
            {db ? "⏷" : "⏵"} Database connection
            {s.database.ok === true && <span className="ok">✔</span>}
            {s.database.ok === false && <span className="red">✖</span>}
            <span className="small">{`${s.database.form.user}@${(s.database.form.use_server_conf && s.database.conf ? s.database.conf : s.database.form).host}`}</span>
          </div>
          {db && (
            <DatabaseFields
              form={s.database.form}
              conf={s.database.conf}
              confError={s.database.conf_error}
              onChange={(form) => void startCall("start.database", { form })}
            />
          )}
        </div>
      </div>
      <div className="start-buttons">
        <button className="white start-continue" disabled={s.why !== null} onClick={() => void startCall("start.continue")}>
          Continue
        </button>
        <button onClick={() => void startCall("start.quit")}>Quit</button>
      </div>
      {s.why && <span className="amber">{s.why}</span>}
      {!s.why && s.restart && <span className="weak">forge restarts itself once to open this client's files, then loads the world.</span>}
      {s.error && s.error !== s.why && <span className="red">{s.error}</span>}
      <div className="row weak small">
        <Cut>{`Saved to ${s.config}`}</Cut>
        <Copy text={s.config} />
      </div>
    </Modal>
  );
}
