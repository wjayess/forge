// One thing a record names by id that others may name too (a lock, a readable text), edited in
// place in the record's editor and saved with it. This is what such a box has in common; the
// box itself says only what its thing is made of (lock.tsx's ways, pages.tsx's pages):
//
//   const LOCK: SourceKind<LockData, Row> = { side: "lock", noun: "lock", … };
//   const src = useSource(LOCK, { c, me, name, current, setColumn });
//   <ListBox header={src.header(…)} rows={src.edit ? … : []} … />
//
// Custom │ Shared… in the header. Custom is its own (none yet = nothing: + starts a new one,
// made on Save); Shared… picks one others use. One others use says "Shared with N others" and
// its first change asks Change it for all N │ Just for <Name> (a copy only this record uses,
// made on Save) │ Cancel. Custom on a shared one asks Take its N … │ Start empty │ Cancel.
// Picking Shared… while it has its own (with parts or edits) sets that aside (`<side>Kept`):
// Custom then puts it back exactly as it was. The state lives in the record's side
// (`c.side[kind.side]`), so it goes with the record and is reset when the record is read again.

import { ReactNode, useEffect, useMemo, useRef, useState } from "react";
import { useReading } from "../editor/settle";
import type { Ctx } from "../editor/spec";
import { Copy, Popover } from "../kit/basics";
import { Lookup, SearchBox } from "../kit/boxes";
import { notify } from "../kit/toasts";
import { ask } from "../kit/windows";
import type { Me } from "./attached";

/** Who uses one: [what, entry, name]. */
export type Users = [string, number, string][];

/** What a kind of shared thing is, for the parts every box of it has in common. */
export type SourceKind<D, E> = {
  /** Where its state is kept in the record's side ("lock"). */
  side: string;
  /** One of them, in words ("lock", "text"). */
  noun: string;
  /** What it is made of, one and many ("way", "ways"). */
  part: [string, string];
  /** Read the one with this id. */
  load(id: number): Promise<D>;
  /** Its contents as read, to edit (null: nothing to edit, e.g. it isn't there). */
  editOf(d: D): E | null;
  users(d: D): Users;
  /** How many parts these contents have. */
  count(e: E): number;
  same(a: E, b: E): boolean;
};

/** One shared thing as the record's side keeps it. */
export type Source<D, E> = {
  id: number;
  data: D | null;
  edit: E | null;
  /** Not made yet (+ on an empty Custom): made on Save. */
  isNew: boolean;
  /** For one others use: true = a copy just for this record, false = for all. */
  choice: boolean | null;
};

const othersText = (n: number) => `${n} other${n === 1 ? "" : "s"}`;

/** What the record's Save needs to know of one, beside the record. */
export const sourceState = <D, E>(k: SourceKind<D, E>) => {
  const edited = (s: Source<D, E>) => {
    if (!s.edit || !s.data) return false;
    const read = k.editOf(s.data);
    return !!read && !k.same(s.edit, read);
  };
  const dirty = (s: Source<D, E> | undefined): s is Source<D, E> => !!s && (s.isNew || s.choice === true || edited(s));
  const others = (s: Source<D, E>, me: Me) => (s.data ? k.users(s.data) : []).filter(([w, e]) => !(w === me.kind && e === me.id));
  /** Changed, and others use it too. */
  const sharedChanged = (s: Source<D, E>, me: Me) => !s.isNew && dirty(s) && others(s, me).length > 0;
  /** Saved as a new one (a new id the record then names). */
  const copy = (s: Source<D, E>) => s.isNew || s.choice === true;
  return { edited, dirty, others, sharedChanged, copy };
};

/** "Shared…": every one by its words; picking one points the record at it. `onOpen` is told
 *  when the menu opens (to read the list then). */
