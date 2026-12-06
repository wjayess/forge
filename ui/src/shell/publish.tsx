// Publish: what the sandbox has that the real server doesn't, record by record, and sending
// the ticked ones (the real database's rows, the client and server files, and a re-runnable
// SQL file per record). A record the real server changed since forge last saw it is a
// conflict: unticked, and ticking it overwrites what the server has. Unpublish is in History.

import { useEffect, useMemo, useRef, useState } from "react";
import { call, send, useTopic } from "../bridge";
import { Copy, Cut, Warn } from "../kit/basics";
import { SearchBox } from "../kit/boxes";
import { notify } from "../kit/toasts";
import { defineWindow, Window } from "../kit/windows";

type Publish = {
  sql_dir: string;
  /** The real server is running: it won't see the changes until it restarts. */
  real_up: boolean;
  state: "checking" | "error" | "ready";
  error: string | null;
  about: { can_write: boolean; real_db: string; grant: string | null; skipped: string[]; files: boolean } | null;
  busy: boolean;
};
/** key, what it is ("Change creature Hogger (448)"), rows, conflict, its SQL file. */
type Rec = [key: string, label: string, rows: number, conflict: boolean, file: string | null];

const ROW_H = 24;

/** Only the rows in view are drawn (a first publish can list tens of thousands). */
function Records(p: { list: Rec[]; picks: Set<string>; toggle: (r: Rec) => void }) {
  const ref = useRef<HTMLDivElement>(null);
  const [top, setTop] = useState(0);
  const [height, setHeight] = useState(400);
  useEffect(() => {
    const el = ref.current;
    if (!el) return;
    const measure = () => setHeight(el.clientHeight);
    measure();
    const watch = new ResizeObserver(measure);
    watch.observe(el);
    return () => watch.disconnect();
  }, []);
  const first = Math.max(0, Math.floor(top / ROW_H) - 4);
  const last = Math.min(p.list.length, Math.ceil((top + height) / ROW_H) + 4);
  return (
    <div className="publish-list scroll" ref={ref} onScroll={(e) => setTop(e.currentTarget.scrollTop)}>
      <div style={{ height: p.list.length * ROW_H, position: "relative" }}>
        {p.list.slice(first, last).map((r, i) => (
          <div
            key={r[0]}
            className={"publish-row" + ((first + i) % 2 ? " stripe" : "")}
            style={{ top: (first + i) * ROW_H, height: ROW_H }}
            title={r[4] ? `SQL file: ${r[4]}` : undefined}
            onClick={() => p.toggle(r)}
          >
            <input type="checkbox" readOnly checked={p.picks.has(r[0])} />
            <Cut className={r[3] ? "amber" : "strong"}>{r[1]}</Cut>
            {r[3] && <span className="amber nowrap" title="The real server's copy changed since forge last saw it. Ticking this overwrites it.">conflict</span>}
            <span className="grow" />
            {r[2] > 0 && <span className="weak small nowrap">{`${r[2]} row${r[2] === 1 ? "" : "s"}`}</span>}
          </div>
        ))}
      </div>
    </div>
  );
}

