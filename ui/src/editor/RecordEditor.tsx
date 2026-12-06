// The editor every kind of record gets: draws an EditorSpec (editor/spec.ts) and does
// everything that isn't about one kind — reading and saving, the unsaved-changes question,
// re-reading after an undo, the busy cover, "Find a field", the preview column, the patch
// row picker, what's saved beside the record (attachments), deleting; "Loading…" until a record
// is all in (editor/settle.ts), ⏴ Back / Forward ⏵ between records opened from each other, and
// the same record again when it opens.

import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { AppState, call, NEEDS_SANDBOX, send, useTopic } from "../bridge";
import { change, int, RecordData, rows, same, toWire } from "../data/record";
import { Copy, Cut, Help } from "../kit/basics";
import { Choice } from "../kit/boxes";
import { Findable, ListItem, RecordList, Tabs } from "../kit/layout";
import { Preview } from "../kit/modelview";
import { notify } from "../kit/toasts";
import { useUndoFirst } from "../kit/layers";
import { ask, closeWindow, Cover, useLeaveGuard, Window } from "../kit/windows";
import { DeletePrompt } from "./delete";
import { AdvancedView, rowAt, SectionView } from "./fields";
import { Settle } from "./settle";
import { SpawnButtons } from "./spawns";
import type { Ctx, EditorSpec, Loaded } from "./spec";

const NO_APP: AppState = { connected: false, sandbox: false, history: 0, selection: null };

/** Where each editor was when it closed (until forge closes): it opens there again, on the same
 *  record, tab, open "Other"s and scroll. Kept whole with what was read beside it, so when
 *  nothing has changed since (the same history) it shows at once, with nothing to read.
 *  Another record (picked, ✏, ⏴ ⏵, new) always starts on the first tab at the top. */
type Kept = {
  id: number | null;
  loaded: Loaded<any> | null;
  side: Record<string, any>;
  at: number;
  history: number;
  tab: string;
  others: string[];
  scroll: number;
};
const kept = new Map<string, Kept>();

/** After this long "Loading…" lifts with whatever has come in. */
const SETTLE_LIMIT_MS = 3000;
/** How many records ⏴ Back (and Forward ⏵) remember. */
const TRAIL = 5;

