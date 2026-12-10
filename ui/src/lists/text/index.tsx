// The inline text editor: the one way a broadcast text (the words creatures say and gossip
// shows) is edited, wherever something shows one: a script's Say step's lines, a gossip
// greeting's variants, a gossip option. There is no Texts window; a text is edited here.
//
//   <TextEditor c={c} id={b} onPick={(to) => point the place at text `to`} here={1} />
//   <TextEditor c={c} id={b} onPick={…} local={{ d, edit, others, newId }} />   (a gossip menu)
//
// It shows: the text picked (an id box over every text by its words; "✚ New text…" makes one
// right here), how many other places show it (amber, who on hover; Make its own copy), its
// words and the female players' words, under Other how it is said, its language, sound and
// emotes, and its translations.
//
// Where its rows are: a gossip menu holds its own texts' rows (`local`); any other text is
// kept beside the record (store.ts) and saved in its change (textsAttachment).
//
//   rows.ts   a text's rows wherever they are held, new ids, what the numbers mean
//   store.ts  the texts beside a record, the attachment, every text's words for the picker

import { useState } from "react";
import { useDbcNames } from "../../data/names";
import { LANGS } from "../../data/locales";
import { int, newRow, RecordData, Row, rowsMut, setInt, setText, text } from "../../data/record";
import type { Ctx } from "../../editor/spec";
import { Help } from "../../kit/basics";
import { Choice, IdBox, NumberBox, Option, options, TextArea } from "../../kit/boxes";
import { FieldRow, Other } from "../../kit/layout";
import { ListBox } from "../../kit/listbox";
import { useCommands } from "../scripts/shared";
import { BROADCAST, BROADCAST_LOCALES, btLocales, btRow, copyBroadcast, EMOTES, LANGUAGES, newBroadcast } from "./rows";
import { editText, newText, textsOf, useTextLookup, useTextRead } from "./store";

export { textsAttachment, dropText, newText, readTexts, textsOf, useTextIndex } from "./store";
export type { TextIndex } from "./store";
export * from "./rows";

/** A gossip menu's own texts: its record, how it changes, how many other places show this
 *  text, and a new broadcast id for it. */
export type Local = { d: RecordData; edit(fn: (d: RecordData) => void): Promise<boolean>; others: number; newId(): number };

/** Where a text's rows are, and how they change. */
type Held = { d: RecordData; edit(fn: (d: RecordData) => void): Promise<boolean>; others: number; users: [string, number, string][] | null };

export function TextEditor(p: {
  c: Ctx<any>;
  /** The text shown here (0: none picked). */
  id: number;
  /** Point this place at text `to` (another picked, a new one, its own copy). */
  onPick(to: number): void;
  /** The gossip menu's record, when the text's rows are in it. */
  local?: Local;
  /** How many of the database's places showing it are this one (as saved): 1 or 0. */
  here?: number;
}) {
  const { c, id } = p;
  const inLocal = !!p.local && id > 0 && !!btRow(p.local.d, id);
  useTextRead(c, id, inLocal);
  const lookup = useTextLookup(c, p.local?.d);
  const side = textsOf(c);
  const t = side.texts[id];
  const held: Held | null = inLocal
    ? { d: p.local!.d, edit: p.local!.edit, others: p.local!.others, users: null }
    : t?.edit
      ? { d: t.edit, edit: (fn) => (editText(c, id, fn), Promise.resolve(true)), others: Math.max(0, t.uses - (p.here ?? 0)), users: t.users }
      : null;
  const make = async (copy: boolean) => {
    if (p.local && (!copy || inLocal)) {
      const to = p.local.newId();
      const done = await p.local.edit((x) => (copy ? copyBroadcast(x, id, x, to) : void newBroadcast(x, to, "")));
      if (done) p.onPick(to);
      return;
    }
    p.onPick(await newText(c, "", copy && held ? { d: held.d, b: id } : undefined));
  };
  const picker = <IdBox value={id} lookup={lookup} min={0} max={16777215} makeHere={() => void make(false)} onChange={p.onPick} />;
  if (id === 0) return <div className="text-edit">{picker}</div>;
  if (!held)
    return (
      <div className="text-edit">
        {picker}
        {side.missing.includes(id) ? <span className="red">{`Text ${id} isn't in broadcast_text`}</span> : <span className="weak">Reading…</span>}
      </div>
    );
  return (
    <div className="text-edit">
      <span className="row wrap">
        {picker}
        {held.others > 0 && (
          <>
            <span className="amber" title={held.users ? held.users.map((u) => u[2]).join("\n") : undefined}>
              {held.others === 1 ? "also used in 1 other place" : `also used in ${held.others} other places`}
            </span>
            <Help text="These words are shown from other places too (other gossip menus, scripts' lines): a change here changes them there as well. Hover the note for where. Make its own copy gives this place the same words under a new id." />
            <button className="small" title="The same words under a new id, used only here" onClick={() => void make(true)}>
              Make its own copy
            </button>
          </>
        )}
      </span>
      <Fields held={held} id={id} />
    </div>
  );
}

