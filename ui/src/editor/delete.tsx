// "🗑 Delete …": asks forge what deleting the record would do (what points at it, what goes
// either way, its lists and who else uses them), then **<Noun> and its lists** (white) │
// **Just the <noun>** │ Cancel; a record with no lists of its own (`alone`: a quest) has
// **🗑 Delete <noun>** (white) │ Cancel. Nothing may point at a deleted record: while anything
// does, only Cancel. One history entry; lists something else uses are kept and named after.

import { useEffect, useState } from "react";
import { call } from "../bridge";
import { notify } from "../kit/toasts";
import { Modal } from "../kit/windows";

type Plan = {
  entry: number;
  name: string;
  blockers: string[];
  just_blockers: string[];
  always: string[];
  notes: string[];
  lists: { title: string; shared_with: string[] }[];
};

const cap = (s: string) => s.charAt(0).toUpperCase() + s.slice(1);

export function DeletePrompt(props: { kind: string; noun: string; alone?: boolean; id: number; onClose(): void; onDeleted(): void }) {
  const { noun, alone } = props;
  const [plan, setPlan] = useState<Plan | null>(null);
  const [busy, setBusy] = useState(false);
  useEffect(() => {
    call<Plan>(`${props.kind}.plan_delete`, { id: props.id })
      .then(setPlan)
      .catch((e: Error) => {
        notify(`Can't delete ${noun} ${props.id}: ${e.message}`);
        props.onClose();
      });
  }, []); // eslint-disable-line react-hooks/exhaustive-deps

  const go = async (withLists: boolean) => {
    setBusy(true);
    try {
      const r = await call<{ kept: string[] }>(`${props.kind}.delete`, { id: props.id, with_lists: withLists });
      for (const k of r.kept) notify(`Not deleted: ${k}.`);
      props.onDeleted();
    } catch (e) {
      notify(`Couldn't delete the ${noun}: ${(e as Error).message}`);
      setBusy(false);
    }
  };

  const lines = (l: string[], cls = "") => l.map((t, i) => <div key={i} className={cls}>– {t}</div>);
  return (
    <Modal title={plan ? `Delete ${plan.name} (${plan.entry})?` : `Delete ${noun} ${props.id}?`} width={580} onClose={props.onClose}>
      <div className="prompt-body scroll" style={{ maxHeight: 380 }}>
        {!plan ? (
          <div>Checking what points at it…</div>
        ) : plan.blockers.length > 0 ? (
          <>
            <div className="amber">
              It can't be deleted yet: these point at it, and nothing may point at a deleted {noun}. Change them first.
            </div>
            {lines(plan.blockers, "amber")}
          </>
        ) : (
          <>
            <div className="strong">{alone ? "Goes with it" : "Goes either way"}</div>
            {lines(plan.always)}
            {!alone && (
              <div className="strong" style={{ marginTop: 6 }}>
                Its lists
              </div>
            )}
            {!alone && plan.lists.length === 0 && <div className="weak">It names no lists.</div>}
            {plan.lists.map((l, i) => {
              const who = l.shared_with.slice(0, 3).concat(l.shared_with.length > 3 ? [`${l.shared_with.length - 3} more`] : []);
              return (
                <div key={i} title={l.shared_with.length > 3 ? l.shared_with.join("\n") : undefined}>
                  –{" "}
                  {l.shared_with.length === 0
                    ? `${l.title}: only it uses it, so it goes with "${cap(noun)} and its lists"`
                    : `${l.title}: kept either way, also used by ${who.join(", ")}`}
                </div>
              );
            })}
            {!alone && <div className="weak">Shared drop lists and texts its lists use are kept (they don't point at it).</div>}
            {plan.notes.length > 0 && <div style={{ marginTop: 6 }}>{lines(plan.notes, "amber")}</div>}
          </>
        )}
      </div>
      <div className="prompt-buttons">
        {plan && alone && (
          <button
            className="white"
            disabled={busy || plan.blockers.length > 0}
            title={plan.blockers.length > 0 ? "Change what points at it first" : "Delete it (one history entry: Undo puts it all back)"}
            onClick={() => void go(false)}
          >
            🗑 Delete {noun}
          </button>
        )}
        {plan && !alone && (
          <>
            <button
              className="white"
              disabled={busy || plan.blockers.length > 0}
              title={plan.blockers.length > 0 ? "Change what points at it first" : "Delete it and every list only it uses (one history entry: Undo puts it all back)"}
              onClick={() => void go(true)}
            >
              {cap(noun)} and its lists
            </button>
            <button
              disabled={busy || plan.blockers.length > 0 || plan.just_blockers.length > 0}
              title={
                plan.blockers.length > 0
                  ? "Change what points at it first"
                  : (plan.just_blockers[0] ?? "Delete it and the rows that are only about it; its lists stay")
              }
              onClick={() => void go(false)}
            >
              Just the {noun}
            </button>
          </>
        )}
        <button onClick={props.onClose}>Cancel</button>
      </div>
    </Modal>
  );
}
