// The gossip box's Options: the lines a player can click, what each does, and where it leads.
// An option's script opens under the box.

import { ReactNode, useState } from "react";
import { int, RecordData, Row, rows, rowsMut, setInt, setText, text } from "../../data/record";
import { ConditionBox, conditionFrom } from "../../editor/condition";
import { Help } from "../../kit/basics";
import { Choice, IdBox, Option, TextBox } from "../../kit/boxes";
import { Col, ListBox } from "../../kit/listbox";
import { Host, useListLookup } from "../attached";
import { TARGETS } from "../../data/targets";
import { BROADCAST, btRow, copyBroadcast } from "../broadcast";
import { ScriptBox, ScriptLink, useScriptsRead } from "../scripts";
import { addOption, dropIfUnused, Edit, elsewhere, GossipInfo, OPTION_LOCALES, OPTIONS, reserve, SCRIPTS } from "./shared";

const OPTION_COLUMNS: Col[] = [
  { heading: "Icon", help: "The small picture before the line (a speech bubble, a bag, a book …)." },
  { heading: "Text", help: 'The line the player clicks. "text N" under it: its words are broadcast text N, edited in place.', fill: true, least: 180 },
  {
    heading: "Does",
    help: 'What clicking it does: talk (then opens another menu, closes the window, or stays), or one of the services (vendor, trainer, flight master …). Picking one sets the service it needs and its usual icon. ⏵ opens the menu it leads to, here. "marks map point": puts a flag on the player\'s map (points_of_interest); "and does": its script (gossip_scripts), steps the server runs when it\'s clicked; ⏵ opens them under the options, + Script makes one.',
  },
  {
    heading: "Shown only if",
    help: '"it\'s a …": the creature needs that service (Interactions › NPC flags) for the line to show. Condition: a condition that must hold too (✏ opens it in the Conditions editor); 0 = none.',
    fill: true,
    least: 170,
  },
];

const THEN: Option[] = [
  { value: 0, label: "then opens menu" },
  { value: 1, label: "then closes the window" },
  { value: 2, label: "then stays on this menu" },
];

