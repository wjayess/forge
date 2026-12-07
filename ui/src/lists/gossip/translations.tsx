// The gossip box's Translations: the menu's words in another language.

import { useState } from "react";
import { int, newRow, RecordData, Row, rows, rowsMut, setText, text } from "../../data/record";
import { LANGS } from "../../data/locales";
import { Help } from "../../kit/basics";
import { TextArea } from "../../kit/boxes";
import { BROADCAST_LOCALES, btRow } from "../broadcast";
import { broadcastIds, Edit, OPTION_LOCALES, OPTIONS } from "./shared";

/** Every English text (greetings, options) with a box for its words in the picked language;
 *  a locales row is made once something is typed. */
export function Translations(p: { d: RecordData; edit: Edit }) {
  const { d, edit } = p;
  const [open, setOpen] = useState(false);
  const [lang, setLang] = useState(1);
  const one = (table: string, keyCols: Record<string, number>, column: string, english: string, k: string) => {
    if (!d.defaults[table]) return null;
    const matches = (r: Row) => Object.entries(keyCols).every(([c, v]) => int(r, c) === v);
    const have = rows(d, table).find(matches);
    return (
      <div key={k} className="col" style={{ alignItems: "stretch" }}>
        <span className="weak">{english || "(no English words yet)"}</span>
        <TextArea
          value={have ? text(have, column) : ""}
          rows={1}
          onChange={(v) =>
            void edit((x) => {
              const list = rowsMut(x, table);
              let r = list.find(matches);
              if (!r) {
                const fresh = newRow(x, table, keyCols);
                if (!fresh) return;
                list.push(fresh);
                r = fresh;
              }
              setText(r, column, v);
            })
          }
        />
      </div>
    );
  };
  const plain = rows(d, OPTIONS).filter((r) => int(r, "option_broadcast_text") === 0);
  return (
    <>
      <span className="row">
        <button className="other" onClick={() => setOpen((o) => !o)}>
          {open ? "⏷" : "⏵"} Translations
        </button>
        <Help text="Each English text (greetings and options) with a box for its words in the picked language; empty = players of it see the English." />
      </span>
      {open && (
        <>
          <div className="row wrap">
            {LANGS.map(([n, name]) => (
              <button key={n} className={"tab" + (n === lang ? " on" : "")} onClick={() => setLang(n)}>
                {name}
              </button>
            ))}
          </div>
          {broadcastIds(d).map((b) => one(BROADCAST_LOCALES, { entry: b }, `male_text_loc${lang}`, text(btRow(d, b) ?? {}, "male_text"), `b${b}`))}
          {plain.map((r) => one(OPTION_LOCALES, { menu_id: int(r, "menu_id"), id: int(r, "id") }, `option_text_loc${lang}`, text(r, "option_text"), `o${int(r, "id")}`))}
        </>
      )}
    </>
  );
}
