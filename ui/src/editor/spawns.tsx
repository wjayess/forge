// Going to a record's spawns in the world: 🎯 (close the editor, fly to the nearest spawn and
// select it) with how many there are on hover, and ✚ Place one. Both leave through the
// editor's unsaved-changes question (`leaveTo`). forge's side: src/web/spawns.rs.
//
//   <GoTo kind="creature" entry={6} leaveTo={c.leaveTo} />            a small 🎯 after an id
//   <GoTo kind="creature" entry={6} leaveTo={c.leaveTo} counted />    "🎯 3 spawns" (the header)

import { useEffect, useState } from "react";
import { call, NEEDS_SANDBOX, useTopic, type AppState } from "../bridge";
import { notify } from "../kit/toasts";

export type SpawnKind = "creature" | "gameobject";

/** How many spawns `entry` has (null until known), counted again after the history moves. */
function useSpawnCount(kind: SpawnKind, entry: number): number | null {
  const app = useTopic<AppState>("app");
  const [count, setCount] = useState<{ k: string; n: number } | null>(null);
  const k = `${kind}/${entry}@${app?.history ?? 0}`;
  useEffect(() => {
    if (entry <= 0) return;
    let live = true;
    call<number>("spawn.count", { kind, entry }).then(
      (n) => live && setCount({ k, n }),
      () => {},
    );
    return () => {
      live = false;
    };
  }, [k]); // eslint-disable-line react-hooks/exhaustive-deps
  return count?.k === k ? count.n : null;
}

/** 🎯: close the editor and fly to the nearest spawn of `entry`. Nothing for id 0. */
export function GoTo(p: { kind: SpawnKind; entry: number; leaveTo(then: () => void): void; counted?: boolean }) {
  const n = useSpawnCount(p.kind, p.entry);
  if (p.entry <= 0) return null;
  const hover = n === 0 ? "No spawns" : n === 1 ? "Go to its spawn" : n === null ? "Go to its nearest spawn" : `Go to the nearest of its ${n} spawns`;
  const label = !p.counted ? "🎯" : n === null ? "🎯 Spawns" : n === 1 ? "🎯 1 spawn" : `🎯 ${n} spawns`;
  return (
    <button
      className={p.counted ? "small" : "icon"}
      disabled={n === 0}
      title={hover}
      onClick={() =>
        p.leaveTo(() =>
          void call("spawn.goto", { kind: p.kind, entry: p.entry }).catch((e: Error) => notify(`Can't go to ${p.kind} ${p.entry}: ${e.message}.`)),
        )
      }
    >
      {label}
    </button>
  );
}

/** 🎯 N spawns │ ✚ Place one (close, place one as N does), under a header. */
export function SpawnButtons(p: { kind: SpawnKind; entry: number; sandbox: boolean; leaveTo(then: () => void): void }) {
  return (
    <>
      <GoTo kind={p.kind} entry={p.entry} leaveTo={p.leaveTo} counted />
      <button
        className="small"
        disabled={!p.sandbox}
        title={p.sandbox ? "Close the editor and place one in the world (as N does)" : NEEDS_SANDBOX}
        onClick={() => p.leaveTo(() => void call("spawn.place", { kind: p.kind, entry: p.entry }).catch((e: Error) => notify(e.message)))}
      >
        ✚ Place one
      </button>
    </>
  );
}
