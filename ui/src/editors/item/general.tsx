// The item editor's General tab: its own pieces (the equipment sound's ▶, and the Who can
// use it box).

import { useEffect, useState } from "react";
import { call } from "../../bridge";
import { int, Row, setInt } from "../../data/record";
import { Need, WhoBox } from "../../editor/who";
import { Choice, IdBox, Lookup, NumberBox, options } from "../../kit/boxes";
import { C, Names, setRow, State, T } from "./shared";

/** ▶ beside Equipment sound: the sound its material makes equipped. */
export function SoundButton({ r }: { r: Row }) {
  const args = { class: int(r, "class"), subclass: int(r, "subclass"), material: int(r, "material") };
  const worn = int(r, "inventory_type") !== 0;
  const [heard, setHeard] = useState<{ when: string | null; read?: boolean } | null>(null);
  const k = JSON.stringify(args);
  useEffect(() => {
    let live = true;
    void call<{ when: string | null; read?: boolean }>("sound.item", { ...args, play: false }).then((h) => live && setHeard(h), () => {});
    return () => {
      live = false;
    };
  }, [k]); // eslint-disable-line react-hooks/exhaustive-deps
  const why = !worn
    ? "It isn't equipped, so it makes no equipment sound"
    : heard && heard.when === null && heard.read === false
      ? "The client's sound tables aren't read yet"
      : "This material makes no sound on this kind of item";
  const ok = worn && !!heard?.when;
  return (
    <button disabled={!ok} title={ok ? `Play the sound it makes ${heard!.when}` : why} onClick={() => void call("sound.item", { ...args, play: true })}>
      ▶
    </button>
  );
}

/** "Who can use it" (editor/who.tsx): classes, races, then each other limit that's set. */
export function WhoCanUse({ c, n, st }: { c: C; n: Names; st: State }) {
  const ref = c.rowOf(T);
  if (!ref) return null;
  const rc = { ...c, table: T, row: ref.row, setRow: (fn: (r: Row) => void) => setRow(c, fn) };
  const r = ref.row;
  const t = n.t;
  const range = (col: string) => c.loaded.record.limits[`${T}.${col}`] ?? [0, Number.MAX_SAFE_INTEGER];
  const num = (col: string) => <NumberBox value={int(r, col)} min={range(col)[0]} max={range(col)[1]} onChange={(v) => setRow(c, (x) => setInt(x, col, v))} />;
  const id = (col: string, lookup: Lookup) => <IdBox value={int(r, col)} lookup={lookup} onChange={(v) => setRow(c, (x) => setInt(x, col, v))} />;
  const needs: Need[] = [
    { k: "skill", label: "Skill", cols: ["required_skill", "required_skill_rank"], help: "A profession or weapon skill the player needs, and the rank in it (Engineering 200, say).", cell: () => <>{id("required_skill", st.dbc.skills)} at {num("required_skill_rank")}</> },
    { k: "spell", label: "Knows spell", cols: ["required_spell"], help: "A spell the player must know (a profession specialisation such as Gnomish Engineer, say).", cell: () => id("required_spell", st.dbc.spells) },
    {
      k: "rep",
      label: "Reputation",
      cols: ["required_reputation_faction", "required_reputation_rank"],
      help: "A faction and the standing a player needs with it (Honored with the Argent Dawn, say).",
      cell: () => (
        <>
          {id("required_reputation_faction", st.dbc.factions)} at least
          <Choice value={int(r, "required_reputation_rank")} options={options(t.rep_ranks)} onChange={(o) => setRow(c, (x) => setInt(x, "required_reputation_rank", o))} />
        </>
      ),
    },
    {
      k: "honor",
      label: "PvP rank",
      cols: ["required_honor_rank"],
      help: "The PvP rank a player needs (Knight-Lieutenant, say): the old honor system's rewards.",
      cell: () => <Choice value={int(r, "required_honor_rank")} options={options(t.honor_ranks)} onChange={(o) => setRow(c, (x) => setInt(x, "required_honor_rank", o))} />,
      start: (x) => int(x, "required_honor_rank") === 0 && setInt(x, "required_honor_rank", 5),
    },
    { k: "zone", label: "Only in zone", cols: ["area_bound"], help: "It can only be used in this zone (quest items for one place).", cell: () => id("area_bound", st.dbc.zones) },
    { k: "map", label: "Only on map", cols: ["map_bound"], help: "It can only be used on this map (an instance's id, say).", cell: () => num("map_bound") },
  ];
  return (
    <WhoBox
      c={rc}
      title="Who can use it"
      help="What a player needs to use (or equip) it. Each row is one limit. A kind with no row isn't limited: no Class rows = every class can use it, no Race rows = every race, no Skill row = no skill needed, and so on. Players who don't qualify see it in red. + adds a limit; - removes the picked one."
      empty="Everyone can use it"
      verb="use it"
      classCol="allowable_class"
      raceCol="allowable_race"
      none={-1}
      columns={[
        { heading: "Limit", help: "The kind of limit: class and race rows each allow one more class or race." },
        { heading: "Needs", help: "What the player needs.", fill: true },
      ]}
      needs={needs}
    />
  );
}


/** Its name and description in the other clients' languages (a locales_item row is made once
 *  something is typed). */
