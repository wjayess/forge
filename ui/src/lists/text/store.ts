// The texts kept beside a record (its side's "texts"): each text the inline text editor shows
// that the record doesn't hold itself (a script's Say lines; a gossip line pointed at another
// text), as read and as edited, saved in the record's change (textsAttachment). Also every
// text's words, for the editor's picker (useTextIndex).
//
// forge's side: src/web/text.rs (`text.read`, `text.index`), saved with the scripts
// (src/web/script.rs `scripts_save`).

import { useEffect, useMemo, useState } from "react";
import { AppState, call, useTopic } from "../../bridge";
import { fromWire, int, RecordData, rows, same, toWire, WireRecord } from "../../data/record";
import { TARGETS } from "../../data/targets";
import type { Attachment, Ctx } from "../../editor/spec";
import { Lookup } from "../../kit/boxes";
import { notify } from "../../kit/toasts";
import { BROADCAST, BROADCAST_LOCALES, copyBroadcast, newBroadcast, reserveBroadcasts, wordsOf } from "./rows";

/** One text beside the record. */
export type Text = {
  id: number;
  /** As read; null = a new one. */
  read: RecordData | null;
  /** As edited; null = it goes (nothing shows it any more). */
  edit: RecordData | null;
  /** How many places in the database show it (this one too, when it is saved so). */
  uses: number;
  /** Who: [what, id, a line naming it]. */
  users: [string, number, string][];
};

export type TextsSide = {
  texts: Record<number, Text>;
  /** Ids forge has no text for. */
  missing: number[];
  /** Both tables' defaults, for a new text's rows. */
  defaults: RecordData | null;
  /** The id forge would give the next new text. */
  next: number;
};

const SIDE = "texts";
const EMPTY: TextsSide = { texts: {}, missing: [], defaults: null, next: 0 };

export const textsOf = (c: Ctx<any>): TextsSide => ({ ...EMPTY, ...c.side[SIDE] });
const update = (c: Ctx<any>, fn: (s: TextsSide) => TextsSide) => c.setSide(SIDE, (old?: TextsSide) => fn({ ...EMPTY, ...old }));

/** An empty record of both tables (with their defaults), to hold one text. */
function holder(defaults: RecordData): RecordData {
  return { parts: [{ table: BROADCAST, rows: [] }, { table: BROADCAST_LOCALES, rows: [] }], defaults: defaults.defaults, limits: defaults.limits };
}

type Raw = { texts: { id: number; record: WireRecord; uses: number; users: [string, number, string][] }[]; defaults: WireRecord; next: number };

/** Read `ids` (those not read yet) into the side; with none, just the defaults. */
export async function readTexts(c: Ctx<any>, ids: number[]): Promise<void> {
  const have = textsOf(c);
  const want = [...new Set(ids.filter((x) => x > 0 && !have.texts[x] && !have.missing.includes(x)))];
  if (want.length === 0 && have.defaults) return;
  const raw = await call<Raw>("text.read", { ids: want });
  const defaults = fromWire(raw.defaults);
  update(c, (s) => {
    const texts = { ...s.texts };
    for (const t of raw.texts) {
      if (texts[t.id]) continue;
      const read = fromWire(t.record);
      texts[t.id] = { id: t.id, read, edit: structuredClone(read), uses: t.uses, users: t.users };
    }
    const found = new Set(raw.texts.map((t) => t.id));
    return { ...s, texts, defaults: s.defaults ?? defaults, next: Math.max(s.next, raw.next), missing: [...s.missing, ...want.filter((x) => !found.has(x))] };
  });
}

/** Read text `id` beside the record while it isn't (and the defaults a new one needs). */
export function useTextRead(c: Ctx<any>, id: number, skip: boolean) {
  const s = textsOf(c);
  const need = !skip && ((id > 0 && !s.texts[id] && !s.missing.includes(id)) || !s.defaults);
  useEffect(() => {
    if (need) readTexts(c, skip ? [] : [id]).catch((e: Error) => notify(`Reading text ${id}: ${e.message}`));
  }, [need, id]); // eslint-disable-line react-hooks/exhaustive-deps
}

/** A new text beside the record (its words: `words`, else none); resolves with its id. With
 *  `from`/`b`: a copy of text `b` held in `from`. */