export function SharedPicker(p: { noun: string; lookup: Lookup; current: number; on: boolean; onOpen?(): void; onPick(id: number): void }) {
  const [open, setOpen] = useState(false);
  const [q, setQ] = useState("");
  const ref = useRef<HTMLButtonElement>(null);
  const found = useMemo(() => (open ? p.lookup.search(q, 0, 80).filter(([id]) => id !== p.current) : []), [open, q, p.lookup, p.current]);
  return (
    <>
      <button
        ref={ref}
        className={"tab" + (p.on ? " on" : "")}
        title={`Use a ${p.noun} others use too (a change to it reaches them all)`}
        onClick={() => {
          if (!open) p.onOpen?.();
          setOpen((x) => !x);
        }}
      >
        Shared… ⏷
      </button>
      {open && (
        <Popover anchor={ref} onClose={() => setOpen(false)} className="menu" width={340}>
          <SearchBox autoFocus value={q} onChange={setQ} />
          <div className="menu-list scroll">
            {found.map(([id, text]) => (
              <div
                key={id}
                className="menu-item"
                onClick={() => {
                  p.onPick(id);
                  setOpen(false);
                }}
              >
                {`${text} · #${id}`}
              </div>
            ))}
            {found.length === 0 && <div className="weak menu-note">None found</div>}
          </div>
        </Popover>
      )}
    </>
  );
}

/** One shared thing in a box: reading it, changing it (asking first when others use it),
 *  starting one, letting go of it, and the box's Custom │ Shared… header. */