function PublishWindow({ close }: { close: () => void }) {
  const p = useTopic<Publish>("publish");
  const records = useTopic<Rec[]>("publish.records") ?? [];
  const [picks, setPicks] = useState<Set<string>>(new Set());
  const [q, setQ] = useState("");
  // Opening compares the sandbox with the real server afresh; forge keeps the result
  // current only while this is open.
  useEffect(() => {
    send({ t: "publish.watch", on: true });
    return () => send({ t: "publish.watch", on: false });
  }, []);
  // A new comparison: everything without a conflict is ticked.
  useEffect(() => setPicks(new Set(records.filter((r) => !r[3]).map((r) => r[0]))), [records]);

  const shown = useMemo(() => {
    const t = q.trim().toLowerCase();
    return t ? records.filter((r) => r[1].toLowerCase().includes(t)) : records;
  }, [records, q]);
  const run = (fn: string, args: object = {}) => void call(fn, args).catch((e) => notify((e as Error).message));
  const toggle = (r: Rec) =>
    setPicks((old) => {
      const next = new Set(old);
      if (!next.delete(r[0])) next.add(r[0]);
      return next;
    });
  const conflicts = records.filter((r) => r[3]).length;
  const picked = records.filter((r) => picks.has(r[0]));
  const overwrite = picked.filter((r) => r[3]).map((r) => r[0]);
  const off = !p || p.state !== "ready" ? "Comparing…" : p.busy ? "Publishing…" : !p.about?.can_write ? "forge can't write the real database yet (see above)" : picked.length === 0 ? "Nothing is ticked" : null;
  // Beside what the list says: it is the list that is read again.
  const refresh = (
    <button className="icon refresh" disabled={!p || p.busy || p.state === "checking"} title="Compare the sandbox with the real server again" onClick={() => run("publish.check")}>
      ↻
    </button>
  );

  return (
    <Window title="Publish" width={760} height={620} onClose={close}>
      <span>Send the sandbox's changes to the real server. Every published record also gets a re-runnable SQL file, so it survives a database rebuild. History › Published takes a publish back.</span>
      {p?.about?.grant && (
        <Warn>
          <span>{`forge's MySQL user can't write ${p.about.real_db} yet. Run this once as MySQL's root:`}</span>
          <div className="row">
            <span className="mono server-sql">{p.about.grant}</span>
            <Copy text={p.about.grant} />
          </div>
        </Warn>
      )}
      {p?.real_up && <span className="amber">The real server is running: it reads the world when it starts, so it shows what you publish after its next restart.</span>}
      {p?.about?.files && <span className="amber">Some of these are client or server files: restart the game and the server to see them.</span>}
      {!!p?.about?.skipped.length && <span className="weak small" title={p.about.skipped.join(", ")}>{`${p.about.skipped.length} table${p.about.skipped.length === 1 ? "" : "s"} without a key can't be published and are left out (hover for which).`}</span>}
      <div className="row">
        <span className="weak nowrap">SQL files go to</span>
        <Cut className="mono">{p?.sql_dir ?? ""}</Cut>
        {p && <Copy text={p.sql_dir} />}
        <button className="small" title="Pick another folder for the SQL files" onClick={() => run("publish.folder")}>
          Change…
        </button>
      </div>
      <div className="hline" />
      {p?.state === "error" && (
        <div className="row">
          <span className="red">{p.error}</span>
          {refresh}
        </div>
      )}
      {(!p || p.state === "checking") && <span className="weak">Comparing the sandbox with the real server…</span>}
      {p?.state === "ready" && records.length === 0 && (
        <div className="row">
          <span className="weak">Nothing to publish: the real server has every change.</span>
          {refresh}
        </div>
      )}
      {p?.state === "ready" && records.length > 0 && (
        <>
          <div className="row">
            <span className="strong nowrap">{`${picked.length.toLocaleString()} of ${records.length.toLocaleString()} ticked`}</span>
            {refresh}
            {conflicts > 0 && <span className="amber nowrap">{`${conflicts} conflict${conflicts === 1 ? "" : "s"}`}</span>}
            <span className="grow" />
            <span className="publish-search">
              <SearchBox value={q} onChange={setQ} />
            </span>
            <button className="small" title="Tick every record shown that has no conflict" onClick={() => setPicks((old) => new Set([...old, ...shown.filter((r) => !r[3]).map((r) => r[0])]))}>
              Tick all
            </button>
            <button className="small" title="Untick every record shown" onClick={() => setPicks((old) => new Set([...old].filter((k) => !shown.some((r) => r[0] === k))))}>
              Untick all
            </button>
          </div>
          <Records list={shown} picks={picks} toggle={toggle} />
        </>
      )}
      {/* The list takes the room there is; with none, the button still sits at the bottom. */}
      {!(p?.state === "ready" && records.length > 0) && <span className="grow" />}
      <div className="shell-buttons">
        <button
          className="white"
          disabled={off !== null}
          title={off ?? (overwrite.length > 0 ? `Writes the ticked records to the real server, overwriting ${overwrite.length} it changed` : "Writes the ticked records to the real server")}
          onClick={() => run("publish.go", { picks: picked.map((r) => r[0]), overwrite })}
        >
          {p?.busy ? "Publishing…" : `Publish ${picked.length.toLocaleString()} record${picked.length === 1 ? "" : "s"}`}
        </button>
      </div>
    </Window>
  );
}

defineWindow("publish", PublishWindow);