export async function newText(c: Ctx<any>, words = "", from?: { d: RecordData; b: number }): Promise<number> {
  await readTexts(c, []);
  const s = textsOf(c);
  if (!s.defaults) throw new Error("forge didn't send a text's defaults");
  const id = reserveBroadcasts(c, s.next, 1);
  const edit = holder(s.defaults);
  if (from) copyBroadcast(from.d, from.b, edit, id);
  else newBroadcast(edit, id, words);
  update(c, (x) => ({ ...x, texts: { ...x.texts, [id]: { id, read: null, edit, uses: 0, users: [] } } }));
  return id;
}

/** Change text `id`'s rows. */
export function editText(c: Ctx<any>, id: number, fn: (d: RecordData) => void) {
  update(c, (s) => {
    const t = s.texts[id];
    if (!t?.edit) return s;
    const edit = structuredClone(t.edit);
    fn(edit);
    return { ...s, texts: { ...s.texts, [id]: { ...t, edit } } };
  });
}

/** Text `id` goes with the save (a new one is simply forgotten): nothing shows it any more. */
export function dropText(c: Ctx<any>, id: number) {
  update(c, (s) => {
    const t = s.texts[id];
    if (!t) return s;
    const texts = { ...s.texts };
    if (t.read) texts[id] = { ...t, edit: null };
    else delete texts[id];
    return { ...s, texts };
  });
}

/** Save writes it: new, changed, or going. */
const pending = (t: Text) => (t.read === null ? t.edit !== null : t.edit === null || !same(t.read, t.edit));

/** The spec's attachment: the texts edited beside the record are saved with it (forge reads
 *  them with its scripts: `scripts_save`). */
export function textsAttachment<X>(): Attachment<X> {
  return {
    key: SIDE,
    dirty: (s: TextsSide | undefined) => !!s && Object.values(s.texts).some(pending),
    blocker: (s: TextsSide | undefined) => {
      for (const t of Object.values(s?.texts ?? {})) if (t.edit && pending(t) && !wordsOf(t.edit, t.id)) return `Text ${t.id} has no words`;
      return null;
    },
    args: (s: TextsSide | undefined) => {
      const all = Object.values(s?.texts ?? {}).filter(pending);
      const empty = (t: Text) => holder(t.read ?? t.edit!);
      return { texts: all.map((t) => ({ id: t.id, before: toWire(t.read ?? empty(t)), after: toWire(t.edit ?? empty(t)) })) };
    },
  };
}

// ── Every text, for the picker ───────────────────────────────────────────────────────────

/** Every text's words (`lookup`) and how each is said (`chat`, its `chat_type`). */
export type TextIndex = { lookup: Lookup; chat: Map<number, number> };

/** The index as last read, and the history it was read at (every box shares one read). */
let index: { at: number; read: Promise<[number, string, number][]> } | null = null;

/** Every text as the database has it (null until read), read again when the history moves. */
export function useTextIndex(): TextIndex | null {
  const history = useTopic<AppState>("app")?.history ?? 0;
  const [got, setGot] = useState<{ at: number; all: [number, string, number][] } | null>(null);
  useEffect(() => {
    if (got?.at === history) return;
    if (index?.at !== history) index = { at: history, read: call<[number, string, number][]>("text.index", {}) };
    let live = true;
    index.read.then(
      (all) => live && setGot({ at: history, all }),
      (e: Error) => notify(`Reading the texts: ${e.message}`),
    );
    return () => void (live = false);
  }, [history, got]);
  return useMemo(
    () =>
      got && {
        lookup: new Lookup(got.all.map(([id, words]) => [id, words]), TARGETS.text),
        chat: new Map(got.all.map(([id, , chat]) => [id, chat])),
      },
    [got],
  );
}

/** Every text by its words as they stand in this editor: the database's, with the texts beside
 *  the record (new ones too) as edited, and `local`'s (a gossip menu's own). */
export function useTextLookup(c: Ctx<any>, local?: RecordData): Lookup {
  const all = useTextIndex();
  const side = textsOf(c).texts;
  return useMemo(() => {
    const words = new Map<number, string>(all?.lookup.all ?? []);
    for (const t of Object.values(side)) if (t.edit) words.set(t.id, wordsOf(t.edit, t.id));
    for (const r of local ? rows(local, BROADCAST) : []) words.set(int(r, "entry"), wordsOf(local!, int(r, "entry")));
    return new Lookup([...words].sort(([a], [b]) => a - b), TARGETS.text);
  }, [all, side, local]);
}