/** A text's words, then under Other how it is said and its emotes, then its translations. */
function Fields({ held, id }: { held: Held; id: number }) {
  const [female, setFemale] = useState(false);
  const [other, setOther] = useState(false);
  const [langs, setLangs] = useState(false);
  const [lang, setLang] = useState(1);
  const cmds = useCommands();
  const dbc = useDbcNames();
  const r = btRow(held.d, id)!;
  const male = text(r, "male_text");
  const her = text(r, "female_text");
  const same = her === "" || her === male;
  const withRow = (fn: (x: Row) => void) =>
    held.edit((x) => {
      const y = rowsMut(x, BROADCAST).find((z) => int(z, "entry") === id);
      if (y) fn(y);
    });
  const chat: Option[] = options(cmds?.options.chat ?? []);
  const emotes: Option[] = options([[0, "None"], ...dbc.emotes.all]);
  const used = [...Array(EMOTES).keys()].map((k) => k + 1).filter((k) => int(r, `emote_id${k}`) !== 0);
  const set = [
    chat.find((o) => o.value === int(r, "chat_type"))?.label,
    int(r, "language_id") !== 0 ? LANGUAGES.find((o) => o.value === int(r, "language_id"))?.label : null,
    int(r, "sound_id") !== 0 ? "a sound" : null,
    used.length ? (used.length === 1 ? "1 emote" : `${used.length} emotes`) : null,
  ]
    .filter(Boolean)
    .join(", ");
  return (
    <>
      <TextArea
        value={male}
        rows={1}
        onChange={(v) =>
          void withRow((x) => {
            setText(x, "male_text", v);
            // Female words the same as the male (or none): they follow the male words.
            if (same && her !== "") setText(x, "female_text", v);
          })
        }
      />
      {!same || female ? (
        <>
          <span className="weak">For female players:</span>
          <TextArea value={her} rows={1} onChange={(v) => void withRow((x) => setText(x, "female_text", v))} />
        </>
      ) : (
        <span className="row">
          <button className="small" title={'Some lines change with the player\'s gender ("sir" / "madam")'} onClick={() => void withRow((x) => setText(x, "female_text", male)).then((ok) => ok && setFemale(true))}>
            + Add words for female players
          </button>
        </span>
      )}
      <Other open={other} onToggle={() => setOther((o) => !o)} set={set}>
        <FieldRow name="Said as" help="How it shows: said, yelled (heard further), an emote line, a boss emote across the screen, a whisper to the target… A script's Say step can say it another way.">
          <Choice value={int(r, "chat_type")} options={chat} onChange={(v) => void withRow((x) => setInt(x, "chat_type", v))} />
        </FieldRow>
        <FieldRow name="Language" help="The language it's said in. A player who doesn't speak it sees it garbled; Universal is understood by everyone.">
          <Choice value={int(r, "language_id")} options={LANGUAGES} onChange={(v) => void withRow((x) => setInt(x, "language_id", v))} />
        </FieldRow>
        <FieldRow name="Sound" help="A sound played with it (SoundEntries.dbc): a voiced line. None = silent.">
          <IdBox value={int(r, "sound_id")} lookup={dbc.sounds} min={0} max={16777215} onChange={(v) => void withRow((x) => setInt(x, "sound_id", v))} />
        </FieldRow>
        <Emotes r={r} used={used} emotes={emotes} withRow={withRow} />
      </Other>
      <span className="row">
        <button className="other" onClick={() => setLangs((o) => !o)}>
          {langs ? "⏷" : "⏵"} Translations
        </button>
        <Help text="Its words in the other clients' languages: pick a language, then type. Empty = players of it see the English words." />
      </span>
      {langs && <Translations held={held} id={id} lang={lang} setLang={setLang} />}
    </>
  );
}

