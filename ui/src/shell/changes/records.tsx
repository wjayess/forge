// The Changes window's list: a row per thing changed, unfolded into a line per change, each
// with its Restore (which asks first, naming the later changes it takes from).

import { useEffect, useMemo, useRef, useState } from "react";
import { Cut } from "../../kit/basics";
import { ask } from "../../kit/windows";
import { Affected, Change, changeHeight, changeLine, plural, Rec, ROW_H, rowLine, run, when } from "./shared";

/** The later changes a restore takes something from, one line each. */
function AffectedLines({ list }: { list: Affected[] }) {
  return (
    <>
      {list.map((a, i) => {
        const at = when(a.time);
        return <span key={i}>{`• "${a.label}"${at ? ` (${at})` : ""}: ${a.whole ? "all of it" : a.cols.join(", ")}`}</span>;
      })}
    </>
  );
}

export async function restoreChange(c: Change) {
  const at = when(c.time);
  const n = c.affected.length;
  const pick = await ask({
    title: "Restore",
    body: (
      <>
        <span>{`Restore "${c.label}"${at ? ` (${at})` : ""}?`}</span>
        <span>Each row it wrote goes back to what it was before it, and it leaves this list.</span>
        {n > 0 && <span className="amber">{`Later ${n === 1 ? "change" : "changes"} to the same columns lose them too:`}</span>}
        {n > 0 && <AffectedLines list={c.affected} />}
        {n > 0 && <span>A change left with nothing leaves the list.</span>}
        <span>Undo takes {n > 0 ? "all of it" : "it"} back.</span>
      </>
    ),
    esc: "cancel",
    buttons: [
      { key: "yes", label: "Restore", submit: true },
      { key: "cancel", label: "Cancel" },
    ],
  });
  if (pick === "yes") run("changes.restore", { ids: [c.id], label: c.label });
}

export async function restoreRecord(r: Rec) {
  const n = r.affected.length;
  const pick = await ask({
    title: "Restore",
    body: (
      <>
        <span>{`Restore ${r.title}?`}</span>
        <span>{`Its ${plural(r.changes.length, "change")} ${r.changes.length === 1 ? "is" : "are"} taken back: everything goes back to how it was before forge changed it.`}</span>
        {n > 0 && <span className="amber">{`Later ${n === 1 ? "change" : "changes"} to the same columns lose them too:`}</span>}
        {n > 0 && <AffectedLines list={r.affected} />}
        <span>Undo takes all of it back.</span>
      </>
    ),
    esc: "cancel",
    buttons: [
      { key: "yes", label: "Restore", submit: true },
      { key: "cancel", label: "Cancel" },
    ],
  });
  if (pick === "yes") run("changes.restore", { ids: r.changes.map((c) => c.id), label: r.title });
}

/** A thing and the changes shown under it (all, or the ones a search found). */
export type Shown = { rec: Rec; changes: Change[]; open: boolean };
const heightOf = (s: Shown) => ROW_H + (s.open ? s.changes.reduce((h, c) => h + changeHeight(c), 0) : 0);

/** Only the things in view are drawn (a changes folder can hold thousands). */
/** The lit row (↑ / ↓): a thing, or one of its changes. */
export type Lit = { key: string; change: string | null };

export function Records(p: { list: Shown[]; busy: boolean; toggle: (key: string) => void; hot: Lit | null }) {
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
  // Where each thing starts (each is as tall as its open changes).
  const starts = useMemo(() => {
    const out = [0];
    for (const s of p.list) out.push(out[out.length - 1] + heightOf(s));
    return out;
  }, [p.list]);
  const at = (y: number) => {
    let lo = 0;
    let hi = p.list.length;
    while (lo < hi) {
      const mid = (lo + hi) >> 1;
      if (starts[mid + 1] <= y) lo = mid + 1;
      else hi = mid;
    }
    return lo;
  };
  // The lit thing (↑ / ↓) is kept in view.
  useEffect(() => {
    const el = ref.current;
    const i = p.list.findIndex((s) => s.rec.key === p.hot?.key);
    if (!el || i < 0) return;
    let y = starts[i];
    if (p.hot?.change != null) {
      y += ROW_H;
      for (const c of p.list[i].changes) {
        if (c.id === p.hot.change) break;
        y += changeHeight(c);
      }
    }
    if (y < el.scrollTop) el.scrollTop = y;
    else if (y + ROW_H > el.scrollTop + el.clientHeight) el.scrollTop = y + ROW_H - el.clientHeight;
    setTop(el.scrollTop);
  }, [p.hot]); // eslint-disable-line react-hooks/exhaustive-deps
  const first = Math.max(0, at(top) - 4);
  const last = Math.min(p.list.length, at(top + height) + 5);
  return (
    <div className="changes-list scroll" ref={ref} onScroll={(e) => setTop(e.currentTarget.scrollTop)}>
      <div style={{ height: starts[p.list.length], position: "relative" }}>
        {p.list.slice(first, last).map((s, i) => {
          const r = s.rec;
          const n = r.changes.length;
          return (
            <div key={r.key} className="changes-rec" style={{ top: starts[first + i], height: heightOf(s) }}>
              <div className={"changes-row" + (r.key === p.hot?.key && p.hot.change === null ? " hot" : "")} style={{ height: ROW_H }}>
                <button className="icon" title={s.open ? "Hide its changes" : "Show its changes"} onClick={() => p.toggle(r.key)}>
                  {s.open ? "⏷" : "⏵"}
                </button>
                <Cut className="strong">{r.title}</Cut>
                <button className="small" disabled={p.busy} title="Take back all of its changes" onClick={() => void restoreRecord(r)}>
                  Restore
                </button>
                <span className="grow" />
                <span className="weak small nowrap">{[plural(n, "change"), when(r.time)].filter(Boolean).join(" · ")}</span>
              </div>
              {s.open &&
                s.changes.map((c) => (
                  <div key={c.id} className="changes-change" style={{ height: changeHeight(c) }}>
                    <div
                      className={"changes-row sub" + (r.key === p.hot?.key && p.hot.change === c.id ? " hot" : "")}
                      style={{ height: ROW_H }}
                      title={c.rows.length > 1 ? c.rows.map(rowLine).join("\n") : undefined}
                    >
                      <Cut>{changeLine(c)}</Cut>
                      <button className="small" disabled={p.busy} title="Take back this change" onClick={() => void restoreChange(c)}>
                        Restore
                      </button>
                      <span className="grow" />
                      <span className="weak small nowrap">{[c.rows.length > 1 ? plural(c.rows.length, "row") : "", when(c.time)].filter(Boolean).join(" · ")}</span>
                    </div>
                  </div>
                ))}
            </div>
          );
        })}
      </div>
    </div>
  );
}
