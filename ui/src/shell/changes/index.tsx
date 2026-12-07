// Changes (the bar): everything the changes folder holds, thing by thing and change by change
// (Restore), the rows somebody changed outside forge (Keep or Discard each), the snapshot
// they are found with, and the VMaNGOS updates forge can run itself. Also the question forge
// asks when an undo or redo is refused because later changes are in the way
// (`ConflictPrompt`, always mounted).
//
// This file is the window itself; the rest of the folder is what it is made of: shared.ts
// (what forge sends, and a change as a line of text), records.tsx (the list of things
// changed, and Restore), outside.tsx (the amber box of rows changed outside forge),
// snapshot.tsx and updates.tsx (the lines at the bottom).

import { useEffect, useMemo, useRef, useState } from "react";
import { useTopic } from "../../bridge";
import { Copy, Cut, Help } from "../../kit/basics";
import { SearchBox } from "../../kit/boxes";
import { claimArrows } from "../../kit/keyboard";
import { ask, defineWindow, PromptButton, Window } from "../../kit/windows";
import { OutsideBox } from "./outside";
import { Lit, Records, restoreChange, restoreRecord, Shown } from "./records";
import { Change, Changes, Conflict, plural, rowLine, run } from "./shared";
import { SnapshotLine } from "./snapshot";
import { UpdatesLines } from "./updates";

function ChangesBody({ c }: { c: Changes }) {
  const [q, setQ] = useState("");
  const [open, setOpen] = useState<Set<string>>(new Set());
  const toggle = (key: string) =>
    setOpen((was) => {
      const now = new Set(was);
      if (!now.delete(key)) now.add(key);
      return now;
    });
  const shown = useMemo<Shown[]>(() => {
    const t = q.trim().toLowerCase();
    if (!t) return c.records.map((rec) => ({ rec, changes: rec.changes, open: open.has(rec.key) }));
    const hit = (ch: Change) => ch.label.toLowerCase().includes(t) || ch.rows.some((row) => rowLine(row).toLowerCase().includes(t));
    const out: Shown[] = [];
    for (const rec of c.records) {
      if (rec.title.toLowerCase().includes(t)) out.push({ rec, changes: rec.changes, open: open.has(rec.key) });
      else {
        // Found only by its changes: shown open, with those.
        const changes = rec.changes.filter(hit);
        if (changes.length) out.push({ rec, changes, open: true });
      }
    }
    return out;
  }, [c.records, q, open]);
  // Keys (outside the search; none while a prompt is up): ↑ / ↓ light the row above / below
  // (things, and the changes of an unfolded one), → unfolds a folded thing, ← folds an
  // unfolded one or goes from a change up to its thing, Delete / ⌫ = the lit row's Restore.
  // From the search: ↓ / Enter the first row, ↑ the last.
  const [hot, setHot] = useState<Lit | null>(null);
  const rows = (list: Shown[]): Lit[] =>
    list.flatMap((x) => [{ key: x.rec.key, change: null }, ...(x.open ? x.changes.map((ch) => ({ key: x.rec.key, change: ch.id })) : [])]);
  const keys = useRef({ shown, hot, toggle, busy: c.busy });
  keys.current = { shown, hot, toggle, busy: c.busy };
  const light = (down: boolean, fromSearch = false) => {
    const all = rows(keys.current.shown);
    if (all.length === 0) return;
    const h = keys.current.hot;
    const i = h ? all.findIndex((r) => r.key === h.key && r.change === h.change) : -1;
    const next = fromSearch || i < 0 ? (down ? 0 : all.length - 1) : Math.max(0, Math.min(all.length - 1, i + (down ? 1 : -1)));
    setHot(all[next]);
  };
  useEffect(() => claimArrows("records", (down) => light(down)), []); // eslint-disable-line react-hooks/exhaustive-deps
  useEffect(() => {
    const press = (e: KeyboardEvent) => {
      const k = keys.current;
      const h = k.hot;
      if (!h || e.altKey || e.metaKey || e.ctrlKey || document.activeElement instanceof HTMLInputElement) return;
      if (document.querySelector(".modal-layer, .popover")) return;
      const thing = k.shown.find((x) => x.rec.key === h.key);
      if (!thing) return;
      if (e.key === "ArrowRight") {
        e.preventDefault();
        if (h.change === null && !thing.open) k.toggle(h.key);
      } else if (e.key === "ArrowLeft") {
        e.preventDefault();
        if (h.change !== null) setHot({ key: h.key, change: null });
        else if (thing.open) k.toggle(h.key);
      } else if ((e.key === "Delete" || e.key === "Backspace") && !k.busy) {
        e.preventDefault();
        const ch = h.change === null ? null : thing.changes.find((x) => x.id === h.change);
        void (ch ? restoreChange(ch) : restoreRecord(thing.rec));
      }
    };
    document.addEventListener("keydown", press);
    return () => document.removeEventListener("keydown", press);
  }, []);
  const n = c.records.length;
  return (
    <>
      {(c.outside_total > 0 || c.notes.length > 0) && <OutsideBox c={c} />}
      <div className="row">
        <span className="strong nowrap">{n === 0 ? "Nothing is changed" : `${plural(n, "thing")} changed`}</span>
        <Help text="Everything you changed (a creature, a spawn, an item…), the one changed last first, with the date of its last change. ⏵ shows its changes, newest first, each with the rows it wrote: what each column was and what it is now. They are kept in the changes folder. Restore beside a change takes back that change; a later change to the same columns loses them too (you are asked first). Restore beside a thing takes back all of its changes. Undo takes a restore back." />
        <button className="icon refresh" disabled={c.busy} title="Read the changes folder again and make the database match it" onClick={() => run("changes.refresh")}>
          ↻
        </button>
        <span className="grow" />
        {n > 0 && (
          <span className="changes-search">
            <SearchBox
              value={q}
              onChange={setQ}
              onKeyDown={(e) => {
                if ((e.key !== "ArrowDown" && e.key !== "ArrowUp" && e.key !== "Enter") || e.altKey || e.nativeEvent.isComposing) return;
                e.preventDefault();
                e.currentTarget.blur();
                light(e.key !== "ArrowUp", true);
              }}
            />
          </span>
        )}
      </div>
      {n > 0 ? <Records list={shown} busy={c.busy} toggle={toggle} hot={hot} /> : <span className="grow" />}
    </>
  );
}

function ChangesWindow({ close }: { close: () => void }) {
  const c = useTopic<Changes>("changes");
  return (
    <Window title="Changes" width={760} height={620} onClose={close}>
      {!c ? <span className="weak grow">Reading…</span> : <ChangesBody c={c} />}
      {c && <SnapshotLine c={c} />}
      {c && <UpdatesLines c={c} />}
      {c?.folder && (
        <div className="row">
          <span className="weak nowrap">Changes folder</span>
          <Cut className="mono">{c.folder}</Cut>
          <Copy text={c.folder} />
        </div>
      )}
    </Window>
  );
}

defineWindow("changes", ChangesWindow);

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
    if (!c.redo && n > 0) buttons.unshift({ key: "all", label: `Undo ${n === 1 ? "it" : "them"} too`, hover: "Undo the later changes first (newest first), then this one", submit: true });
    void ask({
      title: `Can't ${c.redo ? "redo" : "undo"} that yet`,
      body: (
        <>
          <span>{`${c.label}: ${c.message}.`}</span>
          {n > 0 && <span>In the way:</span>}
          {c.blockers.map(([id, label]) => (
            <span key={id}>{`  ${label}`}</span>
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
