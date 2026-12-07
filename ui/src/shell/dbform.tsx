// The database connection's fields, for Settings › Database and the start menu: where the
// world database is and who forge logs in as (the server's own mangosd.conf settings, or
// typed here).

import { Check, NumberBox, TextBox } from "../kit/boxes";
import { FieldRow, Section } from "../kit/layout";

export type DbForm = { use_server_conf: boolean; host: string; port: number; world_db: string; patch: number; user: string; password: string; auto_connect: boolean };

export function DatabaseFields(p: {
  form: DbForm;
  /** The connection as mangosd.conf has it (null: no conf was read). */
  conf: DbForm | null;
  confError: string | null;
  onChange: (form: DbForm) => void;
}) {
  const { form } = p;
  const set = (part: Partial<DbForm>) => p.onChange({ ...form, ...part });
  // With the server's settings the connection shows what mangosd.conf says, greyed.
  const conn = form.use_server_conf && p.conf ? p.conf : form;
  const off = form.use_server_conf;
  return (
    <>
      <Section title="World database">
        <div className="grid">
          <FieldRow name="From the server" help="Take the host, port, login, world database and patch from the server's mangosd.conf every time forge starts, so forge always edits the database the server uses, logged in as the server is. Off: the values typed below.">
            <Check value={form.use_server_conf} label="Use the server's mangosd.conf settings" onChange={(on) => set({ use_server_conf: on })} />
          </FieldRow>
          {form.use_server_conf && p.confError && <span className="red">{p.confError}</span>}
          <FieldRow name="Host" help="The MySQL server's address (127.0.0.1 = this computer).">
            <TextBox value={conn.host} disabled={off} onChange={(host) => set({ host })} />
          </FieldRow>
          <FieldRow name="Port" help="The MySQL server's port (3306 unless it was changed).">
            <NumberBox value={conn.port} min={1} max={65535} disabled={off} onChange={(port) => set({ port })} />
          </FieldRow>
          <FieldRow name="User" help="The MySQL user forge logs in as. It must be able to read the world database and change its rows (SELECT, INSERT, UPDATE, DELETE), as the server's own user can. forge keeps nothing of its own in the database server.">
            <TextBox value={conn.user} disabled={off} onChange={(user) => set({ user })} />
          </FieldRow>
          <FieldRow name="Password" help="That user's password. One typed here is saved in plain text in forge.toml; the server's own stays in mangosd.conf." under={off ? undefined : <span className="amber small">Saved in plain text in forge.toml.</span>}>
            <TextBox password value={conn.password} disabled={off} onChange={(password) => set({ password })} />
          </FieldRow>
          <FieldRow name="World database" help="The VMaNGOS world database (mangos). forge edits it directly; every change is also a small file in the changes folder.">
            <TextBox value={conn.world_db} disabled={off} onChange={(world_db) => set({ world_db })} />
          </FieldRow>
          <FieldRow name="Patch" help="The content patch, as mangosd.conf's WowPatch (10 = 1.12): forge shows the templates and spawns the server would use at it.">
            <NumberBox value={conn.patch} min={0} max={10} disabled={off} onChange={(patch) => set({ patch })} />
          </FieldRow>
        </div>
      </Section>
    </>
  );
}
