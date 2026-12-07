// World › Add spawn… (N): pick a creature or gameobject, then place it in the world. Picking
// one closes the window (it sits over the middle of the view) and starts placing; N opens it
// again. The last few picked are kept for this session.

import { useMemo, useState } from "react";
import { AppState, call, NEEDS_DATABASE, useTopic } from "../bridge";
import { Cut } from "../kit/basics";
import { ListItem, RecordList } from "../kit/recordlist";
import { notify } from "../kit/toasts";
import { defineWindow, Window } from "../kit/windows";

/** kind (0 creature, 1 gameobject), entry, name, subname, level min, level max, a
 *  gameobject's type ("Chest"). */
type Template = [number, number, string, string, number, number, string];
const KINDS = ["creature", "gameobject"] as const;
const RECENT = 8;
/** Picked lately, newest first: [kind, entry]. */
let recent: [number, number][] = [];

function item([kind, entry, name, sub, lo, hi, type]: Template): ListItem {
  const what = kind === 0 ? `Level ${lo === hi ? lo : `${lo}–${hi}`}` : type;
  return { id: entry, text: `${name}${sub ? ` <${sub}>` : ""}  ·  ${what}`, lc: `${name} ${sub}`.toLowerCase() };
}

function AddSpawnWindow({ close }: { close: () => void }) {
  const all = useTopic<Template[]>("spawn.templates");
  const app = useTopic<AppState>("app");
  const [tab, setTab] = useState(0);
  const items = useMemo(() => (all ?? []).filter((t) => t[0] === tab).map(item), [all, tab]);
  const lately = useMemo(
    () => recent.filter(([k]) => k === tab).flatMap(([, e]) => (all ?? []).filter((t) => t[0] === tab && t[1] === e).map(item)),
    [all, tab],
  );
  const pick = (entry: number) => {
    recent = [[tab, entry] as [number, number], ...recent.filter(([k, e]) => k !== tab || e !== entry)].slice(0, RECENT);
    close();
    void call("spawn.place", { kind: KINDS[tab], entry }).catch((e) => notify((e as Error).message));
  };
  return (
    <Window title="Add spawn" width={480} height={560} onClose={close}>
      <div className="row">
        {["Creatures", "Gameobjects"].map((name, i) => (
          <button key={name} className={"tab" + (tab === i ? " on" : "")} onClick={() => setTab(i)}>
            {name}
          </button>
        ))}
      </div>
      {app && !app.connected && <span className="amber">{NEEDS_DATABASE}</span>}
      <RecordList
        key={tab}
        items={items}
        selected={null}
        onPick={pick}
        noun={KINDS[tab]}
        plural={`${KINDS[tab]}s`}
        loading={!all}
        first={
          lately.length > 0 && (
            <div className="shell-rows">
              <span className="weak small">Recent</span>
              {lately.map((it) => (
                <div key={it.id} className="rec recent" onClick={() => pick(it.id)}>
                  <span className="rec-id">{it.id}</span>
                  <Cut>{it.text}</Cut>
                </div>
              ))}
            </div>
          )
        }
      />
      <span className="weak small">Pick one, then click in the world to place it (Shift+click places several, Esc stops).</span>
    </Window>
  );
}

defineWindow("add-spawn", AddSpawnWindow);