/** The emotes it plays (up to 3): a gossip greeting plays all, each its After later; a
 *  script's Say step plays only the first, at once. */
function Emotes(p: { r: Row; used: number[]; emotes: Option[]; withRow(fn: (x: Row) => void): Promise<boolean> }) {
  const { r, used } = p;
  const free = [...Array(EMOTES).keys()].map((k) => k + 1).find((k) => !used.includes(k));
  return (
    <ListBox
      title="Emotes"
      help="What the speaker plays with the words. A gossip greeting plays all three, each its After later; a script's Say step plays only the first, at once."
      columns={[
        { heading: "Emote", help: "The emote played.", fill: true },
        { heading: "After (ms)", help: "Milliseconds after the one before (the first: after the words show). Only a gossip greeting waits." },
      ]}
      rows={used.map((k) => [
        <Choice key="e" value={int(r, `emote_id${k}`)} options={p.emotes} onChange={(v) => void p.withRow((x) => setInt(x, `emote_id${k}`, v))} />,
        <NumberBox key="d" value={int(r, `emote_delay${k}`)} min={0} max={16777215} onChange={(v) => void p.withRow((x) => setInt(x, `emote_delay${k}`, v))} />,
      ])}
      empty="None"
      addHover="Add an emote (Talk; pick another)"
      addOff={free === undefined ? "A text plays at most 3 emotes" : undefined}
      onAdd={() => free !== undefined && void p.withRow((x) => setInt(x, `emote_id${free}`, 1))}
      onRemove={(picked) =>
        void p.withRow((x) => {
          // The ones left move up, in order; the slots after them empty.
          const kept = used.filter((_, i) => !picked.includes(i)).map((k) => [int(x, `emote_id${k}`), int(x, `emote_delay${k}`)]);
          for (let k = 1; k <= EMOTES; k++) {
            setInt(x, `emote_id${k}`, kept[k - 1]?.[0] ?? 0);
            setInt(x, `emote_delay${k}`, kept[k - 1]?.[1] ?? 0);
          }
        })
      }
    />
  );
}

/** Its words (and the female players') in the picked language; the translations row is made
 *  once something is typed. */
function Translations(p: { held: Held; id: number; lang: number; setLang(l: number): void }) {
  const { held, id, lang } = p;
  const have = btLocales(held.d, id);
  const put = (col: string, v: string) =>
    held.edit((x) => {
      const list = rowsMut(x, BROADCAST_LOCALES);
      let row = list.find((y) => int(y, "entry") === id);
      if (!row) {
        const fresh = newRow(x, BROADCAST_LOCALES, { entry: id });
        if (!fresh) return;
        list.push(fresh);
        row = fresh;
      }
      setText(row, col, v);
    });
  const english = btRow(held.d, id)!;
  return (
    <>
      <div className="row wrap">
        {LANGS.map(([n, name]) => (
          <button key={n} className={"tab" + (n === lang ? " on" : "")} onClick={() => p.setLang(n)}>
            {name}
          </button>
        ))}
      </div>
      <FieldRow name="Words" help="Its words in the picked language. Empty = the English words (greyed under the box).">
        <TextArea value={have ? text(have, `male_text_loc${lang}`) : ""} rows={1} onChange={(v) => void put(`male_text_loc${lang}`, v)} />
      </FieldRow>
      <span className="weak">{text(english, "male_text") || "(no English words yet)"}</span>
      <FieldRow name="For female players" help="Its words for female players in the picked language. Empty = the words above.">
        <TextArea value={have ? text(have, `female_text_loc${lang}`) : ""} rows={1} onChange={(v) => void put(`female_text_loc${lang}`, v)} />
      </FieldRow>
    </>
  );
}
