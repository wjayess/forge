// A record's texts in the other clients' languages (locales_item, locales_gameobject,
// locales_creature, locales_quest, locales_faction: one row by the record's entry,
// `<column>_loc<N>` per language): pick a language (those the table has), then type. The row
// is made once something is typed.
//
//   before: (c) => <Translations c={c} table="locales_creature" fields={[["name", "Name", "…"]]} />

import { useState } from "react";
import { newRow, rows, rowsMut, setText, text } from "../data/record";
import { LANGS } from "../data/locales";
import { TextArea, TextBox } from "../kit/boxes";
import { FieldRow, Label } from "../kit/layout";
import type { Ctx } from "./spec";

/** `fields`: [column without `_locN`, label, its ?, and `true` for text of several lines]. */
export function Translations(p: { c: Ctx<any>; table: string; fields: [string, string, string, boolean?][] }) {
  const { c, table } = p;
  const [lang, setLang] = useState(1);
  if (!c.rec.defaults[table]) return null;
  const r = rows(c.rec, table)[0] ?? newRow(c.rec, table, { entry: c.loaded.id });
  if (!r) return null;
  const put = (col: string, v: string) =>
    c.change((d) => {
      const list = rowsMut(d, table);
      if (list[0]) setText(list[0], col, v);
      else {
        const fresh = newRow(d, table, { entry: c.loaded.id });
        if (!fresh) return;
        setText(fresh, col, v);
        list.push(fresh);
      }
    });
  // Only the languages the table has columns for (locales_faction stops at 6).
  const langs = LANGS.filter(([n]) => p.fields.some(([col]) => `${col}_loc${n}` in r));
  return (
    <>
      <div className="row wrap">
        {langs.map(([n, name]) => (
          <button key={n} className={"tab" + (n === lang ? " on" : "")} onClick={() => setLang(n)}>
            {name}
          </button>
        ))}
      </div>
      <div className="grid">
        {p.fields
          .filter(([col]) => `${col}_loc${lang}` in r)
          .map(([col, label, help, area]) =>
            area ? (
              <div className="grid-block" key={col}>
                <Label name={label} help={help} />
                <TextArea value={text(r, `${col}_loc${lang}`)} onChange={(v) => put(`${col}_loc${lang}`, v)} />
              </div>
            ) : (
              <FieldRow key={col} name={label} help={help}>
                <TextBox value={text(r, `${col}_loc${lang}`)} onChange={(v) => put(`${col}_loc${lang}`, v)} />
              </FieldRow>
            ),
          )}
      </div>
    </>
  );
}
