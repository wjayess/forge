// Settings › Servers: what forge runs. The login server, the server (mangosd) and the game.
// Each section: its state, its buttons, where its files are (📋) and its last output lines.
// The game's section also holds its login, for ▶ Play and Restart to log in by themselves.

import { useEffect, useRef, useState } from "react";
import { call, send, useTopic } from "../bridge";
import { Copy, Cut } from "../kit/basics";
import { TextBox } from "../kit/boxes";
import { FieldRow, Heading } from "../kit/layout";
import { notify } from "../kit/toasts";
import { toneClass } from "./status";

type Part = {
  text: string;
  tone: string;
  tag?: string | null;
  /** null = the button works; else why it doesn't (shown on hover). */
  start?: string | null;
  stop?: string | null;
  restart?: string | null;
  paths: [string, string][];
  note?: string | null;
  warn?: string | null;
  log?: string[] | null;
  /** Changes were made since the server started: it shows them after a restart. */
  stale?: boolean;
  /** The game's login, as forge.toml has it. */
  account?: string;
  password?: string;
};
type Servers = { login: Part; world: Part; game: Part };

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

/** The game's login: typed once, so ▶ Play and Restart log in without the login screen. */
function GameLogin({ part }: { part: Part }) {
  // The boxes are the user's while the tab is open; forge keeps what was last typed.
  const [account, setAccount] = useState(part.account ?? "");
  const [password, setPassword] = useState(part.password ?? "");
  const save = (a: string, p: string) => run("servers.game.login", { account: a, password: p });
  return (
    <div className="grid">
      <FieldRow name="Account" help="The game account ▶ Play and Restart log in as, so the login screen is skipped. Empty: you log in yourself (Restart still picks the character you were on).">
        <TextBox value={account} onChange={(a) => (setAccount(a), save(a, password))} />
      </FieldRow>
      <FieldRow name="Password" help="That account's password. Saved in plain text in forge.toml and handed to the game when forge starts it." under={password ? <span className="amber small">Saved in plain text in forge.toml.</span> : undefined}>
        <TextBox password value={password} onChange={(p) => (setPassword(p), save(account, p))} />
      </FieldRow>
    </div>
  );
}

function Section(p: { title: string; help: string; part: Part; children?: React.ReactNode; under?: React.ReactNode }) {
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
      {p.under}
      {part.warn && <span className="amber">{part.warn}</span>}
      {part.note && <span className="weak small">{part.note}</span>}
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

export function ServersTab() {
  const s = useTopic<Servers>("servers");
  // The output moves all the time: forge sends it only while this tab is open.
  useEffect(() => {
    send({ t: "servers.watch", on: true });
    return () => send({ t: "servers.watch", on: false });
  }, []);
  if (!s) return null;
  const w = s.world;
  return (
    <div className="servers">
      <Section title="Login server" help="realmd: where the game logs in and picks a realm. forge starts it by itself when the server starts, and stops it when forge closes if forge started it." part={s.login}>
        <Button label="Start" off={s.login.start} hover="Start realmd with its own realmd.conf" onClick={() => run("servers.login.start")} />
        <Button label="Stop" off={s.login.stop} hover="Stop realmd" onClick={() => run("servers.login.stop")} />
      </Section>
      <Section
        title="Server"
        help="mangosd, with its own conf, unchanged. It reads the world when it starts: restart it to see changes made since. forge stops the one it started when forge closes; one started outside forge is left alone."
        part={w}
      >
        <Button label="Start" off={w.start} hover="Start the server (and the login server, if it's off)" white onClick={() => run("servers.world.start")} />
        <Button label="Restart" off={w.restart} hover="Stop it and start it again, so it reads the world as it is now" onClick={() => run("servers.world.restart")} />
        <Button label="Stop" off={w.stop} hover="Shut the server down (it saves its players first)" onClick={() => run("servers.world.stop")} />
      </Section>
      {w.stale && <span className="amber">Changes were made since it started: restart it to see them.</span>}
      <Section title="Game" help="benilla, as you would start it yourself: the client's data, your own profile and realm. ▶ Play in the bar starts it; ↻ restarts the server and the game, back on the character you were on; ■ stops the game and both servers." part={s.game} under={<GameLogin part={s.game} />} />
    </div>
  );
}
