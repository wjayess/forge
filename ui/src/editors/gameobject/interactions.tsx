// The gameobject editor's Interactions tab: the settings of its type, drawn from the data
// forge sends (one field per data column the type uses), with its lock and gossip menu.

import { ReactNode } from "react";
import { int, setInt, text } from "../../data/record";
import type { FieldSpec, RowCtx, SectionSpec } from "../../editor/spec";
import { Copy } from "../../kit/basics";
import { Check, IdBox, NumberBox } from "../../kit/boxes";
import { GossipBox } from "../../lists/gossip";
import { LockBox } from "../../lists/lock";
import { PAGES_HELP, PagesBox } from "../../lists/pages";
import { data, Extra, host, Names, setRow, State, T, TypeField, typeOf } from "./shared";

/** Kept in their own boxes: the loot table (the Loot tab), the gossip menu and the lock (under
 *  the settings). */
const OWN_BOX = new Set(["loot", "gossip", "lock", "page"]);
const I32: [number, number] = [-2147483648, 2147483647];
const U31: [number, number] = [0, 2147483647];

/** One of a type's settings, drawn by its kind. */
function setting([k, label, kind, help, rare]: TypeField, st: State, n: Names): FieldSpec<Extra> {
  const col = data(k);
  const draw = (c: RowCtx<Extra>): ReactNode => {
    const v = int(c.row, col);
    const set = (x: number) => c.setRow((r) => setInt(r, col, x));
    switch (kind) {
      case "bool":
        return <Check value={v !== 0} onChange={(on) => set(on ? 1 : 0)} />;
      case "spell":
        return <IdBox value={v} lookup={st.dbc.spells} onChange={set} />;
      case "quest":
        return <IdBox value={v} lookup={st.quests} onChange={set} />;
      case "object":
        return <IdBox value={v} lookup={n.objects} onChange={set} />;
      case "creature":
        return <IdBox value={v} lookup={st.creatures} onChange={set} />;
      case "autoclose":
        // Stored as seconds × 0x10000.
        return (
          <span className="row">
            <NumberBox decimal value={Math.round((v / 65536) * 10) / 10} min={0} max={32767} onChange={(s) => set(Math.round(s * 65536))} />
            <span>s</span>
          </span>
        );
      case "event": {
        const steps = c.loaded.scripts[v];
        return (
          <span className="row">
            <NumberBox value={v} min={U31[0]} max={U31[1]} onChange={set} />
            {v > 0 &&
              (steps ? (
                <span className="weak" title={`event_scripts ${v} (read only):\n${steps.join("\n")}`}>
                  {steps.length === 1 ? "1 step" : `${steps.length} steps`}
                </span>
              ) : (
                <span className="weak">no steps read</span>
              ))}
          </span>
        );
      }
      case "secs":
      case "yd":
        return (
          <span className="row">
            <NumberBox value={v} min={U31[0]} max={U31[1]} onChange={set} />
            <span>{kind === "secs" ? "s" : "yd"}</span>
          </span>
        );
      default:
        return (
          <span className="row">
            <NumberBox value={v} min={I32[0]} max={I32[1]} onChange={set} />
            {kind !== "num" && v !== 0 && <Copy text={String(v)} />}
          </span>
        );
    }
  };
  return { kind: "custom", label, help: `${help}\n\nStored in ${col}.`, rare, draw };
}

/** Interactions: one section per type (shown for the record's), its settings as fields; its
 *  lock, text and gossip menu as boxes under them. */
export function interactions(n: Names, st: State): SectionSpec<Extra>[] {
  const help = "The type's own settings (data0 … data23 in the table: what each means depends on the type).";
  const out: SectionSpec<Extra>[] = n.types.map((t) => {
    const fields = t.fields.filter((f) => !OWN_BOX.has(f[2]));
    const lock = t.fields.find((f) => f[2] === "lock");
    const lockHelp = lock ? `${lock[3]}. Custom = a lock only it uses (empty = no lock); Shared… = a lock other objects or items use too (a change asks whether it's for all of them). Stored in ${data(lock[0])}.` : "";
    const page = t.fields.find((f) => f[2] === "page");
    return {
      title: "Interactions",
      help,
      table: T,
      when: (c) => typeOf(c) === t.type,
      fields: fields.map((f) => setting(f, st, n)),
      before: fields.length === 0 && !lock && !page && !t.gossip ? () => <div className="weak">{`A ${t.name.toLowerCase()} has no settings of its own.`}</div> : undefined,
      after: (c) => {
        const ref = c.rowOf(T);
        if (!ref) return null;
        return (
          <>
            {lock && (
              <LockBox
                c={c}
                me={{ kind: "object", id: c.loaded.id }}
                name={text(ref.row, "name")}
                row={ref.row}
                column={data(lock[0])}
                setColumn={(id) => setRow(c, (r) => setInt(r, data(lock[0]), id))}
                types={st.locks.types}
                locks={st.locks.locks}
                items={st.items}
                help={lockHelp}
              />
            )}
            {page && (
              <PagesBox
                c={c}
                me={{ kind: "object", id: c.loaded.id }}
                name={text(ref.row, "name")}
                row={ref.row}
                column={data(page[0])}
                setColumn={(id) => setRow(c, (r) => setInt(r, data(page[0]), id))}
                help={`${PAGES_HELP} Stored in ${data(page[0])}.`}
              />
            )}
            {t.gossip && <GossipBox h={host(c, st)} column={t.gossip} row={ref.row} setColumn={(id) => setRow(c, (r) => setInt(r, t.gossip!, id))} />}
          </>
        );
      },
      find: [...(lock ? ["Lock"] : []), ...(page ? ["Text"] : []), ...(t.gossip ? ["Gossip"] : [])],
    };
  });
  out.push({
    title: "Interactions",
    help,
    when: (c) => !n.byType.has(typeOf(c)),
    before: (c) => <div className="weak">{`forge doesn't know what a type ${typeOf(c)} object's settings mean (Advanced has them).`}</div>,
  });
  return out;
}
