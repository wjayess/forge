// The creature editor's Drops tab: its own pieces (the three kinds of loot it has, and the
// Reputation on kill box).

import { int, newRow, Row, rows, rowsMut, setInt } from "../../data/record";
import { Check, Choice, IdBox, NumberBox, options } from "../../kit/boxes";
import { Col, ListBox } from "../../kit/listbox";
import { C, REP, STANDINGS, State } from "./shared";

export const DROPS: [string, string, string, string][] = [
  ["loot", "loot_id", "Kill loot", "What its corpse drops (creature_loot_template). Custom = its own table; Shared… = a table other creatures use too (a change asks whether it's for all of them)."],
  ["pickpocket", "pickpocket_loot_id", "Pickpocket loot", "What rogues can pick from its pockets (pickpocketing_loot_template). Custom = its own table; Shared… = a table other creatures use too."],
  ["skinning", "skinning_loot_id", "Skinning loot", "What skinning (or mining, herbalism for some creatures) its corpse gives (skinning_loot_template). Custom = its own table; Shared… = a table other creatures use too."],
];

/** Reputation on kill: a box row per faction it gives reputation with (each table row, one
 *  per patch, holds up to two). */
export function Reputation({ c, st }: { c: C; st: State }) {
  if (!c.rec.defaults[REP]) return null;
  const all = rows(c.rec, REP);
  const slots: [number, number][] = all.flatMap((r, i) =>
    [1, 2].filter((n) => n === 1 || int(r, `RewOnKillRepFaction${n}`) !== 0).map((n): [number, number] => [i, n]),
  );
  const patches = all.length > 1 || all.some((r) => int(r, "patch") !== 0);
  const columns: Col[] = [
    { heading: "Faction", help: "The faction whose reputation changes.", fill: true },
    { heading: "Gives", help: "Reputation per kill (negative = lost)." },
    { heading: "Up to", help: "It stops giving reputation once the killer reaches this standing." },
    { heading: "Team", help: "On: the killer's whole group gets it, not just the killer." },
  ];
  if (patches) columns.push({ heading: "From patch", help: "The content patch (0–10) this row starts at; the newest row up to the server's patch is the one used." });
  const set = (i: number, fn: (r: Row) => void) => c.change((d) => fn(rowsMut(d, REP)[i]));
  return (
    <ListBox
      title="Reputation on kill"
      help="Reputation players gain or lose with factions for killing it. At most two factions a row."
      columns={columns}
      rows={slots.map(([i, n]) => {
        const r = all[i];
        const cells = [
          <IdBox key="f" value={int(r, `RewOnKillRepFaction${n}`)} lookup={st.dbc.factions} onChange={(v) => set(i, (x) => setInt(x, `RewOnKillRepFaction${n}`, v))} />,
          <NumberBox key="v" width={70} value={int(r, `RewOnKillRepValue${n}`)} min={-2147483648} max={2147483647} onChange={(v) => set(i, (x) => setInt(x, `RewOnKillRepValue${n}`, v))} />,
          <Choice key="m" value={int(r, `MaxStanding${n}`)} options={options(STANDINGS)} onChange={(v) => set(i, (x) => setInt(x, `MaxStanding${n}`, v))} />,
          <Check key="t" value={int(r, `IsTeamAward${n}`) !== 0} onChange={(on) => set(i, (x) => setInt(x, `IsTeamAward${n}`, on ? 1 : 0))} />,
        ];
        if (patches) cells.push(n === 1 ? <NumberBox key="p" width={50} value={int(r, "patch")} min={0} max={10} onChange={(v) => set(i, (x) => setInt(x, "patch", v))} /> : <span key="p" />);
        return cells;
      })}
      empty="None"
      addHover="Add a faction"
      onAdd={() =>
        c.change((d) => {
          const list = rowsMut(d, REP);
          // A row's free second slot first, else a new row.
          const free = list.find((r) => int(r, "RewOnKillRepFaction1") !== 0 && int(r, "RewOnKillRepFaction2") === 0);
          if (free) setInt(free, "MaxStanding2", 7);
          else {
            const fresh = newRow(d, REP, { creature_id: c.loaded.id, patch: 0 });
            if (!fresh) return;
            setInt(fresh, "MaxStanding1", 7);
            list.push(fresh);
          }
        })
      }
      onRemove={(ks) =>
        c.change((d) => {
          const list = rowsMut(d, REP);
          const cols = ["RewOnKillRepFaction", "RewOnKillRepValue", "MaxStanding", "IsTeamAward"];
          // Highest first, so a row's second faction goes before its first moves up.
          for (const k of ks) {
            const [i, n] = slots[k];
            const r = list[i];
            if (n === 1) {
              // The second faction moves up; with none, the row goes.
              for (const col of cols) {
                setInt(r, `${col}1`, int(r, `${col}2`));
                setInt(r, `${col}2`, 0);
              }
              if (int(r, "RewOnKillRepFaction1") === 0) list.splice(i, 1);
            } else for (const col of cols) setInt(r, `${col}2`, 0);
          }
        })
      }
    />
  );
}
