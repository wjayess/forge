// Settings › Servers: the servers and games forge runs. Sandbox side = the test realm (a
// second world server on the sandbox) and the game on it; Live side = your real server and
// the game on it; both share the login server. Each section: its state, its buttons, where
// its files are (📋) and its last output lines.
//
// Also ▶ Sandbox's question when the running test realm hasn't loaded the latest changes
// (`PlayAsk`, always mounted).

import { useEffect, useRef, useState } from "react";
import { call, send, useTopic } from "../bridge";
import { Copy, Cut, Warn } from "../kit/basics";
import { Heading } from "../kit/layout";
import { notify } from "../kit/toasts";
import { ask } from "../kit/windows";
import { toneClass } from "./status";

type Progress = { stage: string; done: number; total: number };
type Part = {
  text: string;
  tone: string;
  tag?: string | null;
  /** null = the button works; else why it doesn't (shown on hover). */
  start?: string | null;
  stop?: string | null;
  restart?: string | null;
  reset?: string | null;
  paths: [string, string][];
  note?: string | null;
  warn?: string | null;
  log?: string[] | null;
  name?: string;
  changes?: number;
  progress?: Progress | null;
  missing?: { why: string; sql: string } | null;
};
type Servers = { login: Part; realm: Part; world: Part; sandbox_game: Part; live_game: Part };

const run = (fn: string, args: object = {}) => void call(fn, args).catch((e) => notify((e as Error).message));

/** The last output lines, newest at the bottom (and kept there as more arrive). */
function Log({ lines }: { lines: string[] }) {
  const ref = useRef<HTMLDivElement>(null);
  const last = lines[lines.length - 1];
  useEffect(() => {
    const el = ref.current;
    if (el) el.scrollTop = el.scrollHeight;
  }, [lines.length, last]);
  if (lines.length === 0) return null;
  return (
    <div className="server-log scroll mono" ref={ref}>
      {lines.map((l, i) => (
        <div key={i}>{l}</div>
      ))}
    </div>
  );
}

function Button(p: { label: string; off: string | null | undefined; hover: string; white?: boolean; onClick: () => void }) {
  if (p.off === undefined) return null;
  return (
    <button className={p.white ? "white" : ""} disabled={p.off !== null} title={p.off ?? p.hover} onClick={p.onClick}>
      {p.label}
    </button>
  );
}

function Section(p: { title: string; help: string; part: Part; children?: React.ReactNode }) {
  const [files, setFiles] = useState(false);
  const { part } = p;
  return (
    <div className="server">
      <Heading title={p.title} help={p.help} />
      <div className="row wrap">
        <span className={toneClass(part.tone)}>{part.text}</span>
        {part.tag && <span className="weak">{part.tag}</span>}
        <span className="grow" />
        {p.children}
      </div>
      {part.warn && <span className="amber">{part.warn}</span>}
      {part.note && <span className="weak small">{part.note}</span>}
      {part.progress && (
        <>
          <span className="weak small">{part.progress.stage}</span>
          <div className="progress">
            <div style={{ width: `${part.progress.total > 0 ? Math.round((100 * part.progress.done) / part.progress.total) : 0}%` }} />
          </div>
        </>
      )}
      {part.log && <Log lines={part.log} />}
      {part.paths.length > 0 && (
        <>
          <div className="row weak small" onClick={() => setFiles(!files)}>
            {files ? "⏷" : "⏵"} Files
          </div>
          {files &&
            part.paths.map(([name, path]) => (
              <div className="row small" key={name}>
                <span className="weak server-path-name">{name}</span>
                <Cut className="mono">{path}</Cut>
                <Copy text={path} />
              </div>
            ))}
        </>
      )}
    </div>
  );
}

async function resetCharacters() {
  const pick = await ask({
    title: "Reset test characters",
    body: "Copy the real server's characters over the test realm's again. Everything done on the test realm's characters since the last copy is lost; the real characters are only read.",
    esc: "cancel",
    buttons: [
      { key: "reset", label: "Reset test characters", white: true },
      { key: "cancel", label: "Cancel" },
    ],
  });
  if (pick === "reset") run("servers.realm.reset");
}

