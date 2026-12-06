// The database connection's fields, for Settings › Database and the start menu: where the
// world database is (the server's own mangosd.conf settings, or typed here) and forge's own
// MySQL login.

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
          <FieldRow name="From the server" help="Take the host, port, world database and patch from the server's mangosd.conf every time forge starts, so forge always reads the database the server uses. Off: the values typed below.">
            <Check value={form.use_server_conf} label="Use the server's mangosd.conf settings" onChange={(on) => set({ use_server_conf: on })} />
          </FieldRow>
          {form.use_server_conf && p.confError && <span className="red">{p.confError}</span>}
          <FieldRow name="Host" help="The MySQL server's address (127.0.0.1 = this computer).">
            <TextBox value={conn.host} disabled={off} onChange={(host) => set({ host })} />
          </FieldRow>
          <FieldRow name="Port" help="The MySQL server's port (3306 unless it was changed).">
            <NumberBox value={conn.port} min={1} max={65535} disabled={off} onChange={(port) => set({ port })} />
          </FieldRow>
          <FieldRow name="World database" help="The VMaNGOS world database (mangos): the real one. forge copies it into the sandbox, and writes it only when you Publish.">
            <TextBox value={conn.world_db} disabled={off} onChange={(world_db) => set({ world_db })} />
          </FieldRow>
          <FieldRow name="Patch" help="The content patch, as mangosd.conf's WowPatch (10 = 1.12): forge shows the templates and spawns the server would use at it.">
            <NumberBox value={conn.patch} min={0} max={10} disabled={off} onChange={(patch) => set({ patch })} />
          </FieldRow>
        </div>
      </Section>
      <Section title="forge's own login" help="forge's own MySQL user: it writes only the forge_… databases (and the world database's rows when you Publish) and reads the rest. It never logs in as the server's user.">
        <div className="grid">
          <FieldRow name="User" help="forge's MySQL user (forge unless you made another).">
            <TextBox value={form.user} onChange={(user) => set({ user })} />
          </FieldRow>
          <FieldRow name="Password" help="That user's password. Saved in plain text in forge.toml.">
            <TextBox password value={form.password} onChange={(password) => set({ password })} />
          </FieldRow>
        </div>
      </Section>
    </>
  );
}
