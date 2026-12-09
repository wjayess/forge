// Readable text edited in place (an item's More › Text, a text object's or a goober's
// Interactions): the pages a letter, book or plaque shows when read, read beside the record and
// saved with it (src/records/pages.rs: `page_text`, each page naming the next, and
// `locales_page_text` for the other languages).
//
//   attachments: [pagesAttachment("item", "page_text")]
//   <PagesBox c={c} me={…} name={…} row={row} column="page_text" setColumn={…} help={…} />
//
// A list box with a row per page, in order (⏶⏷ to move one); its words in the language picked
// in the header (English, or one of the other clients'). Custom │ Shared… and the question
// before changing a text others show are source.tsx's. No pages is no text (the record's column
// 0): + on it starts a new text; removing the last page lets go of it.

import { useMemo, useState } from "react";
import { call } from "../bridge";
import { int, Row } from "../data/record";
import { LANGS } from "../data/locales";
import { TARGETS } from "../data/targets";
import type { Attachment, Ctx } from "../editor/spec";
import { Choice, Lookup, options, TextArea } from "../kit/boxes";
import { ListBox } from "../kit/listbox";
import type { Me } from "./attached";
import { Source, SourceKind, sourceState, useSource, Users } from "./source";

/** One page: its id (0: new), its words, and its words in each other language (`Text_loc1` first). */
type Page = { id: number; text: string; locales: string[] };
type PagesData = { missing: boolean; pages: Page[]; users: Users };
export type PagesSide = Source<PagesData, Page[]>;

const blank = (): Page => ({ id: 0, text: "", locales: LANGS.map(() => "") });
const samePages = (a: Page[], b: Page[]) => JSON.stringify(a) === JSON.stringify(b);

const PAGES: SourceKind<PagesData, Page[]> = {
  side: "pages",
  noun: "text",
  part: ["page", "pages"],
  load: (id) => call<PagesData>("pages.load", { id }),
  editOf: (d) => (d.missing ? null : d.pages),
  users: (d) => d.users,
  count: (pages) => pages.length,
  same: samePages,
};
const state = sourceState(PAGES);

/** The spec's attachment: the text (named by `column` of the record's row) is saved with it.
 *  `column` may follow the record (a gameobject's is in its type's column; null = this record
 *  shows no text). */
export function pagesAttachment<X>(owner: string, column: string | ((c: Ctx<X>) => string | null)): Attachment<X> {
  const colOf = (c: Ctx<X>) => (typeof column === "string" ? column : column(c));
  return {
    key: PAGES.side,
    dirty: (s: PagesSide | undefined, c) => colOf(c) !== null && state.dirty(s),
    blocker: (s: PagesSide | undefined, c) => {
      if (colOf(c) === null || !state.dirty(s) || !s.edit) return null;
      if (s.edit.length === 0) return "Its text needs a page";
      if (state.sharedChanged(s, { kind: owner, id: c.loaded.id }) && s.choice === null) return "Pick whether the text changes for everything showing it";
      return null;
    },
    args: (s: PagesSide | undefined, c) => {
      const cl = colOf(c);
      return cl !== null && state.dirty(s) && s.edit ? { pages: { first: s.isNew ? 0 : s.id, pages: s.edit, copy: state.copy(s), column: cl } } : {};
    },
  };
}

/** The box's ?, wherever it is. */
export const PAGES_HELP =
  "The pages players read, in order (each goes on to the next). Custom = a text only this one shows (no pages = nothing to read); Shared… = a text other items or objects show too (a change asks whether it's for all of them).";

/** Every text, by its first words, read when "Shared…" opens. */
function useTexts() {
  const [texts, setTexts] = useState<[number, string, number][]>([]);
  const lookup = useMemo(() => new Lookup(texts.map(([id, words, n]) => [id, `${words || "(no words)"} · ${n === 1 ? "1 page" : `${n} pages`}`]), TARGETS.page), [texts]);
  const read = () => void call<[number, string, number][]>("pages.index", {}).then(setTexts, () => {});
  return { lookup, read };
}

/** The text's list box. */
export function PagesBox(p: {
  c: Ctx<any>;
  me: Me;
  name: string;
  /** The record's row and the column naming the first page; `setColumn` points it at another. */
  row: Row;
  column: string;
  setColumn(id: number): void;
  help: string;
}) {
  const current = Math.max(0, int(p.row, p.column));
  const src = useSource(PAGES, { c: p.c, me: p.me, name: p.name, current, setColumn: p.setColumn });
  const { edit, none, reading, change } = src;
  const texts = useTexts();
  // 0 = English (the page's own words), else a `Text_loc` number.
  const [lang, setLang] = useState(0);
  const words = (pg: Page) => (lang === 0 ? pg.text : (pg.locales[lang - 1] ?? ""));
  const setWords = (i: number, v: string) =>
    void change((pages) => {
      if (lang === 0) pages[i].text = v;
      else pages[i].locales[lang - 1] = v;
    });
  const move = (from: number, to: number) => void change((pages) => pages.splice(to, 0, ...pages.splice(from, 1)));

  const pages = edit ?? [];
  const rows = pages.map((pg, i) => [
    <TextArea key="t" rows={3} value={words(pg)} placeholder={lang === 0 ? undefined : pg.text} onChange={(v) => setWords(i, v)} />,
    <span className="row nowrap" key="order">
      <button className="icon" disabled={i === 0} title="Move up (a page sooner)" onClick={() => move(i, i - 1)}>
        ⏶
      </button>
      <button className="icon" disabled={i + 1 >= pages.length} title="Move down (a page later)" onClick={() => move(i, i + 1)}>
        ⏷
      </button>
    </span>,
  ]);

  const header = src.header(
    { lookup: texts.lookup, onOpen: texts.read },
    <>
      {src.s?.data?.missing && <span className="amber">{`page ${current} isn't there`}</span>}
      <Choice value={lang} options={options([[0, "English"], ...LANGS])} onChange={setLang} />
    </>,
  );

  return (
    <ListBox
      title="Text"
      help={p.help}
      header={header}
      columns={[
        {
          heading: "Page",
          help: "Each page's words, as the game shows them when it's read. In another language the English words show greyed until that language has its own. $B is a new line too, $N the reader's name.",
          fill: true,
        },
        { heading: "Order", help: "Move a page sooner or later in the text." },
      ]}
      rows={rows}
      empty={reading ? "Reading the text…" : none ? "Nothing to read" : "No pages"}
      addHover={none ? "Give it a text to read; it's made on Save" : "Add a page at the end"}
      addOff={reading ? "Reading the text…" : undefined}
      onAdd={() => (none ? src.start([blank()]) : void change((l) => l.push(blank())))}
      onRemove={(is) => {
        if (is.length >= pages.length) return src.letGo();
        void change((l) => {
          for (const i of is) l.splice(i, 1);
        });
      }}
    />
  );
}
