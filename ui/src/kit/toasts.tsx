// Messages for the user, bottom right, gone after a few seconds: `notify("Display: …")`.

import { useEffect, useState } from "react";

type Toast = { n: number; text: string };
let toasts: Toast[] = [];
let n = 0;
const subs = new Set<() => void>();
const tell = () => subs.forEach((f) => f());

export function notify(text: string) {
  const t = { n: ++n, text };
  toasts = [...toasts, t];
  tell();
  setTimeout(() => {
    toasts = toasts.filter((x) => x !== t);
    tell();
  }, 6000);
}

export function ToastHost() {
  const [, bump] = useState(0);
  useEffect(() => {
    const f = () => bump((x) => x + 1);
    subs.add(f);
    return () => {
      subs.delete(f);
    };
  }, []);
  return (
    <div className="toasts">
      {toasts.map((t) => (
        <div key={t.n} className="toast" data-hit="">
          {t.text}
        </div>
      ))}
    </div>
  );
}
