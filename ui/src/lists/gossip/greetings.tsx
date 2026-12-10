// The gossip box's Greetings: a framed box per text the menu can say (its condition, its
// script, its variants with their chances and words: the inline text editor, lists/text/). A
// greeting's script opens in its frame.

import { useState } from "react";
import { float, int, RecordData, Row, rows, rowsMut, setFloat, setInt } from "../../data/record";
import { ConditionBox, conditionFrom } from "../../editor/condition";
import { Copy, Help } from "../../kit/basics";
import { NumberBox } from "../../kit/boxes";
import { Host } from "../attached";
import { newBroadcast, TextEditor } from "../text";
import { ScriptBox, ScriptLink, useScriptsRead } from "../scripts";
import { addGreeting, dropIfUnused, Edit, elsewhere, GossipInfo, MENU, NPC_TEXT, reserve, SCRIPTS, textRow, VARIANTS } from "./shared";

export function Greetings(p: { h: Host; d: RecordData; id: number; info: GossipInfo; edit: Edit }) {
  const { h, d, info, edit } = p;
  const menus = rows(d, MENU);
  // The greeting whose script is open in its frame (by its place).
  const [open, setOpen] = useState<number | null>(null);
  useScriptsRead(h.c, SCRIPTS, menus.map((m) => int(m, "script_id")));
  return (
    <>
      <span className="row">
        <span className="strong">Greeting</span>
        <Help text="What it says first when a player talks to it. With several greeting texts, the one whose condition holds is shown (the highest condition id wins), else the default one (condition 0). A greeting with several variants shows one of them, picked by their chances." />
      </span>
      {menus.map((m, i) => {
        const t = Math.max(0, int(m, "text_id"));
        const cond = int(m, "condition_id");
        const others = info.text_others[t] ?? [];
        return (
          <div key={`${i}/${t}`} className="greeting">
            <span className="row wrap">
              <span className="strong">{`Greeting ${t}`}</span>
              <Copy text={String(t)} />
              <span>{cond === 0 ? "· shown by default; condition" : "· shown when condition"}</span>
              <ConditionBox value={cond} from={conditionFrom(MENU, m, "condition_id", `${h.name}'s greeting ${t}`)} onChange={(v) => void edit((x) => setInt(rowsMut(x, MENU)[i], "condition_id", v))} />
              <Help text={'Condition: a condition that must hold for this greeting to show (✏ opens it in the Conditions editor); 0 = the default one. "and does": its script (gossip_scripts), steps the server runs when it shows; ⏵ opens them here, + Script makes one.'} />
              <span className="weak">· and does</span>
              <ScriptLink c={h.c} table={SCRIPTS} id={int(m, "script_id")} on={open === i} onToggle={() => setOpen(open === i ? null : i)} />
              <button
                className="icon"
                title="Remove this greeting"
                onClick={() =>
                  void edit((x) => {
                    const list = rowsMut(x, MENU);
                    list.splice(i, 1);
                    const stillShown = others.length > 0 || list.some((r) => int(r, "text_id") === t);
                    if (stillShown) return;
                    const texts = rowsMut(x, NPC_TEXT);
                    const k = texts.findIndex((r) => int(r, "ID") === t);
                    if (k < 0) return;
                    const [nt] = texts.splice(k, 1);
                    for (let s = 0; s < VARIANTS; s++) dropIfUnused(x, info, int(nt, `BroadcastTextID${s}`));
                  })
                }
              >
                🗑
              </button>
            </span>
            {others.length > 0 && (
              <span className="row wrap">
                <span className="amber">{`also shown by menu ${others.slice(0, 8).join(", ")}`}</span>
                <Help text="Other menus show this greeting too: an edit to its words changes them there as well. Make its own copy gives this menu the same greeting under a new id." />
                <button
                  className="small"
                  title="This greeting under a new id, shown only here"
                  onClick={() => {
                    const ids = reserve(h, info, 1, 0);
                    void edit((x) => {
                      const nt = textRow(x, t);
                      if (!nt) return;
                      const c = structuredClone(nt);
                      setInt(c, "ID", ids.text);
                      rowsMut(x, NPC_TEXT).push(c);
                      setInt(rowsMut(x, MENU)[i], "text_id", ids.text);
                    });
                  }}
                >
                  Make its own copy
                </button>
              </span>
            )}
            <Variants h={h} d={d} t={t} info={info} edit={edit} />
            {open === i && (
              <ScriptBox
                c={h.c}
                me={{ kind: "menu", id: p.id }}
                name={`menu ${p.id}`}
                table={SCRIPTS}
                slot={`gossip:${p.id}:greeting:${t}`}
                current={int(m, "script_id")}
                setColumn={(x) => edit((y) => setInt(rowsMut(y, MENU)[i], "script_id", x))}
                title={`When greeting ${t} shows`}
                notes={
                  <button className="icon" title="Close its steps" onClick={() => setOpen(null)}>
                    ✖
                  </button>
                }
              />
            )}
          </div>
        );
      })}
      <span className="row">
        <button
          className="small"
          title="Another text, shown when its condition holds (set it after adding)"
          onClick={() => {
            const ids = reserve(h, info, 1, 1);
            void edit((x) => addGreeting(x, p.id, ids.text, ids.broadcast, ""));
          }}
        >
          + Add greeting text
        </button>
      </span>
    </>
  );
}

