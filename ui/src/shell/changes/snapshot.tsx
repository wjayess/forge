// The Changes window's Snapshot line: when it was taken, Check, and New snapshot (which asks
// first).

import { Help } from "../../kit/basics";
import { ask } from "../../kit/windows";
import { Changes, run } from "./shared";

async function newSnapshot(c: Changes) {
  const n = c.outside_total - c.outside.filter((o) => o.clash).length;
  const pick = await ask({
    title: "New snapshot",
    body: (
      <>
        <span>Take a new snapshot of the world database as it is now?</span>
        {n > 0 && <span>{`${n === 1 ? "The row" : `The ${n.toLocaleString()} rows`} changed outside forge ${n === 1 ? "is" : "are"} accepted and no longer listed.`}</span>}
        <span>Your own changes stay as they are. This can't be undone.</span>
      </>
    ),
    esc: "cancel",
    buttons: [
      { key: "yes", label: "New snapshot", submit: true },
      { key: "cancel", label: "Cancel" },
    ],
  });
  if (pick === "yes") run("changes.snapshot");
}

/** The snapshot rows changed outside forge are found with: when it was taken, Check, New snapshot. */
export function SnapshotLine({ c }: { c: Changes }) {
  const off = c.busy || c.scan !== "";
  const taken = c.snapshot && new Date(c.snapshot.taken * 1000).toLocaleString(undefined, { dateStyle: "medium", timeStyle: "short" });
  return (
    <div className="row">
      <span className="weak nowrap">Snapshot</span>
      <Help text="forge's copy of the world database's rows as they are without your changes, kept beside forge.toml. Check compares the database with it and lists every row added, changed or deleted outside forge, your own records' other columns included; forge also checks each time it connects. New snapshot takes the database as it is now, so everything changed outside forge is accepted." />
      <span className="nowrap">{c.scan || (c.snapshot ? `${taken} · ${c.snapshot.rows.toLocaleString()} rows` : "none yet")}</span>
      <button className="small" disabled={off} title="Look for rows changed outside forge" onClick={() => run("changes.check")}>
        Check
      </button>
      <button className="small" disabled={off} title="Take the database as it is now: everything changed outside forge is accepted" onClick={() => void newSnapshot(c)}>
        New snapshot
      </button>
    </div>
  );
}
