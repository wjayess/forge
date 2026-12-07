// Messages for the user, bottom right, gone after a few seconds: `notify("Display: …")`.

import { Signal, useSignal } from "./signal";

/** How long a message stays. */
const SHOWN_MS = 6000;

type Toast = { n: number; text: string };

class Toasts {
  private list: Toast[] = [];
  private said = 0;
  /** Tells when a message comes or goes. */
  readonly changed = new Signal();

  readonly notify = (text: string) => {
    const t = { n: ++this.said, text };
    this.list = [...this.list, t];
    this.changed.tell();
    setTimeout(() => {
      this.list = this.list.filter((x) => x !== t);
      this.changed.tell();
    }, SHOWN_MS);
  };

  /** The messages showing now, oldest first. */
  get showing(): readonly Toast[] {
    return this.list;
  }
}

const toasts = new Toasts();
export const { notify } = toasts;

export function ToastHost() {
  useSignal(toasts.changed);
  return (
    <div className="toasts">
      {toasts.showing.map((t) => (
        <div key={t.n} className="toast" data-hit="">
          {t.text}
        </div>
      ))}
    </div>
  );
}