export function Options(p: { h: Host; d: RecordData; id: number; info: GossipInfo; edit: Edit; open(m: number): void }) {
  const { h, d, info, edit } = p;
  const list = rows(d, OPTIONS);
  // The option whose script is open under the box (by its id).
  const [open, setOpen] = useState<number | null>(null);
  useScriptsRead(h.c, SCRIPTS, list.map((r) => int(r, "action_script_id")));
  const setOpt = (i: number, fn: (r: Row) => void) =>
    edit((x) => {
      const r = rowsMut(x, OPTIONS)[i];
      if (r) fn(r);
    });
  const menus = useListLookup("gossip", TARGETS.gossipMenu, (m) => `Menu ${m.id}`);
  const icons: Option[] = info.icons.map(([value, label]) => ({ value, label }));
  const cells = list.map((r, i): ReactNode[] => {
    const b = Math.max(0, int(r, "option_broadcast_text"));
    const kind = int(r, "option_id");
    const known = info.actions.some((x) => x[0] === kind);
    const actions: Option[] = [
      ...info.actions.map(([value, label]) => ({ value, label })),
      ...(known ? [] : [{ value: kind, label: `type ${kind}` }]),
    ];
    const menu = int(r, "action_menu_id");
    const then = menu > 0 ? 0 : menu < 0 ? 1 : 2;
    const flag = int(r, "npc_option_npcflag");
    const needs = info.npc_flags.filter(([bit]) => (flag & bit) !== 0).map(([, n]) => n);
    const poi = int(r, "action_poi_id");
    const bt = b !== 0 ? btRow(d, b) : undefined;
    const n = b !== 0 ? elsewhere(d, info, b) : 0;
    return [
      <Choice key="i" value={int(r, "option_icon")} options={icons} onChange={(v) => void setOpt(i, (x) => setInt(x, "option_icon", v))} />,
      <span className="col" key="t" style={{ alignItems: "stretch", flex: 1, minWidth: 0 }}>
        {b === 0 ? (
          <TextBox value={text(r, "option_text")} onChange={(v) => void setOpt(i, (x) => setText(x, "option_text", v))} />
        ) : bt ? (
          <>
            <TextBox
              value={text(bt, "male_text")}
              onChange={(v) =>
                void edit((x) => {
                  const y = rowsMut(x, BROADCAST).find((z) => int(z, "entry") === b);
                  if (!y) return;
                  const follows = text(y, "female_text") === text(y, "male_text");
                  setText(y, "male_text", v);
                  if (follows) setText(y, "female_text", v);
                })
              }
            />
            <span className="row wrap">
              <span className="weak">{`text ${b}`}</span>
              {n > 0 && (
                <>
                  <span className="amber">{`used in ${n} other place${n === 1 ? "" : "s"}`}</span>
                  <Help text="These words are also used elsewhere: an edit changes them there too. Make its own copy gives this option the same words under a new id." />
                  <button
                    className="small"
                    title="The same words under a new id, used only here"
                    onClick={() => {
                      const ids = reserve(h, info, 0, 1);
                      void edit((x) => {
                        copyBroadcast(x, b, ids.broadcast);
                        setInt(rowsMut(x, OPTIONS)[i], "option_broadcast_text", ids.broadcast);
                      });
                    }}
                  >
                    Make its own copy
                  </button>
                </>
              )}
            </span>
          </>
        ) : (
          <span className="red">{`text ${b} is missing`}</span>
        )}
      </span>,
      <span className="col" key="d">
        <Choice
          value={kind}
          options={actions}
          onChange={(v) => {
            const a = info.actions.find((x) => x[0] === v);
            if (!a || v === kind) return;
            void setOpt(i, (x) => {
              setInt(x, "option_id", a[0]);
              setInt(x, "npc_option_npcflag", a[2]);
              setInt(x, "option_icon", a[3]);
              if (a[0] !== 1 && int(x, "action_menu_id") < 0) setInt(x, "action_menu_id", 0);
            });
          }}
        />
        {kind === 1 && <Choice value={then} options={THEN} onChange={(v) => v !== then && void setOpt(i, (x) => setInt(x, "action_menu_id", [1, -1, 0][v]))} />}
        {kind === 1 && menu > 0 && (
          <span className="row">
            <IdBox value={menu} lookup={menus} min={1} max={8_388_607} onChange={(v) => void setOpt(i, (x) => setInt(x, "action_menu_id", v))} />
            <button className="small" title={`Open menu ${menu} here (⏴ Back returns)`} onClick={() => p.open(menu)}>
              ⏵
            </button>
          </span>
        )}
        {poi !== 0 && <span className="weak">{`marks map point ${poi} ${info.poi[poi] ?? ""}`}</span>}
        <span className="row nowrap">
          <span className="weak">and does</span>
          <ScriptLink c={h.c} table={SCRIPTS} id={int(r, "action_script_id")} on={open === int(r, "id")} onToggle={() => setOpen(open === int(r, "id") ? null : int(r, "id"))} />
        </span>
      </span>,
      <span className="col" key="s" style={{ alignItems: "stretch", flex: 1, minWidth: 0 }}>
        {needs.length > 0 && <span className="weak">{`it's a ${needs.join(" or ")}`}</span>}
        <span className="weak">condition</span>
        <ConditionBox value={int(r, "condition_id")} from={conditionFrom(OPTIONS, r, "condition_id", `${h.name}'s gossip option ${i + 1}`)} onChange={(v) => void setOpt(i, (x) => setInt(x, "condition_id", v))} />
      </span>,
    ];
  });
  const openAt = list.findIndex((r) => int(r, "id") === open);
  const openBox = openAt >= 0 && (
    <div className="indent">
      <ScriptBox
        c={h.c}
        me={{ kind: "menu", id: p.id }}
        name={`menu ${p.id}`}
        table={SCRIPTS}
        slot={`gossip:${p.id}:option:${open}`}
        current={int(list[openAt], "action_script_id")}
        setColumn={(x) => setOpt(openAt, (y) => setInt(y, "action_script_id", x))}
        title={`When option ${openAt + 1} is clicked`}
        notes={
          <button className="icon" title="Close its steps" onClick={() => setOpen(null)}>
            ✖
          </button>
        }
      />
    </div>
  );
  return (
    <>
      <ListBox
        title="Options"
        help="The lines a player can click, in this order. Each shows only when it has the service it needs (and its condition holds). + adds one that closes the window; - removes the picked one."
        columns={OPTION_COLUMNS}
        rows={cells}
        empty="No options: only the greeting shows"
        addHover="Add a line that closes the window"
        onAdd={() => void edit((x) => addOption(x, p.id, ""))}
        onRemove={(is) =>
          void edit((x) => {
            for (const i of is) {
              const [r] = rowsMut(x, OPTIONS).splice(i, 1);
              if (!r) continue;
              const oid = int(r, "id");
              const l = rowsMut(x, OPTION_LOCALES);
              l.splice(0, l.length, ...l.filter((y) => int(y, "id") !== oid));
              dropIfUnused(x, info, int(r, "option_broadcast_text"));
              dropIfUnused(x, info, int(r, "box_broadcast_text"));
            }
          })
        }
      />
      {openBox}
    </>
  );
}
