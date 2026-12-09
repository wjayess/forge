// "🗑 Delete …": asks forge what deleting the record would do, then one question naming the
// record and everything that goes with it: its own rows, its spawns (counted), its lists
// nothing else uses (shared ones named as kept). **Confirm** (the popup's Submit: Enter) │
// Cancel. When other records point at it and forge can take that away (a row only there to
// point at it is deleted, a column naming it is cleared, slots after it move up), a red
// "Confirm also changes these:" lists each ("Kill objective for Quest Hogger (176): this
// objective will be removed.") and Confirm is red. A quest left with no objective is deleted
// too ("…: it's the quest's only objective, so the quest is deleted too"), with what its own
// delete takes and changes under it. What forge can't change here (conditions,
// script steps, spells …) only blocks: Cancel alone. One history entry, so Undo brings
// everything back.
//
// While anything blocks it, 🗑 Delete is greyed, its hover saying what (`useDeleteBlock`: the
// plan is asked for shortly after a record opens, and again after each change).

import { useEffect, useState } from "react";
import { call } from "../bridge";
import { notify } from "../kit/toasts";
import { Modal, Submit } from "../kit/windows";

type Plan = {
  entry: number;
  name: string;
  spawns: number;
  blockers: string[];
  fixable: string[];
  always: string[];
  notes: string[];
  lists: { title: string; shared_with: string[] }[];
  /** Quests deleted with it (it was their only objective). */
  quests: { entry: number; name: string; always: string[]; fixable: string[]; notes: string[] }[];
};

/** What stops record `id` of `kind` from being deleted, in a line for 🗑 Delete's hover
 *  ("Can't be deleted: a script step names it (generic_scripts 12), and 3 more"), or null when
 *  nothing does. Until forge has said, it can't be deleted either ("Checking…"), so neither 🗑
 *  nor the Delete key acts on a record not yet checked. Asked for once the record has been
 *  open a moment (stepping through the list asks nothing) and again when `history` moves. */
export function useDeleteBlock(kind: string, id: number | null, history: number, on: boolean): string | null {
  const [block, setBlock] = useState<{ id: number; history: number; text: string | null } | null>(null);
  useEffect(() => {
    if (!on || id === null) return;
    let live = true;
    const later = setTimeout(() => {
      call<Plan>(`${kind}.plan_delete`, { id }).then(
        (plan) => live && setBlock({ id, history, text: blockLine([...plan.blockers]) }),
        (e: Error) => live && setBlock({ id, history, text: `Can't be deleted: ${e.message}` }),
      );
    }, 400);
    return () => {
      live = false;
      clearTimeout(later);
    };
  }, [kind, id, history, on]);
  if (!on || id === null) return null;
  return block && block.id === id && block.history === history ? block.text : "Checking whether it can be deleted…";
}

/** The first blocker, and how many more. */
function blockLine(blockers: string[]): string | null {
  const first = blockers[0]?.replace(/\.$/, "");
  if (!first) return null;
  const more = blockers.length - 1;
  // "A script step…" reads on as "a script step…"; "AI event…" stays as it is.
  const lead = /^[A-Z][a-z]/.test(first) ? first.charAt(0).toLowerCase() + first.slice(1) : first;
  return `Can't be deleted: ${lead}${more > 0 ? `, and ${more} more` : ""}`;
}

export function DeletePrompt(props: { kind: string; noun: string; id: number; onClose(): void; onDeleted(): void }) {
  const { noun } = props;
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

  const go = async (fix: boolean) => {
    setBusy(true);
    try {
      const r = await call<{ kept: string[] }>(`${props.kind}.delete`, { id: props.id, fix });
      for (const k of r.kept) notify(`Kept: ${k}.`);
      props.onDeleted();
    } catch (e) {
      notify(`Couldn't delete the ${noun}: ${(e as Error).message}`);
      setBusy(false);
    }
  };

  const lines = (l: string[], cls = "") => l.map((t, i) => <div key={i} className={cls}>– {t}</div>);
  const going = plan?.lists.filter((l) => l.shared_with.length === 0) ?? [];
  const kept = plan?.lists.filter((l) => l.shared_with.length > 0) ?? [];
  const blocked = !!plan && plan.blockers.length > 0;
  const fixing = !!plan && !blocked && plan.fixable.length > 0;
  return (
    <Modal title={plan ? `Delete ${plan.name} (${plan.entry})?` : `Delete ${noun} ${props.id}?`} width={580} onClose={props.onClose}>
      <div className="prompt-body scroll" style={{ maxHeight: 380 }}>
        {!plan ? (
          <div>Checking what goes with it…</div>
        ) : (
          <>
            <div className="strong">Goes with it</div>
            {lines(plan.always)}
            {going.map((l, i) => (
              <div key={i}>– {l.title}: only it uses it</div>
            ))}
            {kept.map((l, i) => {
              const who = l.shared_with.slice(0, 3).concat(l.shared_with.length > 3 ? [`${l.shared_with.length - 3} more`] : []);
              return (
                <div key={i} className="weak" title={l.shared_with.length > 3 ? l.shared_with.join("\n") : undefined}>
                  – Kept: {l.title}, also used by {who.join(", ")}
                </div>
              );
            })}
            {plan.blockers.length > 0 && (
              <>
                <div className="amber strong" style={{ marginTop: 6 }}>
                  It can't be deleted yet: these point at it, and forge can't change them here
                </div>
                {lines(plan.blockers, "amber")}
              </>
            )}
            {plan.fixable.length > 0 && (
              <>
                <div className="red strong" style={{ marginTop: 6 }}>
                  {blocked ? "These point at it too (Confirm will change them once it can be deleted):" : "Confirm also changes these:"}
                </div>
                {lines(plan.fixable, "red")}
              </>
            )}
            {plan.quests.map((q) => (
              <div key={q.entry} style={{ marginTop: 6 }}>
                <div className="red strong">{`Quest ${q.name} (${q.entry}) is deleted too, with:`}</div>
                <div style={{ paddingLeft: 14 }}>
                  {lines(q.always, "red")}
                  {lines(q.fixable, "red")}
                  {lines(q.notes, "amber")}
                </div>
              </div>
            ))}
            {plan.notes.length > 0 && <div style={{ marginTop: 6 }}>{lines(plan.notes, "amber")}</div>}
          </>
        )}
      </div>
      <div className="prompt-buttons">
        {plan && !blocked && (
          <Submit
            danger={fixing}
            disabled={busy}
            title={fixing ? "Delete it and change the records in red as each line says (Undo brings everything back)" : "Delete it (Undo brings everything back)"}
            onClick={() => void go(fixing)}
          >
            Confirm
          </Submit>
        )}
        <button onClick={props.onClose}>Cancel</button>
      </div>
    </Modal>
  );
}
