// The gossip box's Greetings: a framed box per text the menu can say (its condition, its
// script, its variants with their chances and words).

import { useState } from "react";
import { float, int, RecordData, Row, rows, rowsMut, setFloat, setInt, setText, text } from "../../data/record";
import { Copy, Help } from "../../kit/basics";
import { NumberBox, TextArea } from "../../kit/boxes";
import { Host } from "../attached";
import { addGreeting, BROADCAST, btRow, conditionText, copyBroadcast, dropIfUnused, Edit, elsewhere, GossipInfo, MENU, newBroadcast, NPC_TEXT, reserve, scriptText, textRow, VARIANTS } from "./shared";

export function Greetings(p: { h: Host; d: RecordData; id: number; info: GossipInfo; edit: Edit }) {
  const { h, d, info, edit } = p;
  const menus = rows(d, MENU);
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
              <NumberBox value={cond} min={0} max={16_777_215} onChange={(v) => void edit((x) => setInt(rowsMut(x, MENU)[i], "condition_id", v))} />
              <Help text={'Condition: a conditions id that must hold for this greeting to show; 0 = the default one. Conditions are edited elsewhere. "starts script N": a gossip_scripts id run when it shows (steps on hover, read only).'} />
              {conditionText(info, cond)}
              {scriptText(info, int(m, "script_id"), "· starts")}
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
          <Words
            h={h}
            d={d}
            b={b}
            info={info}
            edit={edit}
            onCopy={(to) => void withText((r) => setInt(r, `BroadcastTextID${s}`, to))}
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
                width={60}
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

/** A broadcast text's words: the text (as many lines as it needs), the female players' text
 *  when it differs, and a note when it's used elsewhere ("Make its own copy"). */
function Words(p: { h: Host; d: RecordData; b: number; info: GossipInfo; edit: Edit; onCopy(to: number): void }) {
  const { h, d, b, info, edit } = p;
  const [asked, setAsked] = useState(false);
  const r = btRow(d, b);
  if (!r) return <span className="red">{`Text ${b} is missing from broadcast_text`}</span>;
  const male = text(r, "male_text");
  const female = text(r, "female_text");
  const same = female === "" || female === male;
  const n = elsewhere(d, info, b);
  const withRow = (fn: (x: Row) => void) =>
    edit((x) => {
      const y = rowsMut(x, BROADCAST).find((z) => int(z, "entry") === b);
      if (y) fn(y);
    });
  return (
    <div className="col" style={{ alignItems: "stretch" }}>
      <span className="row wrap">
        <span className="weak">{`text ${b}`}</span>
        <Copy text={String(b)} />
        {n > 0 && (
          <>
            <span className="amber">{n === 1 ? "also used in 1 other place" : `also used in ${n} other places`}</span>
            <Help text="These words are also used elsewhere (other menus, scripts' lines): an edit changes them there too. Make its own copy gives this place the same words under a new id." />
            <button
              className="small"
              title="The same words under a new id, used only here"
              onClick={() => {
                const ids = reserve(h, info, 0, 1);
                void edit((x) => copyBroadcast(x, b, ids.broadcast)).then((done) => done && p.onCopy(ids.broadcast));
              }}
            >
              Make its own copy
            </button>
          </>
        )}
      </span>
      <TextArea
        value={male}
        rows={1}
        onChange={(v) =>
          void withRow((x) => {
            setText(x, "male_text", v);
            // Female text the same as the male (or none): it follows the male text.
            if (same && female !== "") setText(x, "female_text", v);
          })
        }
      />
      {!same || asked ? (
        <>
          <span className="weak">For female players:</span>
          <TextArea value={female} rows={1} onChange={(v) => void withRow((x) => setText(x, "female_text", v))} />
        </>
      ) : (
        <span className="row">
          <button
            className="small"
            title={'Some lines change with the player\'s gender ("sir" / "madam")'}
            onClick={() => void withRow((x) => setText(x, "female_text", male)).then((done) => done && setAsked(true))}
          >
            + Add words for female players
          </button>
        </span>
      )}
    </div>
  );
}
