// The record an editor has open: reading it, the copy being edited, saving and reverting it,
// re-reading it when forge's history moves, and the question asked before unsaved changes
// are left. Nothing here is about one kind of record (the spec says what a kind needs) or
// about how the window looks.

import { useCallback, useEffect, useRef, useState } from "react";
import { AppState, call, NEEDS_DATABASE } from "../bridge";
import { change, RecordData, rows, same, toWire } from "../data/record";
import { notify } from "../kit/toasts";
import { ask } from "../kit/windows";
import { rowAt } from "./fields";
import type { Opening } from "./kept";
import type { Ctx, EditorSpec, Loaded } from "./spec";

/** After this long "Loading…" lifts with whatever has come in. */
const SETTLE_LIMIT_MS = 3000;

/** What `Ctx.open` and `Ctx.leaveTo` do: going to another record is the trail's (trail.ts). */
export type Links = { pick(id: number): void; leaveTo(then: () => void): void };

export type Session<X> = ReturnType<typeof useSession<X>>;

/** `start`: how the editor opens (kept.ts). `place.goTo` shows a tab; `place.another` is
 *  called when a record other than the one shown comes in. */
export function useSession<X>(spec: EditorSpec<X>, app: AppState, start: Opening, place: { goTo(tab: string): void; another(): void }) {
  const { first, reuse } = start;
  const [selected, setSelected] = useState<number | null>(first);
  const [loaded, setLoaded] = useState<Loaded<X> | null>(reuse?.loaded ?? null);
  const [rec, setRec] = useState<RecordData | null>(reuse?.loaded?.record ?? null);
  const recRef = useRef(rec);
  recRef.current = rec;
  const [side, setSideAll] = useState<Record<string, any>>(reuse?.side ?? {});
  const [at, setAt] = useState(reuse?.at ?? 0);
  const [reading, setReading] = useState(0);
  const [saving, setSaving] = useState(false);
  /** The record being opened (the one shown, once it is in). */
  const wanted = useRef<number | null>(first);
  const seenHistory = useRef(app.history);

  // "Loading…" from the moment another record is asked for until it and every part that
  // reads something of its own (useReading, settle.ts) are in.
  const pending = useRef(0);
  const [tick, setTick] = useState(0);
  const tell = useCallback((d: number) => {
    pending.current += d;
    setTick((t) => t + 1);
  }, []);
  const [settling, setSettling] = useState(first !== null && !reuse);

  const edit = useCallback(
    (fn: (draft: RecordData) => void) => {
      setRec((old) => {
        if (!old) return old;
        const next = change(old, fn);
        spec.onChange?.(old, next);
        return next;
      });
    },
    [spec],
  );
  const setSide = useCallback((key: string, fn: (old: any) => any) => setSideAll((s) => ({ ...s, [key]: fn(s[key]) })), []);
  // The record as it was when a box was entered: `spec.settle` compares with it when it's left.
  const entered = useRef<RecordData | null>(null);
  const onFocus = useCallback(() => {
    entered.current = recRef.current;
  }, []);
  const onBlur = useCallback(() => {
    const before = entered.current;
    entered.current = null;
    if (!before || !spec.settle) return;
    setRec((old) => (old ? change(old, (d) => spec.settle!(before, d)) : old));
  }, [spec]);

  const links = useRef<Links>({ pick() {}, leaveTo() {} });

  const ctx: Ctx<X> | null =
    loaded && rec
      ? {
          loaded,
          rec,
          change: edit,
          app,
          goTo: place.goTo,
          at,
          rowOf: (table) => rowAt(rec, table, spec.patches?.table === table ? at : 0),
          side,
          setSide,
          open: (id) => links.current.pick(id),
          leaveTo: (then) => links.current.leaveTo(then),
        }
      : null;
  const attachments = spec.attachments ?? [];
  const dirty = !!ctx && (!same(ctx.loaded.record, ctx.rec) || attachments.some((a) => a.dirty(side[a.key], ctx)));
  const blocker = ctx ? (spec.blocker(ctx) ?? attachments.map((a) => a.blocker(side[a.key], ctx)).find((b) => b) ?? null) : null;
  /** Why Save is greyed, when it is. */
  const saveOff = !app.connected ? NEEDS_DATABASE : blocker ? blocker : saving ? "Saving…" : null;
  /** Something stops the save (the red ! in Save): not "Saving…", nor nothing to save. */
  const stopped = !!saveOff && !saving && (dirty || !app.connected);

  // What the functions below see when they run later (after a prompt, a save).
  const now = useRef({ ctx, dirty, saveOff, loaded });
  now.current = { ctx, dirty, saveOff, loaded };

  /** A record that was read (or saved) becomes the one shown. */
  const accept = useCallback(
    (l: Loaded<X>) => {
      if (now.current.loaded && now.current.loaded.id !== l.id) place.another();
      setSettling(true);
      spec.onLoaded?.(l);
      // The same record again (a save, an undo): the patch row picked stays.
      setAt((old) => {
        const n = spec.patches ? rows(l.record, spec.patches.table).length : 0;
        if (spec.patches && (wanted.current !== l.id || now.current.loaded?.id !== l.id || old >= n)) {
          return spec.patches.effective(l);
        }
        return old;
      });
      setLoaded(l);
      setRec(l.record);
      setSideAll({});
      setSelected(l.id);
      wanted.current = l.id;
    },
    [spec, place.another],
  );

  /** Nothing open: "Pick a … on the left". */
  const drop = useCallback(() => {
    setLoaded(null);
    setRec(null);
    setSideAll({});
    setSelected(null);
    wanted.current = null;
  }, []);

  /** Read record `id` and show it. `again`: it was open already (the history moved). */
  const load = useCallback(
    async (id: number, again = false) => {
      wanted.current = id;
      setSelected(id);
      setSettling(true);
      setReading((n) => n + 1);
      try {
        const l = spec.parse(await call(`${spec.key}.load`, { id }));
        if (wanted.current === id) accept(l);
      } catch (e) {
        // It can't be read (an undo removed it, say): the editor lets go of it.
        if (wanted.current === id) {
          drop();
          const msg = (e as Error).message;
          const Noun = spec.noun[0].toUpperCase() + spec.noun.slice(1);
          notify(again ? `${Noun} ${id} isn't there any more (${msg}), so it was closed.` : `${spec.title}: ${msg}`);
        }
      } finally {
        setReading((n) => n - 1);
      }
    },
    [spec, accept, drop],
  );

  /** Save the record and what is saved beside it; resolves with whether it was written. */
  const save = useCallback(async (): Promise<boolean> => {
    const c = now.current.ctx;
    if (!c || now.current.saveOff) return false;
    const extra = spec.beforeSave ? await spec.beforeSave(c) : {};
    if (extra === null) return false;
    const more: Record<string, unknown> = spec.patches ? { row: c.at } : {};
    for (const a of spec.attachments ?? []) Object.assign(more, a.args(c.side[a.key], c));
    setSaving(true);
    try {
      const r = await call<{ saved: boolean; record: unknown }>(`${spec.key}.save`, {
        id: c.loaded.id,
        record: toWire(c.rec),
        label: spec.label(c, extra),
        ...more,
        ...extra,
      });
      // Not written: forge says why in a message, and the edits stay.
      if (!r.saved) return false;
      accept(spec.parse(r.record));
      return true;
    } catch (e) {
      notify(`${spec.title}: ${(e as Error).message}`);
      return false;
    } finally {
      setSaving(false);
    }
  }, [spec, accept]);

  /** Throw away the unsaved changes (and read the record again). */
  const revert = useCallback(() => {
    const l = now.current.loaded;
    if (!l) return;
    spec.onLoaded?.(l);
    setRec(l.record);
    setSideAll({});
    void load(l.id);
  }, [spec, load]);

  /** Leaving the record being edited always asks when it has unsaved changes; resolves with
   *  whether it may be left. */
  const leave = useCallback(
    async (verb: "close" | "switch"): Promise<boolean> => {
      if (!now.current.dirty) return true;
      const pick = await ask({
        title: "Unsaved changes",
        body: (() => {
          // Why it can't be saved, when it can't (not while a save is under way).
          const why = now.current.saveOff && now.current.saveOff !== "Saving…" ? now.current.saveOff : null;
          return (
            <>
              <span>{`This ${spec.noun} has changes that aren't saved.`}</span>
              {why && <span className="red">{`It can't be saved yet: ${/^[A-Z][a-z]/.test(why) ? why[0].toLowerCase() + why.slice(1) : why}.`.replace(/\.\.$/, ".")}</span>}
            </>
          );
        })(),
        esc: "keep",
        buttons: [
          { key: "save", label: `Save and ${verb}`, submit: true, off: now.current.saveOff },
          { key: "keep", label: "Keep editing" },
          { key: "revert", label: `Revert and ${verb}` },
        ],
      });
      if (pick === "keep") return false;
      if (pick === "revert") {
        const l = now.current.loaded;
        if (l) setRec(l.record);
        setSideAll({});
        return true;
      }
      return save();
    },
    [spec, save],
  );

  // Open with a record; re-read it when the history moves (an undo, a redo, any save) unless
  // it has unsaved edits.
  useEffect(() => {
    if (reuse) {
      wanted.current = reuse.loaded!.id;
      spec.onLoaded?.(reuse.loaded!);
    } else if (first !== null) void load(first);
  }, []); // eslint-disable-line react-hooks/exhaustive-deps
  // The record being opened, not the one last shown: a new record opens even when its
  // creation's history arrives after.
  useEffect(() => {
    if (app.history === seenHistory.current) return;
    seenHistory.current = app.history;
    const id = wanted.current;
    if (id !== null && !now.current.dirty) void load(id, true);
  }, [app.history, load]);

  // All in (or waited long enough): "Loading…" lifts.
  const settled = useCallback(() => setSettling(false), []);
  useEffect(() => {
    if (settling && reading === 0 && pending.current === 0) settled();
  }, [settling, reading, tick, loaded, settled]);
  useEffect(() => {
    if (!settling) return;
    const t = setTimeout(settled, SETTLE_LIMIT_MS);
    return () => clearTimeout(t);
  }, [settling, settled]);

  /** The record being opened (the one shown, once it is in), or null. */
  const wantedId = useCallback(() => wanted.current, []);
  /** The record shown, or null. */
  const shownId = useCallback(() => now.current.loaded?.id ?? null, []);

  return {
    /** The record picked in the list (shown, or being read). */
    selected,
    loaded,
    rec,
    side,
    /** The patch row picked. */
    at,
    setAt,
    /** What a spec's functions get; null while no record is in. */
    ctx,
    dirty,
    saveOff,
    stopped,
    saving,
    /** The record isn't all in yet. */
    settling,
    /** A load or a save is under way. */
    working: saving || reading > 0 || settling,
    wantedId,
    shownId,
    edit,
    load,
    save,
    revert,
    leave,
    drop,
    /** For the parts that read something of their own (`Settle.Provider`). */
    tell,
    /** On the window's contents: a box entered and left (`spec.settle`). */
    onFocus,
    onBlur,
    links,
  };
}
