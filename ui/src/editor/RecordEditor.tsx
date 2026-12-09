// The editor every kind of record gets: draws an EditorSpec (spec.ts) and does everything
// that isn't about one kind. This file is the window; what it is made of is beside it:
//
//   kept.ts       where the editor was when it closed, so it opens there again
//   place.ts      where in the record it is: the tab, the open "Other"s, the scroll
//   session.tsx   the record being edited: reading, saving, reverting, the unsaved question
//   trail.ts      going to another record, ⏴ Back / Forward ⏵
//   halves.ts     the list and the contents, and the keys that follow the one in focus
//   Header.tsx    the name line with Revert, Save and ✚ New, the spawn buttons and 🗑 Delete
//   Contents.tsx  the summary, the tabs with "Find a field", the open tab's sections
//   settle.ts     "Loading…" until every part of a record is in
//
// A fix to how editors behave goes in one of those, so every editor has it.

import { useEffect, useState } from "react";
import { AppState, NEEDS_DATABASE, send, useTopic } from "../bridge";
import { toWire } from "../data/record";
import { ListItem, RecordList } from "../kit/recordlist";
import { useSaveKey, useUndoFirst } from "../kit/keyboard";
import { Opener, ProvideOpener } from "../kit/opener";
import { notify } from "../kit/toasts";
import { Cover, Hold, openWindow, useLater, useLeaveGuard, Window } from "../kit/windows";
import { Contents } from "./Contents";
import { DeletePrompt, useDeleteBlock } from "./delete";
import { useHalves } from "./halves";
import { Header } from "./Header";
import { opening, useKeep } from "./kept";
import { usePlace, useScrollBack } from "./place";
import { useSession } from "./session";
import { Settle } from "./settle";
import type { EditorSpec } from "./spec";
import { useTrail } from "./trail";

const NO_APP: AppState = { connected: false, history: 0, selection: null };

export function RecordEditor<X>(props: {
  spec: EditorSpec<X>;
  /** Its window's name: a ✏ to a record of its own kind goes back and forth with ⏴ ⏵. */
  window: string;
  /** Every record of the kind, for the list (empty while it's being read). */
  items: ListItem[];
  /** Open with this record. */
  open?: number;
  /** On its first tab at the top, even when it is the record it had when it closed. */
  fresh?: boolean;
  /** Open on the ✚ New wizard. */
  create?: boolean;
  close: () => void;
}) {
  const { spec } = props;
  const app = useTopic<AppState>("app") ?? NO_APP;
  const [start] = useState(() => opening(spec.key, props.open, props.fresh, app.history));
  const place = usePlace(spec, start.back);
  const s = useSession(spec, app, start, { goTo: place.setTab, another: place.reset });
  useScrollBack(place, s.loaded, s.settling);
  const trail = useTrail(s);
  const [wizard, setWizard] = useState(!!props.create && !!spec.wizard);
  // ✏ on an id: one of its own kind stays in this window (⏴ Back returns), and its "✚ New …"
  // is this editor's wizard; another kind's opens that editor.
  const opener: Opener = (window, p: { id?: number; create?: boolean }) => {
    const own = window === props.window && Object.keys(p).length === 1;
    if (own && p.id !== undefined) void trail.go(p.id, "open");
    else if (own && p.create && spec.wizard) setWizard(true);
    else void openWindow(window, p);
  };
  const [deleting, setDeleting] = useState<number | null>(null);

  useLeaveGuard(() => s.leave("close"));
  // Ctrl/⌘+S: Save, while there is something to save (a greyed Save does nothing).
  useSaveKey(s.dirty ? () => void s.save() : null);

  const blocked = useDeleteBlock(spec.key, s.ctx?.loaded.id ?? null, app.history, !!spec.canDelete && app.connected);
  const deleteOff = !app.connected ? NEEDS_DATABASE : s.dirty ? "Save or revert your changes first" : blocked;
  const halves = useHalves({
    body: place.body,
    onRecord: start.first !== null,
    // Delete / ⌫ in the list: the header's 🗑 Delete (its reason as a message when greyed).
    del: () => {
      if (!s.ctx || !spec.canDelete) return;
      if (deleteOff) notify(deleteOff);
      else setDeleting(s.ctx.loaded.id);
    },
  });
  // Ctrl/⌘+Z: unsaved changes are reverted first; with none it undoes forge's last change
  // (as the bar's Undo).
  useUndoFirst(
    s.dirty
      ? () => {
          s.revert();
          notify(`Reverted the unsaved changes to this ${spec.noun}.`);
        }
      : null,
  );

  useKeep(
    spec.key,
    {
      id: s.wantedId(),
      loaded: s.settling ? null : s.loaded,
      side: s.side,
      at: s.at,
      history: app.history,
      tab: place.tab,
      others: [...place.others],
    },
    place.scrollNow,
  );

  // The live preview shows the edited copy.
  const look = JSON.stringify(s.ctx && spec.preview?.look ? (spec.preview.look(s.ctx) ?? null) : null);
  useEffect(() => {
    if (spec.preview) send({ t: `${spec.key}.preview`, record: s.rec ? toWire(s.rec) : null, look: JSON.parse(look) });
  }, [s.rec, spec, look]);

  // A load or a save: clicks are held at once; past 0.5 s the window dims with "Loading…" (or
  // "Saving…") in the middle (quicker ones show nothing, so nothing blinks). No database: the
  // window is covered, saying so.
  const late = useLater(s.working, 500);
  const busy = !s.working && !app.connected ? "Waiting for the database…" : null;
  const Wizard = spec.wizard;

  return (
    <Settle.Provider value={s.tell}>
      <ProvideOpener value={opener}>
        <Window title={spec.title} onClose={props.close}>
          <div className="split" onFocus={s.onFocus} onBlur={s.onBlur}>
            <div className="split-list" {...halves.list}>
              <RecordList
                items={props.items}
                selected={s.selected}
                onPick={trail.pick}
                arrows
                dirty={s.dirty}
                dull={halves.focus !== "list"}
                noun={spec.noun}
                plural={spec.plural}
                loading={app.connected && props.items.length === 0}
              />
            </div>
            <div className="split-body" {...halves.body}>
              <Header
                spec={spec}
                s={s}
                trail={trail}
                app={app}
                items={props.items}
                onNew={() => setWizard(true)}
                deleteOff={deleteOff}
                onDelete={() => s.ctx && setDeleting(s.ctx.loaded.id)}
              />
              <div className="hline" />
              {s.ctx && <Contents spec={spec} c={s.ctx} place={place} onFound={halves.showField} />}
            </div>
          </div>
          <Cover text={busy ?? (late ? (s.saving ? "Saving…" : "Loading…") : null)} />
          <Hold on={s.working} />
          {/* No ✏ in a wizard: leaving would lose what it asked. */}
          {wizard && Wizard && (
            <ProvideOpener value={null}>
              <Wizard
                openId={s.loaded?.id ?? null}
                open={s.loaded}
                app={app}
                onClose={() => setWizard(false)}
                onDone={(id) => {
                  setWizard(false);
                  void trail.pick(id);
                }}
              />
            </ProvideOpener>
          )}
          {deleting !== null && (
            <DeletePrompt
              kind={spec.key}
              noun={spec.noun}
              id={deleting}
              onClose={() => setDeleting(null)}
              onDeleted={() => {
                setDeleting(null);
                trail.clear();
                s.drop();
              }}
            />
          )}
        </Window>
      </ProvideOpener>
    </Settle.Provider>
  );
}
