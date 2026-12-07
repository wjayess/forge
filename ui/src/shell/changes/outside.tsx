// The Changes window's amber box: the rows changed outside forge, each with Keep and
// Discard.

import { Cut, Help, Warn } from "../../kit/basics";
import { Changes, Outside, run } from "./shared";

const OUTSIDE_HELP =
  "These rows are no longer what forge's snapshot of the database has, and forge didn't make the change: SQL run by hand, a GM command, another tool, a VMaNGOS update. " +
  "Keep: the row stays as it is and becomes one of your changes (a file in the changes folder, so Restore works on it). " +
  "Discard: the row is written back to what it was; Undo takes that back. " +
  "Where forge changed the same column too: Keep leaves the database's row and the changes folder follows it, Discard writes forge's change over it. " +
  "Rows a VMaNGOS update changed (run from VMaNGOS updates, below) are listed only where they touch a record you changed: Keep leaves them as the update made them, Discard puts them back as they were before it (a change of yours, so Undo and Restore work).";

function settle(o: Outside, keep: boolean) {
  if (o.clash) run("changes.settle", { token: o.token, mine: !keep });
  else run(keep ? "changes.keep" : "changes.discard", { token: o.token });
}

/** Rows changed outside forge: each waits for Keep or Discard, and nothing writes it until then. */
export function OutsideBox({ c }: { c: Changes }) {
  const n = c.outside_total;
  const tables = c.notes.length;
  return (
    <Warn>
      <span className="row">
        <span className="strong">
          {n === 0
            ? `${tables} table${tables === 1 ? " was" : "s were"} changed outside forge`
            : n === 1
              ? "1 row was changed outside forge"
              : `${n.toLocaleString()} rows were changed outside forge`}
        </span>
        <Help text={OUTSIDE_HELP} />
      </span>
      <div className="changes-clashes scroll">
        {c.outside.map((o) => (
          <div className="row" key={o.token}>
            <span className="mono nowrap">{o.what}</span>
            <button
              className="small"
              disabled={c.busy}
              title={
                o.clash
                  ? "Leave the database's row: the changes folder follows it"
                  : o.update
                    ? "Leave it as the update made it"
                    : "Leave the row as it is: it becomes one of your changes"
              }
              onClick={() => settle(o, true)}
            >
              Keep
            </button>
            <button
              className="small"
              disabled={c.busy}
              title={
                o.clash
                  ? "Write forge's change over the database's row"
                  : o.update
                    ? "Put it back as it was before the update"
                    : "Write the row back to what it was"
              }
              onClick={() => settle(o, false)}
            >
              Discard
            </button>
            <Cut className="weak small">{(o.update ? "by the update, " : "") + (o.detail ? `${o.how}: ${o.detail}` : o.how)}</Cut>
          </div>
        ))}
        {n > c.outside.length && <span className="weak small">{`and ${(n - c.outside.length).toLocaleString()} more`}</span>}
        {c.notes.map((note) => (
          <span className="small" key={note}>
            {`${note}: it can't be compared row by row. A new snapshot takes it as it is.`}
          </span>
        ))}
      </div>
    </Warn>
  );
}