/** A greeting's variants (up to 8; the game picks one by chance). */
function Variants(p: { h: Host; d: RecordData; t: number; info: GossipInfo; edit: Edit }) {
  const { h, d, t, info, edit } = p;
  const nt = textRow(d, t);
  if (!nt) return <span className="red">{`Greeting ${t} is missing from npc_text`}</span>;
  const withText = (fn: (r: Row) => void) =>
    edit((x) => {
      const r = rowsMut(x, NPC_TEXT).find((y) => int(y, "ID") === t);
      if (r) fn(r);
    });
  const slots = [...Array(VARIANTS).keys()].filter((s) => int(nt, `BroadcastTextID${s}`) !== 0);
  const many = slots.length > 1;
  const free = [...Array(VARIANTS).keys()].find((s) => int(nt, `BroadcastTextID${s}`) === 0);
  return (
    <>
      {slots.map((s, n) => {
        const b = Math.max(0, int(nt, `BroadcastTextID${s}`));
        const words = (
          <TextEditor
            c={h.c}
            id={b}
            local={{ d, edit, others: elsewhere(d, info, b), newId: () => reserve(h, info, 0, 1).broadcast }}
            onPick={(to) =>
              void edit((x) => {
                const r = rowsMut(x, NPC_TEXT).find((y) => int(y, "ID") === t);
                if (!r) return;
                setInt(r, `BroadcastTextID${s}`, to);
                dropIfUnused(x, info, b);
              })
            }
          />
        );
        if (!many) return <div key={s}>{words}</div>;
        return (
          <div key={s} className={n > 0 ? "variant" : "col"}>
            <span className="row">
              <span className="strong">{`Variant ${n + 1}`}</span>
              <span>chance</span>
              <Help text="How likely this variant is to be the one shown, against the others' chances." />
              <NumberBox
                decimal
                value={float(nt, `Probability${s}`)}
                min={0}
                max={100}
                onChange={(v) => void withText((r) => setFloat(r, `Probability${s}`, v))}
              />
              <button
                className="icon"
                title="Remove this variant"
                onClick={() =>
                  void edit((x) => {
                    const r = rowsMut(x, NPC_TEXT).find((y) => int(y, "ID") === t);
                    if (!r) return;
                    setInt(r, `BroadcastTextID${s}`, 0);
                    setFloat(r, `Probability${s}`, 0);
                    dropIfUnused(x, info, b);
                  })
                }
              >
                🗑
              </button>
            </span>
            {words}
          </div>
        );
      })}
      {free !== undefined && (
        <span className="row">
          <button
            className="small"
            title="Other words for the same greeting; the game picks one by chance"
            onClick={() => {
              const ids = reserve(h, info, 0, 1);
              void edit((x) => {
                const r = rowsMut(x, NPC_TEXT).find((y) => int(y, "ID") === t);
                if (!r || !newBroadcast(x, ids.broadcast, "")) return;
                setInt(r, `BroadcastTextID${free}`, ids.broadcast);
                setFloat(r, `Probability${free}`, 1);
              });
            }}
          >
            + Add variant
          </button>
        </span>
      )}
    </>
  );
}