export function RecordEditor<X>(props: {
  spec: EditorSpec<X>;
  /** Every record of the kind, for the list (empty while it's being read). */
  items: ListItem[];
  /** Open with this record. */
  open?: number;
  close: () => void;
}) {
  const { spec } = props;
  const app = useTopic<AppState>("app") ?? NO_APP;
  // Opened by ✏ on a record: that one. Else the one it had when it closed, at once when
  // nothing changed since.
  const keep = useMemo(() => kept.get(spec.key), []); // eslint-disable-line react-hooks/exhaustive-deps
  const first = props.open ?? keep?.id ?? null;
  const reuse = keep?.loaded && keep.loaded.id === first && keep.history === app.history ? keep : null;
  const [selected, setSelected] = useState<number | null>(first);
  const [loaded, setLoaded] = useState<Loaded<X> | null>(reuse?.loaded ?? null);
  const [rec, setRec] = useState<RecordData | null>(reuse?.loaded?.record ?? null);
  const [side, setSideAll] = useState<Record<string, any>>(reuse?.side ?? {});
  const [at, setAt] = useState(reuse?.at ?? 0);
  const [reading, setReading] = useState(0);
  const [saving, setSaving] = useState(false);
  // Back where it was, when it opens on the record it had.
  const back = keep && first === keep.id ? keep : null;
  const [tab, setTab] = useState(back?.tab ?? spec.tabs[0].name);
  const [others, setOthers] = useState<Set<string>>(() => new Set(back?.others ?? []));
  const scrollNow = useRef(0);
  const scrollBack = useRef(back?.scroll ?? 0);
  // ⏴ Back / Forward ⏵: records opened from each other (✏ inside the editor).
  const [trail, setTrail] = useState<{ back: number[]; fwd: number[] }>({ back: [], fwd: [] });
  const [wizard, setWizard] = useState(false);
  const [deleting, setDeleting] = useState<number | null>(null);
  const body = useRef<HTMLDivElement>(null);
  const wanted = useRef<number | null>(first);
  const seenHistory = useRef(app.history);

  // "Loading…" from the moment another record is asked for until it and every part that
  // reads something of its own (useReading) are in.
  const pending = useRef(0);
  const [tick, setTick] = useState(0);
  const tell = useCallback((d: number) => {
    pending.current += d;
    setTick((t) => t + 1);
  }, []);
  const [settling, setSettling] = useState(first !== null && !reuse);
  const toTop = useRef(false);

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

  // What the functions below see when they run later (after a prompt, a save).
  const later = useRef<{ pick(id: number): void; leaveTo(then: () => void): void }>({ pick() {}, leaveTo() {} });

  const ctx: Ctx<X> | null =
    loaded && rec
      ? {
          loaded,
          rec,
          change: edit,
          app,
          goTo: setTab,
          at,
          rowOf: (table) => rowAt(rec, table, spec.patches?.table === table ? at : 0),
          side,
          setSide,
          open: (id) => later.current.pick(id),
          leaveTo: (then) => later.current.leaveTo(then),
        }
      : null;
  const attachments = spec.attachments ?? [];
  const dirty = !!ctx && (!same(ctx.loaded.record, ctx.rec) || attachments.some((a) => a.dirty(side[a.key], ctx)));
  const blocker = ctx ? (spec.blocker(ctx) ?? attachments.map((a) => a.blocker(side[a.key], ctx)).find((b) => b) ?? null) : null;
  const saveOff = !app.sandbox ? NEEDS_SANDBOX : blocker ? blocker : saving ? "Saving…" : null;

  const accept = useCallback(
    (l: Loaded<X>) => {
      if (now.current.loaded && now.current.loaded.id !== l.id) {
        // Another record: the first tab, every "Other" shut, the top.
        toTop.current = true;
        scrollBack.current = 0;
        setTab(spec.tabs[0].name);
        setOthers(new Set());
      }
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
    [spec],
  );

  /** Nothing open: "Pick a … on the left". */
  const drop = useCallback(() => {
    setLoaded(null);
    setRec(null);
    setSideAll({});
    setSelected(null);
    wanted.current = null;
  }, []);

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

  const now = useRef({ ctx, dirty, saveOff, loaded });
  now.current = { ctx, dirty, saveOff, loaded };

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

  const revert = useCallback(() => {
    const l = now.current.loaded;
    if (!l) return;
    spec.onLoaded?.(l);
    setRec(l.record);
    setSideAll({});
    void load(l.id);
  }, [spec, load]);

  /** Leaving the record being edited always asks when it has unsaved changes. */
  const leave = useCallback(
    async (verb: "close" | "switch"): Promise<boolean> => {
      if (!now.current.dirty) return true;
      const pick = await ask({
        title: "Unsaved changes",
        body: `This ${spec.noun} has changes that aren't saved.`,
        esc: "keep",
        buttons: [
          { key: "save", label: `Save and ${verb}`, white: true, off: now.current.saveOff },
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
  useLeaveGuard(() => leave("close"));
  // Ctrl/⌘+Z: unsaved changes are reverted first; with none it undoes forge's last change
  // (as the bar's Undo).
  useUndoFirst(
    dirty
      ? () => {
          revert();
          notify(`Reverted the unsaved changes to this ${spec.noun}.`);
        }
      : null,
  );

  /** Another record: picked in the list (a fresh trail), opened from this one (✏: it can be
   *  gone back to), or ⏴ Back / Forward ⏵ along the trail. Unsaved changes ask first. */
  const go = useCallback(
    async (id: number, how: "pick" | "open" | "back" | "forward" = "pick") => {
      const from = now.current.loaded?.id ?? null;
      if (id === wanted.current && now.current.loaded) return;
      if (!(await leave("switch"))) return;
      setTrail((t) => {
        const push = (list: number[]) => (from === null ? list : [...list, from].slice(-TRAIL));
        if (how === "open") return { back: push(t.back), fwd: [] };
        if (how === "back") return { back: t.back.slice(0, -1), fwd: push(t.fwd) };
        if (how === "forward") return { back: push(t.back), fwd: t.fwd.slice(0, -1) };
        return { back: [], fwd: [] };
      });
      void load(id);
    },
    [leave, load],
  );
  const pick = useCallback((id: number) => go(id, "pick"), [go]);
  later.current = {
    pick: (id) => void go(id, "open"),
    // closeWindow asks through the leave guard.
    leaveTo: (then) =>
      void closeWindow().then((closed) => {
        if (closed) then();
      }),
  };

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

  // Another record starts at the top; reopened, it scrolls back to where it was once it's all in.
  useLayoutEffect(() => {
    if (toTop.current && body.current) body.current.scrollTop = 0;
    toTop.current = false;
  }, [loaded]);
  useLayoutEffect(() => {
    if (settling || !scrollBack.current || !body.current) return;
    body.current.scrollTop = scrollBack.current;
    scrollNow.current = body.current.scrollTop;
    scrollBack.current = 0;
  }, [settling, loaded]);
  // A tab opens at its top.
  useEffect(() => {
    scrollNow.current = body.current?.scrollTop ?? 0;
  }, [tab]);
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

  // The record it had, for the next time it opens (closing asked about unsaved changes, so
  // what's loaded is what's saved).
  const keepNow = useRef<Kept>({ id: null, loaded: null, side: {}, at: 0, history: 0, tab: "", others: [], scroll: 0 });
  keepNow.current = { id: wanted.current, loaded: settling ? null : loaded, side, at, history: app.history, tab, others: [...others], scroll: 0 };
  useEffect(
    () => () => {
      kept.set(spec.key, { ...keepNow.current, scroll: scrollNow.current });
    },
    [], // eslint-disable-line react-hooks/exhaustive-deps
  );

  // The live preview shows the edited copy.
  const look = JSON.stringify(ctx && spec.preview?.look ? (spec.preview.look(ctx) ?? null) : null);
  useEffect(() => {
    if (spec.preview) send({ t: `${spec.key}.preview`, record: rec ? toWire(rec) : null, look: JSON.parse(look) });
  }, [rec, spec, look]);

  const findable = useMemo(() => {
    const out: Findable[] = [];
    for (const t of spec.tabs) {
      if ("advanced" in t) {
        out.push({ label: "Every column", tab: t.name, rare: false, section: "" });
        continue;
      }
      for (const s of t.sections) {
        if (s.when && ctx && !s.when(ctx)) continue;
        for (const f of s.fields ?? []) if (f.kind !== "heading") out.push({ label: f.label, tab: t.name, rare: !!f.rare, section: s.title });
        for (const label of s.find ?? []) out.push({ label, tab: t.name, rare: false, section: s.title });
      }
    }
    return out;
    // `when` depends on the record: recounted as it changes.
  }, [spec, ctx?.rec, ctx?.at]); // eslint-disable-line react-hooks/exhaustive-deps

  const find = (f: Findable) => {
    setTab(f.tab);
    if (f.rare) setOthers((o) => new Set(o).add(`${f.tab}/${f.section}`));
    // Once it's drawn: bring it into view and flash it.
    setTimeout(() => {
      const el = [...(body.current?.querySelectorAll<HTMLElement>("[data-field]") ?? [])].find((e) => e.dataset.field === f.label);
      el?.scrollIntoView({ block: "center" });
      el?.classList.add("found");
      setTimeout(() => el?.classList.remove("found"), 1500);
    }, 50);
  };

  const busy = saving ? "Saving…" : reading > 0 || settling ? "Loading…" : !app.connected ? "Waiting for the database…" : null;
  const current = spec.tabs.find((t) => t.name === tab) ?? spec.tabs[0];
  const Wizard = spec.wizard;
  const patchRows = ctx && spec.patches ? rows(ctx.rec, spec.patches.table) : [];
  const effective = ctx && spec.patches ? spec.patches.effective(ctx.loaded) : -1;
  const deleteOff = !app.sandbox ? NEEDS_SANDBOX : dirty ? "Save or revert your changes first" : null;

  return (
    <Settle.Provider value={tell}>
      <Window title={spec.title} onClose={props.close}>
        <div className="split">
          <div className="split-list">
            <RecordList
              items={props.items}
              selected={selected}
              onPick={pick}
              noun={spec.noun}
              plural={spec.plural}
              loading={app.connected && props.items.length === 0}
            />
          </div>
          <div className="split-body">
            <div className="header">
              {trail.back.length > 0 && (
                <button title={`Back to ${props.items.find((i) => i.id === trail.back.at(-1))?.text ?? trail.back.at(-1)}`} onClick={() => void go(trail.back.at(-1)!, "back")}>
                  ⏴ Back
                </button>
              )}
              {trail.fwd.length > 0 && (
                <button title={`Forward to ${props.items.find((i) => i.id === trail.fwd.at(-1))?.text ?? trail.fwd.at(-1)}`} onClick={() => void go(trail.fwd.at(-1)!, "forward")}>
                  Forward ⏵
                </button>
              )}
              {ctx ? (
                <>
                  <Cut className="name" style={{ color: spec.color?.(ctx) }}>
                    {spec.name(ctx) || "(unnamed)"}
                  </Cut>
                  <span className="mono">#{ctx.loaded.id}</span>
                  <Copy text={String(ctx.loaded.id)} />
                  {patchRows.length > 1 && (
                    <>
                      <Choice
                        value={at}
                        onChange={setAt}
                        options={patchRows.map((r, i) => ({ value: i, label: `Patch ${int(r, "patch")}${i === effective ? " (used)" : ""}` }))}
                      />
                      <Help text={'One row per patch; the server uses the newest at or below its WowPatch (marked "used"). Pick the row to edit.'} />
                    </>
                  )}
                  {dirty && <span className="amber nowrap">• unsaved</span>}
                </>
              ) : (
                <span>{selected !== null ? `Reading the ${spec.noun}…` : `Pick ${/^[aeiou]/i.test(spec.noun) ? "an" : "a"} ${spec.noun} on the left.`}</span>
              )}
              <span className="grow" />
              <button disabled={!dirty} title="Throw away the unsaved changes" onClick={revert}>
                ↺ Revert
              </button>
              <button
                disabled={!dirty || !!saveOff}
                title={saveOff ?? (dirty ? "Save to the sandbox as one history entry (Undo takes it back)" : "Nothing to save")}
                onClick={() => void save()}
              >
                💾 Save
              </button>
              {Wizard && (
                <>
                  <span className="vline" />
                  <button disabled={!app.sandbox} title={app.sandbox ? spec.newHover : NEEDS_SANDBOX} onClick={() => setWizard(true)}>
                    ✚ New {spec.noun}
                  </button>
                </>
              )}
            </div>
            {ctx && spec.subname?.(ctx) && <div className="weak">{`<${spec.subname(ctx)}>`}</div>}
            {ctx && (spec.canDelete || spec.spawns) && (
              <div className="row">
                {spec.spawns && <SpawnButtons kind={spec.spawns} entry={ctx.loaded.id} sandbox={app.sandbox} leaveTo={ctx.leaveTo} />}
                {spec.canDelete && (
                  <button
                    className="small"
                    disabled={!!deleteOff}
                    title={deleteOff ?? `Delete this ${spec.noun} (asks first, and says what goes and what stays)`}
                    onClick={() => setDeleting(ctx.loaded.id)}
                  >
                    🗑 Delete {spec.noun}
                  </button>
                )}
              </div>
            )}
            {!app.sandbox && app.connected && <div className="weak">Read only: the sandbox isn't ready (Settings › Sandbox).</div>}
            <div className="hline" />
            {ctx && (
              <>
                <div className="summary">
                  {spec.summary(ctx).map((p, i) => (
                    <span key={i}>
                      {i > 0 && " · "}
                      <span className={p.tab ? "summary-link" : ""} onClick={() => p.tab && setTab(p.tab)}>
                        {p.text}
                      </span>
                      {p.after && <> {p.after}</>}
                    </span>
                  ))}
                </div>
                <Tabs
                  tabs={spec.tabs.map((t) => t.name)}
                  tab={current.name}
                  onTab={setTab}
                  fields={findable}
                  onFind={find}
                />
                <div className="detail">
                  <div
                    className="scroll sections"
                    ref={body}
                    key={current.name}
                    onScroll={(e) => (scrollNow.current = e.currentTarget.scrollTop)}
                  >
                    {"advanced" in current ? (
                      <AdvancedView parts={current.advanced} c={ctx} />
                    ) : (
                      current.sections.map((s, at) => {
                        // Several sections may share a title (one per type, say: only one shows).
                        const key = `${current.name}/${s.title}`;
                        return (
                          <SectionView
                            key={`${key}/${at}`}
                            s={s}
                            c={ctx}
                            other={others.has(key)}
                            onOther={() =>
                              setOthers((o) => {
                                const n = new Set(o);
                                if (!n.delete(key)) n.add(key);
                                return n;
                              })
                            }
                          />
                        );
                      })
                    )}
                  </div>
                  {spec.preview && !spec.preview.inline && <Preview help={spec.preview.help} size={spec.preview.size ?? 340} />}
                </div>
              </>
            )}
          </div>
        </div>
        <Cover text={busy} />
        {wizard && Wizard && (
          <Wizard
            openId={loaded?.id ?? null}
            open={loaded}
            app={app}
            onClose={() => setWizard(false)}
            onDone={(id) => {
              setWizard(false);
              void pick(id);
            }}
          />
        )}
        {deleting !== null && (
          <DeletePrompt
            kind={spec.key}
            noun={spec.noun}
            alone={spec.canDelete === "alone"}
            id={deleting}
            onClose={() => setDeleting(null)}
            onDeleted={() => {
              setDeleting(null);
              setTrail({ back: [], fwd: [] });
              drop();
            }}
          />
        )}
      </Window>
    </Settle.Provider>
  );
}
