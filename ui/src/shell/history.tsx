// History (the bar): the sandbox's last changes (Undo / Redo any of them) and the last
// publishes (Unpublish). Also the question forge asks when an undo or redo is refused because
// later changes are in the way (`ConflictPrompt`, always mounted).

import { useEffect, useRef, useState } from "react";
import { call, useTopic } from "../bridge";
import { Cut } from "../kit/basics";
import { notify } from "../kit/toasts";
import { ask, defineWindow, PromptButton, Window } from "../kit/windows";

/** Per table or file: its name, rows added, changed, removed. */
type Target = [string, number, number, number];
type Entry = { id: number; created: string; label: string; state: string; note: string | null; targets: Target[] };
type History = { entries: Entry[]; published: Entry[]; publish_busy: boolean };
type Conflict = { redo: boolean; id: number; label: string; message: string; blockers: [number, string][] };

const run = (fn: string, args: object) => void call(fn, args).catch((e) => notify((e as Error).message));

/** What an entry's state reads as, and its colour. */
function stateOf(e: Entry, undone: string): [string, string] {
  if (e.state === "applied") return ["", ""];
  if (e.state === "undone") return [undone, "weak"];
  if (e.state === "broken") return ["needs checking", "red"];
  return [e.state, "amber"];
}

function targetText([, ins, upd, del]: Target): string {
  const parts = [];
  if (ins > 0) parts.push(`+${ins} added`);
  if (upd > 0) parts.push(`${upd} changed`);
  if (del > 0) parts.push(`−${del} removed`);
  return parts.join(", ");
}

function EntryRow({ e, undone, children }: { e: Entry; undone: string; children: React.ReactNode }) {
  const [open, setOpen] = useState(false);
  const [state, color] = stateOf(e, undone);
  return (
    <div className="shell-entry">
      <div className="row">
        <span className="mono weak">#{e.id}</span>
        <Cut className={e.state === "undone" ? "weak" : "strong"}>{e.label}</Cut>
        {state && <span className={color + " nowrap"}>{`(${state})`}</span>}
        {children}
      </div>
      <div className="row weak small" onClick={() => setOpen(!open)}>
        {open ? "⏷" : "⏵"} {e.created}
      </div>
      {open && (
        <div className="shell-targets">
          {e.targets.map((t) => (
            <span className="row" key={t[0]}>
              <span className="mono">{t[0]}</span>
              {targetText(t)}
            </span>
          ))}
          {e.note && <span className="weak small">{e.note}</span>}
        </div>
      )}
    </div>
  );
}

async function unpublish(e: Entry) {
  const pick = await ask({
    title: "Unpublish",
    body: (
      <>
        <span>{`Unpublish #${e.id} (${e.label})?`}</span>
        <span>The real server's rows and the SQL files go back to how they were before it. The sandbox keeps the change.</span>
      </>
    ),
    esc: "cancel",
    buttons: [
      { key: "yes", label: "Unpublish", white: true },
      { key: "cancel", label: "Cancel" },
    ],
  });
  if (pick === "yes") run("history.unpublish", { id: e.id });
}

function HistoryWindow({ close }: { close: () => void }) {
  const h = useTopic<History>("history");
  const [published, setPublished] = useState(false);
  useEffect(() => run("history.refresh", {}), []);
  const list = (published ? h?.published : h?.entries) ?? [];
  return (
    <Window title="History" width={640} height={560} onClose={close}>
      <div className="row">
        <button className={"tab" + (published ? "" : " on")} onClick={() => setPublished(false)}>
          Sandbox changes
        </button>
        <button className={"tab" + (published ? " on" : "")} onClick={() => setPublished(true)}>
          Published
        </button>
      </div>
      {list.length === 0 ? (
        <span>{published ? "Nothing published yet (Publish in the bar)." : "No changes yet."}</span>
      ) : (
        <span className="weak small">
          {published
            ? "The last 20 publishes. Unpublish puts the real server's rows and the SQL folder's files back as they were and takes the publish off this list; the sandbox keeps the change, so it shows as waiting to publish again. forge refuses when the rows changed since, and says why."
            : "Newest first, the last 20. Any of them can be undone or redone; forge refuses when a later change touched the same rows, and says which. Older changes stay in the sandbox (Rebuild and Publish keep them) but can't be undone."}
        </span>
      )}
      <div className="scroll">
        {list.map((e) => (
          <EntryRow key={e.id} e={e} undone={published ? "unpublished" : "undone"}>
            {published
              ? e.state === "applied" && (
                  <button className="small" disabled={h?.publish_busy} onClick={() => void unpublish(e)}>
                    Unpublish
                  </button>
                )
              : (e.state === "applied" || e.state === "undone") && (
                  <button className="small" onClick={() => run(e.state === "applied" ? "history.undo" : "history.redo", { ids: [e.id] })}>
                    {e.state === "applied" ? "Undo" : "Redo"}
                  </button>
                )}
          </EntryRow>
        ))}
      </div>
    </Window>
  );
}

defineWindow("history", HistoryWindow);

/** An undo or redo forge refused: later changes touched the same rows. Asks whether to undo
 *  those too (newest first, then this one). */
export function ConflictPrompt() {
  const c = useTopic<Conflict | null>("conflict");
  const asking = useRef<number | null>(null);
  useEffect(() => {
    if (!c || asking.current === c.id) return;
    asking.current = c.id;
    const n = c.blockers.length;
    const buttons: PromptButton[] = [{ key: "cancel", label: "Cancel" }];
    if (!c.redo && n > 0) buttons.unshift({ key: "all", label: `Undo ${n === 1 ? "it" : "them"} too`, hover: "Undo the later changes first (newest first), then this one", white: true });
    void ask({
      title: `Can't ${c.redo ? "redo" : "undo"} that yet`,
      body: (
        <>
          <span>{`#${c.id} ${c.label}: ${c.message}.`}</span>
          {n > 0 && <span>In the way:</span>}
          {c.blockers.map(([id, label]) => (
            <span key={id}>{`  #${id} ${label}`}</span>
          ))}
        </>
      ),
      esc: "cancel",
      buttons,
    }).then((pick) => {
      asking.current = null;
      if (pick === "all") run("history.undo", { ids: [...c.blockers.map((b) => b[0]), c.id] });
      else run("history.conflict_done", {});
    });
  }, [c]);
  return null;
}
