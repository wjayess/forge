// World › Find spawn… (Ctrl/⌘+F): every map's spawns by name, entry or guid; this map's first,
// nearest first, then the other maps by name. A pick closes the window, flies to it (another
// map behind the loading screen) and selects it.

import { useEffect, useState } from "react";
import { call } from "../bridge";
import { Cut } from "../kit/basics";
import { SearchBox } from "../kit/boxes";
import { notify } from "../kit/toasts";
import { defineWindow, Window } from "../kit/windows";

/** A hit: "NPC" or "GO", name, entry, guid, map name, yards away (null on another map), map, x, y,
 *  z, zone ("" when unknown). */
type Hit = [string, string, number, number, string, number | null, number, number, number, number, string];

/** "Kalimdor · Winterspring", and how far when it is on this map. */
function where(h: Hit): string {
  const place = h[10] && h[10] !== h[4] ? `${h[4]} · ${h[10]}` : h[4];
  return h[5] === null ? place : `${place} · ${h[5]} yd`;
}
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
  const pick = ([kind, , entry, guid, , , map, x, y, z]: Hit) =>
    call("find.pick", { kind, entry, guid, map, x, y, z }).then(close, (e) => {
      notify((e as Error).message);
      setFound(null);
    });
  const shown = found && asked ? found.v : null;
  return (
    <Window title="Find spawn" width={480} height={520} onClose={close}>
      <SearchBox autoFocus value={q} onChange={setQ} />
      <span className="weak">
        {!asked
          ? "Searches every map's spawns by name, entry or guid."
          : !shown
            ? "Searching…"
            : shown.count > shown.hits.length
              ? `${shown.count.toLocaleString()} matches, the first ${shown.hits.length}`
              : shown.count === 1
                ? "1 match"
                : `${shown.count} matches`}
      </span>
      <div className="scroll" data-keylist="">
        {shown?.hits.map((h) => (
          <div key={`${h[0]}${h[3]}`} className="menu-item" onClick={() => void pick(h)}>
            <Cut>{`${h[0]} ${h[1]} · ${h[2]} · ${where(h)}`}</Cut>
          </div>
        ))}
      </div>
    </Window>
  );
}

defineWindow("find", FindWindow);