export function ServersTab() {
  const s = useTopic<Servers>("servers");
  // The output moves all the time: forge sends it only while this tab is open.
  useEffect(() => {
    send({ t: "servers.watch", on: true });
    return () => send({ t: "servers.watch", on: false });
  }, []);
  if (!s) return null;
  const r = s.realm;
  return (
    <div className="servers">
      <Section title="Login server" help="realmd: where the game logs in and picks a realm. Both the test realm and the real server need it; forge starts it by itself when either starts, and stops it when forge closes if forge started it." part={s.login}>
        <Button label="Start" off={s.login.start} hover="Start realmd with its own realmd.conf" onClick={() => run("servers.login.start")} />
        <Button label="Stop" off={s.login.stop} hover="Stop realmd" onClick={() => run("servers.login.stop")} />
      </Section>
      <div className="servers-sides">
        <div className="servers-side">
          <div className="strong">Sandbox</div>
          <Section
            title={`Test realm "${r.name ?? "Forge Test"}"`}
            help="A second world server that runs on the sandbox, so your changes can be played without touching the real server. It reads the world when it starts: restart it to see changes made since."
            part={r}
          >
            <Button label="Start" off={r.start} hover="Start the test realm on the sandbox (and the login server, if it's off)" white onClick={() => run("servers.realm.start")} />
            <Button label="Restart" off={r.restart} hover="Stop it and start it again, so it loads the sandbox as it is now" onClick={() => run("servers.realm.restart")} />
            <Button label="Stop" off={r.stop} hover="Shut the test realm down (it saves its players first)" onClick={() => run("servers.realm.stop")} />
            <Button label="Reset test characters…" off={r.reset} hover="Copy the real characters over the test realm's again" onClick={() => void resetCharacters()} />
          </Section>
          {!!r.changes && <span className="amber">{`${r.changes.toLocaleString()} change${r.changes === 1 ? "" : "s"} since it started: restart it to see them.`}</span>}
          {r.missing && (
            <Warn>
              <span>{r.missing.why}</span>
              <span className="weak small">Run this once as MySQL's root, then press Start again:</span>
              <div className="row">
                <span className="mono server-sql">{r.missing.sql}</span>
                <Copy text={r.missing.sql} />
              </div>
            </Warn>
          )}
          <Section title="Game on the test realm" help="benilla on the sandbox's client data, logged in to the test realm with its own copy of your profile (▶ Sandbox in the bar starts it)." part={s.sandbox_game} />
        </div>
        <div className="servers-side">
          <div className="strong">Live</div>
          <Section
            title="Real server"
            help="Your real mangosd, with its own conf, unchanged. forge stops the one it started when forge closes; one started outside forge is left alone."
            part={s.world}
          >
            <Button label="Start" off={s.world.start} hover="Start the real server" onClick={() => run("servers.world.start")} />
            <Button label="Stop" off={s.world.stop} hover="Shut the real server down (it saves its players first)" onClick={() => run("servers.world.stop")} />
          </Section>
          <Section title="Game on the real server" help="benilla as you would start it yourself: the real client data, your own profile and realm (▶ Live in the bar starts it)." part={s.live_game} />
        </div>
      </div>
    </div>
  );
}

/** ▶ Sandbox was pressed while the test realm runs with older data: restart it first? */
export function PlayAsk() {
  const changes = useTopic<number | null>("play.ask");
  const asking = useRef(false);
  useEffect(() => {
    if (changes === null || changes === undefined || asking.current) return;
    asking.current = true;
    void ask({
      title: "The test realm hasn't loaded your latest changes",
      body: `${changes.toLocaleString()} change${changes === 1 ? "" : "s"} were made since it started. The server reads the world when it starts, so the game won't show them until it restarts (about half a minute).`,
      esc: "cancel",
      buttons: [
        { key: "restart", label: "Restart and play", white: true },
        { key: "anyway", label: "Play anyway" },
        { key: "cancel", label: "Cancel" },
      ],
    }).then((how) => {
      asking.current = false;
      void call("servers.play", { how }).catch((e) => notify((e as Error).message));
    });
  }, [changes]);
  return null;
}
