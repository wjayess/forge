// What forge works with: the client and server folders, and the changes folder.
//
// `StartMenu` is the popup forge always opens on: the rest of the program is dimmed behind
// it and there is no world yet. It checks the three folders and the database, and Continue
// starts the world behind the loading screen; the yellow line under Continue says what is
// still in the way.
//
// `FolderFields` is the folders themselves, which Settings › Folders shows too.
// forge keeps the "start" topic current and answers `start.*` (`src/setup.rs`).

import { ReactNode, useEffect, useState } from "react";
import { call, useTopic } from "../bridge";
import { Copy, Cut } from "../kit/basics";
import { TextBox } from "../kit/boxes";
import { Label } from "../kit/layout";
import { notify } from "../kit/toasts";
import { Modal, Submit } from "../kit/windows";
import { DatabaseFields, DbForm } from "./dbform";

type Found = { text: string; ok: boolean; note: string };
export type Start = {
  /** forge is waiting on the start menu: there is no world yet. */
  held: boolean;
  /** forge.toml: where all of this is saved. */
  config: string;
  client: Found;
  server: Found;
  changes: Found;
  /** Everything forge needs of the database: reachable, writable, its own tables there. */
  ready: { state: "waiting" | "checking" | "missing" | "ready"; note: string };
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

/** The three folders. */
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
      <Folder
        name="Changes folder"
        field="changes"
        text={s.changes.text}
        hint="where your changes are kept (e.g. WoWServer/changes)"
        help="Everything you change, as small text files: one per changed record, holding only what differs and what it was before. It is the one thing to back up or copy to another computer; forge makes the database match it each time it opens."
      >
        <Verdict f={s.changes} />
      </Folder>
    </>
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
        <span className="start-lead">forge edits your server directly and keeps every change as a small file in the changes folder.</span>
        <FolderFields s={s} />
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
          {s.ready.state === "ready" && <span className="ok">{`✔ ${s.ready.note}`}</span>}
          {s.ready.state === "missing" && s.ready.note !== s.why && <span className="amber">{s.ready.note}</span>}
        </div>
      </div>
      <div className="start-buttons">
        <Submit className="start-continue" disabled={s.why !== null} onClick={() => void startCall("start.continue")}>
          Continue
        </Submit>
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
