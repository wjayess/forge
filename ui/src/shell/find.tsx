// World › Find spawn… (Ctrl/⌘+F): this map's spawns by name, entry or guid, nearest first. A pick
// selects it, flies to it and closes the window.

import { useEffect, useState } from "react";
import { call } from "../bridge";
import { Cut } from "../kit/basics";
import { SearchBox } from "../kit/boxes";
import { notify } from "../kit/toasts";
import { defineWindow, Window } from "../kit/windows";

/** A hit: its place in forge's list, "NPC" or "GO", name, entry, guid, yards away. */
type Hit = [number, string, string, number, number, number];
type Found = { count: number; hits: Hit[] };

function FindWindow({ close }: { close: () => void }) {
  const [q, setQ] = useState("");
  const [found, setFound] = useState<{ q: string; v: Found } | null>(null);
  const asked = q.trim();
  useEffect(() => {
    if (!asked) return setFound(null);
    let live = true;
    const t = setTimeout(() => {
      call<Found>("find.search", { q: asked }).then(
        (v) => live && setFound({ q: asked, v }),
        (e) => live && notify((e as Error).message),
      );
    }, 80);
    return () => {
      live = false;
      clearTimeout(t);
    };
  }, [asked]);
  const pick = ([i, , , , guid]: Hit) =>
    call("find.pick", { i, guid }).then(close, (e) => {
      notify((e as Error).message);
      setFound(null);
    });
  const shown = found && asked ? found.v : null;
  return (
    <Window title="Find spawn" width={480} height={520} onClose={close}>
      <SearchBox autoFocus value={q} onChange={setQ} />
      <span className="weak">
        {!asked
          ? "Searches this map's spawns by name, entry or guid."
          : !shown
            ? "Searching…"
            : shown.count > shown.hits.length
              ? `${shown.count.toLocaleString()} matches, the nearest ${shown.hits.length}`
              : shown.count === 1
                ? "1 match"
                : `${shown.count} matches`}
      </span>
      <div className="scroll">
        {shown?.hits.map((h) => (
          <div key={`${h[1]}${h[4]}`} className="menu-item" onClick={() => void pick(h)}>
            <Cut>{`${h[1]} ${h[2]} · ${h[3]} · ${h[5]} yd`}</Cut>
          </div>
        ))}
      </div>
    </Window>
  );
}

defineWindow("find", FindWindow);
