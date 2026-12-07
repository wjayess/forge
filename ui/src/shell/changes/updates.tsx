// The Changes window's VMaNGOS updates: the ones not run yet, and Import (which asks first).

import { useEffect } from "react";
import { call } from "../../bridge";
import { Copy, Cut, Help } from "../../kit/basics";
import { ask } from "../../kit/windows";
import { Changes, run } from "./shared";

async function importUpdates(c: Changes) {
  const n = c.updates.pending.length;
  const pick = await ask({
    title: "Import VMaNGOS updates",
    body: (
      <>
        <span>{`Run ${n === 1 ? "the VMaNGOS update" : `the ${n} VMaNGOS updates`} on the world database?`}</span>
        <span>forge checks for rows changed outside it first, runs them oldest first, then takes a new snapshot.</span>
        <span>Rows they change on records you changed are listed for you to Keep or Discard; the rest is accepted.</span>
        <span>An update can't be undone, except from a backup of the database.</span>
      </>
    ),
    esc: "cancel",
    buttons: [
      { key: "yes", label: "Import", submit: true },
      { key: "cancel", label: "Cancel" },
    ],
  });
  if (pick === "yes") run("changes.import");
}

/** The VMaNGOS updates the world database hasn't had: Import runs them, so forge knows which
 *  rows they changed. */
export function UpdatesLines({ c }: { c: Changes }) {
  // Listed again each time the window opens (quietly: not connected says so elsewhere).
  useEffect(() => void call("changes.updates", {}).catch(() => undefined), []);
  const u = c.updates;
  const n = u.pending.length;
  const off = c.busy || c.scan !== "" || u.running !== "";
  const state = u.running || u.error || (!u.folder ? "" : n === 0 ? "Up to date" : `${n} not run yet`);
  return (
    <>
      <div className="row">
        <span className="weak nowrap">VMaNGOS updates</span>
        <Help text="The world database's updates in the VMaNGOS source (sql/migrations, the _world files). Import runs the ones it hasn't had, the way VMaNGOS' own scripts would, and takes a new snapshot: the rows they change on records you changed are listed above to Keep or Discard, the rest is accepted. Updates for the other databases (characters, logon) are not forge's: run those as before." />
        <Cut className={u.error ? "amber" : ""}>{state}</Cut>
        {n > 0 && (
          <button className="small" disabled={off} title="Run them, oldest first" onClick={() => void importUpdates(c)}>
            Import
          </button>
        )}
        {!u.folder && (
          <button className="small" title="Pick the VMaNGOS source's sql/migrations folder" onClick={() => run("changes.updates_browse")}>
            Browse…
          </button>
        )}
      </div>
      {n > 0 && (
        <div className="changes-updates scroll">
          {u.pending.map(([id, what]) => (
            <div className="row" key={id}>
              <span className="mono nowrap weak small">{id}</span>
              <Cut className="small">{what}</Cut>
            </div>
          ))}
        </div>
      )}
      {u.folder && (
        <div className="row">
          <span className="weak nowrap">Updates folder</span>
          <Cut className="mono">{u.folder}</Cut>
          <Copy text={u.folder} />
          <button className="small" title="Pick another sql/migrations folder" onClick={() => run("changes.updates_browse")}>
            Browse…
          </button>
        </div>
      )}
    </>
  );
}