export function useSource<D, E>(
  k: SourceKind<D, E>,
  p: {
    c: Ctx<any>;
    me: Me;
    /** The record's name ("Just for <Name>"). */
    name: string;
    /** The id the record names now (0: none). */
    current: number;
    /** Point the record at another (0: none). */
    setColumn(id: number): void;
  },
) {
  const { c, current } = p;
  const st = sourceState(k);
  const keptKey = `${k.side}Kept`;
  const s: Source<D, E> | undefined = c.side[k.side];
  const set = (fn: (s: Source<D, E> | undefined) => Source<D, E> | undefined) => c.setSide(k.side, fn);

  // Read the one the record names, whenever that changes.
  const wantLoad = current !== 0 && !(s && !s.isNew && s.id === current);
  const reset = s && (s.isNew ? current !== 0 : current === 0 && s.id !== 0);
  useEffect(() => {
    if (reset) set(() => undefined);
    else if (wantLoad) {
      set(() => ({ id: current, data: null, edit: null, isNew: false, choice: null }));
      k.load(current).then(
        (data) => set((old) => (old && old.id === current && !old.isNew && !old.data ? { ...old, data, edit: k.editOf(data) } : old)),
        (e: Error) => notify(`Reading ${k.noun} ${current}: ${e.message}`),
      );
    }
  }, [wantLoad, reset, current]); // eslint-disable-line react-hooks/exhaustive-deps
  useReading(wantLoad || (!!s && !s.isNew && s.id === current && !s.data));

  const none = current === 0 && !s?.isNew;
  const reading = !none && (!s || (!s.isNew && !s.data));
  const edit = none || reading ? null : (s?.edit ?? null);
  const o = s && !none ? st.others(s, p.me) : [];
  const names = o.slice(0, 12).map(([w, e, n]) => `${n} (${w} ${e})`);
  if (o.length > 12) names.push(`and ${o.length - 12} more`);
  const isShared = !!s && !s.isNew && o.length > 0 && s.choice !== true;

  /** Asks first when it is shared and nothing was picked yet; false = cancelled. */
  const mayChange = async () => {
    if (!s || s.isNew || o.length === 0 || s.choice !== null) return true;
    const pick = await ask({
      title: `Change a shared ${k.noun}?`,
      body: (
        <span title={names.join("\n")}>
          {`${k.noun[0].toUpperCase()}${k.noun.slice(1)} ${s.id} is shared with ${othersText(o.length)}. A change here changes it for ${o.length === 1 ? "it" : "all of them"} too.`}
        </span>
      ),
      esc: "cancel",
      buttons: [
        { key: "all", label: `Change it for all ${o.length + 1}`, submit: true },
        { key: "own", label: `Just for ${p.name}`, hover: `Save makes a new ${k.noun} that only this one uses` },
        { key: "cancel", label: "Cancel", hover: "The change isn't made" },
      ],
    });
    if (pick === "cancel") return false;
    set((old) => old && { ...old, choice: pick === "own" });
    return true;
  };

  /** Change its contents (asking first when others use it). */
  const change = async (fn: (e: E) => void) => {
    if (!(await mayChange())) return;
    set((old) => {
      if (!old?.edit) return old;
      const e = structuredClone(old.edit);
      fn(e);
      return { ...old, edit: e };
    });
  };
  /** Start a new one with these contents (made on Save). */
  const start = (e: E) => set(() => ({ id: 0, data: null, edit: e, isNew: true, choice: null }));
  /** The record names none any more (a shared one stays as it is for the others). */
  const letGo = () => {
    set(() => undefined);
    p.setColumn(0);
  };
  // Shared… picked another: its own (with parts or edits) is set aside for Custom.
  const pickShared = (id: number) => {
    if (s && !isShared && (s.isNew || (s.edit && k.count(s.edit) > 0) || st.edited(s))) c.setSide(keptKey, () => s);
    p.setColumn(id);
  };
  // Custom on a shared one: its own from before, as it was; else take the shared one's parts
  // along (a new one on Save) or start with none.
  const toCustom = async () => {
    const kept: Source<D, E> | undefined = c.side[keptKey];
    if (kept) {
      p.setColumn(kept.isNew ? 0 : kept.id);
      set(() => kept);
      c.setSide(keptKey, () => undefined);
      return;
    }
    const n = edit ? k.count(edit) : 0;
    if (n === 0) return set((old) => old && { ...old, choice: true });
    const parts = n === 1 ? k.part[0] : `${n} ${k.part[1]}`;
    const pick = await ask({
      title: `Its own ${k.noun}`,
      body: `${p.name} shares ${k.noun} ${current} with ${othersText(o.length)}. Take its ${parts} along?`,
      esc: "cancel",
      buttons: [
        { key: "copy", label: `Take its ${parts}`, submit: true, hover: `Save makes a new ${k.noun} just for ${p.name}; the others keep the shared one` },
        { key: "empty", label: "Start empty", hover: `${p.name} gets no ${k.noun}` },
        { key: "cancel", label: "Cancel", hover: "Keep sharing" },
      ],
    });
    if (pick === "copy") set((old) => old && { ...old, choice: true });
    else if (pick === "empty") letGo();
  };

  /** The box's header: Custom │ Shared…, how it is shared, its id with 📋, then `notes`. */
  const header = (shared: { lookup: Lookup; onOpen?(): void }, notes?: ReactNode) => (
    <span className="row">
      <button className={"tab" + (isShared ? "" : " on")} title={`Its own ${k.noun}: only this one uses it`} onClick={() => isShared && void toCustom()}>
        Custom
      </button>
      <SharedPicker noun={k.noun} lookup={shared.lookup} current={current} on={isShared} onOpen={shared.onOpen} onPick={pickShared} />
      {s && !s.isNew && o.length > 0 && s.choice === true && (
        <>
          <span className="weak">{`a new ${k.noun} just for ${p.name} is made on Save`}</span>
          <button
            className="small"
            title={`Keep using the ${k.noun} shared with ${othersText(o.length)}`}
            onClick={() => set((old) => old && { ...old, choice: st.edited(old) ? false : null })}
          >
            Keep sharing
          </button>
        </>
      )}
      {isShared &&
        (s!.choice === false && st.edited(s!) ? (
          <span className="amber" title={names.join("\n")}>{`Changes it for ${othersText(o.length)} too`}</span>
        ) : (
          <span className="weak" title={names.join("\n")}>{`Shared with ${othersText(o.length)}`}</span>
        ))}
      {s?.isNew && <span className="weak">{`a new ${k.noun}, made on Save`}</span>}
      {current !== 0 && (
        <>
          <span className="mono weak">#{current}</span>
          <Copy text={String(current)} />
        </>
      )}
      {notes}
    </span>
  );

  return { s, edit, none, reading, change, start, letGo, header };
}
