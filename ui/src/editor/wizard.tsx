// The one-page "✚ New …" wizard (every editor's but the quest's): a few fields under a title
// naming the new record's id and name, Cancel and "✚ Create …". The quest editor's six-step
// wizard is its own, titled the same way (`wizardTitle`).
//
//   function NewItem(p: WizardProps) {
//     const w = useWizard("item", p);                  // the next free id, the Create call
//     const [v, setV] = useState({ name: "", … });     // what the wizard asks for
//     const blocker = v.name.trim() === "" ? "Give it a name" : null;
//     return (
//       <Wizard noun="item" name={v.name} w={w} p={p} blocker={blocker} onCreate={() => w.create(v)}
//               after="Stats and prices are set in the editor afterwards.">
//         <FieldRow name="Name" help="…">…</FieldRow>
//       </Wizard>                                       titled "New item: 23721 Thunderfury"
//     );
//   }
//
// forge answers `<key>.next_id` and `<key>.add` for every editor (web/editor.rs).

import { ReactNode, useEffect, useState } from "react";
import { call } from "../bridge";
import { Modal, Submit } from "../kit/windows";
import type { WizardProps } from "./spec";

export type WizardState = {
  /** The id the new record will get (null until forge says). */
  id: number | null;
  error: string | null;
  adding: boolean;
  /** Ask forge to make it from these values; the editor then opens it. */
  create(args: object): void;
};

/** A wizard's dealings with forge: the next free id of `key` ("item"), and Create. */
export function useWizard(key: string, p: WizardProps): WizardState {
  const [id, setId] = useState<number | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [adding, setAdding] = useState(false);
  useEffect(() => {
    void call<number>(`${key}.next_id`).then(setId, () => {});
  }, [key]);
  const create = (args: object) => {
    setError(null);
    setAdding(true);
    call<number>(`${key}.add`, args).then(p.onDone, (e: Error) => {
      setError(e.message);
      setAdding(false);
    });
  };
  return { id, error, adding, create };
}

/** Every ✚ New popup's title: what it makes, the id it will get and the name it will go by
 *  ("New item: 23721 Thunderfury"; "…" while the id is being found). */
export const wizardTitle = (noun: string, id: number | null, name: string) => `New ${noun}: ${id ?? "…"}${name.trim() ? ` ${name.trim()}` : ""}`;

/** The wizard's popup, titled by `wizardTitle`: `children` are its field rows, `before` a line
 *  over them ("Started from …"), `after` one under them (what is set later, in the editor).
 *  `blocker` says why it can't be created yet. */
export function Wizard(props: {
  /** "item": the title says "New item: …", the button "✚ Create item". */
  noun: string;
  /** The name the new one will go by, as its editor's list will show it (empty: none yet). */
  name: string;
  width?: number;
  w: WizardState;
  p: WizardProps;
  blocker: string | null;
  onCreate(): void;
  before?: ReactNode;
  after?: ReactNode;
  children: ReactNode;
}) {
  const { w, p } = props;
  const blocker = props.blocker ?? (w.id === null ? "Waiting for a free id…" : null);
  return (
    <Modal title={wizardTitle(props.noun, w.id, props.name)} width={props.width ?? 640} onClose={p.onClose}>
      <div className="hline" />
      {props.before && <div className="weak pad">{props.before}</div>}
      <div className="grid">
        {props.children}
      </div>
      {props.after && <div className="weak pad">{props.after}</div>}
      <div className="hline" />
      <div className="row">
        <button title="Close without adding anything" onClick={p.onClose}>
          Cancel
        </button>
        {w.error && <span className="red">{w.error}</span>}
        <span className="grow" />
        {blocker && <span className="weak">{blocker}</span>}
        <Submit disabled={!!blocker || w.adding || !p.app.connected} title={w.adding ? "Adding…" : (blocker ?? "Add it (Undo takes it back)")} onClick={props.onCreate}>
          ✚ Create {props.noun}
        </Submit>
      </div>
    </Modal>
  );
}
