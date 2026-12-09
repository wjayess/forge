// The top of an editor's contents: ⏴ Back / Forward ⏵, who the record is (its name, id and
// patch row), ↺ Revert, 💾 Save and ✚ New; under it the `<subname>` and the line of spawn
// buttons and 🗑 Delete.

import { AppState, NEEDS_DATABASE } from "../bridge";
import { int, rows } from "../data/record";
import { Copy, Cut, Help } from "../kit/basics";
import { Choice } from "../kit/boxes";
import type { ListItem } from "../kit/recordlist";
import type { Session } from "./session";
import { SpawnButtons } from "./spawns";
import type { EditorSpec } from "./spec";
import type { Trail } from "./trail";

export function Header<X>(p: {
  spec: EditorSpec<X>;
  s: Session<X>;
  trail: Trail;
  app: AppState;
  /** The list's records, for the names ⏴ Back and Forward ⏵ go to. */
  items: ListItem[];
  /** ✚ New. */
  onNew(): void;
  /** Why 🗑 Delete is greyed, when it is. */
  deleteOff: string | null;
  onDelete(): void;
}) {
  const { spec, s, trail, app } = p;
  const c = s.ctx;
  const nameOf = (id: number) => p.items.find((i) => i.id === id)?.text ?? id;
  const patchRows = c && spec.patches ? rows(c.rec, spec.patches.table) : [];
  const effective = c && spec.patches ? spec.patches.effective(c.loaded) : -1;
  return (
    <>
      <div className="header">
        {trail.back.length > 0 && (
          <button title={`Back to ${nameOf(trail.back.at(-1)!)}`} onClick={() => void trail.go(trail.back.at(-1)!, "back")}>
            ⏴ Back
          </button>
        )}
        {trail.fwd.length > 0 && (
          <button title={`Forward to ${nameOf(trail.fwd.at(-1)!)}`} onClick={() => void trail.go(trail.fwd.at(-1)!, "forward")}>
            Forward ⏵
          </button>
        )}
        {c ? (
          <>
            <Cut className="name" style={{ color: spec.color?.(c) }}>
              {spec.name(c) || "(unnamed)"}
            </Cut>
            <span className="mono">#{spec.shownId?.(c.loaded.id) ?? c.loaded.id}</span>
            <Copy text={spec.shownId?.(c.loaded.id) ?? String(c.loaded.id)} />
            {patchRows.length > 1 && (
              <>
                <Choice
                  value={s.at}
                  onChange={s.setAt}
                  options={patchRows.map((r, i) => ({ value: i, label: `Patch ${int(r, "patch")}${i === effective ? " (used)" : ""}` }))}
                />
                <Help text={'One row per patch; the server uses the newest at or below its WowPatch (marked "used"). Pick the row to edit.'} />
              </>
            )}
            {s.dirty && <span className="amber nowrap">• unsaved</span>}
          </>
        ) : (
          <span>{s.selected !== null ? `Reading the ${spec.noun}…` : `Pick ${/^[aeiou]/i.test(spec.noun) ? "an" : "a"} ${spec.noun} on the left.`}</span>
        )}
        <span className="grow" />
        <button disabled={!s.dirty} title="Throw away the unsaved changes" onClick={s.revert}>
          ↺ Revert
        </button>
        {/* A greyed button gets no hover of its own: the box around it carries it. A red
            ! inside says something stops the save (not "Saving…", nor nothing to save). */}
        <span className="save-wrap" title={s.saveOff ?? (s.dirty ? "Save it: the database row and its file in the changes folder (Undo takes it back)" : "Nothing to save")}>
          <button className={s.stopped ? "stopped" : undefined} disabled={!s.dirty || !!s.saveOff} onClick={() => void s.save()}>
            💾 Save
          </button>
          {s.stopped && <span className="save-stop">!</span>}
        </span>
        {spec.wizard && (
          <>
            <span className="vline" />
            <button disabled={!app.connected} title={app.connected ? spec.newHover : NEEDS_DATABASE} onClick={p.onNew}>
              ✚ New {spec.noun}
            </button>
          </>
        )}
      </div>
      {c && spec.subname?.(c) && <div className="weak">{`<${spec.subname(c)}>`}</div>}
      {c && (spec.canDelete || spec.spawns) && (
        <div className="row">
          {spec.spawns && <SpawnButtons kind={spec.spawns} entry={c.loaded.id} ready={app.connected} leaveTo={c.leaveTo} />}
          {spec.canDelete && (
            // Greyed, the box around it carries the hover (a greyed button has none).
            <span title={p.deleteOff ?? `Delete this ${spec.noun} (asks first, and says what goes and what stays)`}>
              <button className="small" disabled={!!p.deleteOff} onClick={p.onDelete}>
                🗑 Delete {spec.noun}
              </button>
            </span>
          )}
        </div>
      )}
    </>
  );
}
