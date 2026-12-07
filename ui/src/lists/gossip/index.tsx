// A gossip menu edited in place (a creature's, a quest giver's or a goober's): what it says
// when talked to (greeting texts, each with its condition and its variants), the lines a
// player can click (options), and their translations. Read beside the record and saved with
// it, like its loot (lists/attached.tsx holds the shared machinery: Custom │ Shared…, the
// shared question, nested lists, the save).
//
//   attachments: [listsAttachment("object")]
//   <GossipBox h={host} column="data3" row={row} setColumn={…} />
//
// The words are broadcast_text rows (male text, optional female text), shown through npc_text
// (up to 8 variants with a chance each) for greetings, or named by an option's
// option_broadcast_text. They're edited in place: words used elsewhere say so in amber and
// offer "Make its own copy" (a new id, used only here). New options get plain words
// (option_text). An option that opens another menu has ⏵: that menu opens in the same box
// ("Menu 1 › Menu 42", ⏴ Back), edited in place too and saved with the record.
//
// This file is the box itself; the rest of the folder is what it is made of: shared.tsx (a
// menu's tables and the changes made to their rows), greetings.tsx, options.tsx and
// translations.tsx (the box's three parts).

import { ReactNode, useEffect } from "react";
import { int, RecordData, Row, rows } from "../../data/record";
import { Copy, Help } from "../../kit/basics";
import { Att, changed, editNested, editTop, Host, key, ListWaiting, loadNested, nestOthers, sideOf, SourceHeader, update, usersText, useTopList } from "../attached";
import { Greetings } from "./greetings";
import { Options } from "./options";
import { addGreeting, addOption, Edit, GOSSIP_HELP, GossipInfo, KIND, MENU, OPTIONS, reserve } from "./shared";
import { Translations } from "./translations";

/** The record's gossip menu (named by its `column`), and the menus its options open, stepped
 *  into in the same box. With none yet, an empty one of its own to fill. */
export function GossipBox(p: { h: Host; column: string; row: Row; setColumn(id: number): void }) {
  const { h } = p;
  const current = Math.max(0, int(p.row, p.column));
  const s0 = sideOf(h.c);
  // The menus stepped into, each read inside the one before.
  const rootNow = s0.lists.find((x) => x.loaded.kind === KIND)?.loaded.id ?? 0;
  const trail = s0.trail;
  const missing = trail.findIndex((m) => !s0.nested.some((n) => n.loaded.kind === KIND && n.loaded.id === m));
  const missingId = missing >= 0 ? trail[missing] : null;
  const missingReading = missingId !== null && s0.reading.some((r) => r.slice(2) === key(KIND, missingId));
  const { s, a, failed } = useTopList(h, KIND, current, missingId !== null && !s0.reading.includes(`x:${key(KIND, missingId)}`));
  useEffect(() => {
    if (!a || missingId === null || missingReading) return;
    loadNested(h.c.setSide, KIND, missingId, [KIND, missing === 0 ? rootNow : trail[missing - 1]]);
  }, [a, missingId, missingReading]); // eslint-disable-line react-hooks/exhaustive-deps

  if (!a) return <ListWaiting title="Menu" failed={failed} />;
  const root = a.loaded.id;

  const here = trail.length > 0 ? trail[trail.length - 1] : null;
  const nest = here === null ? null : s.nested.find((n) => n.loaded.kind === KIND && n.loaded.id === here) ?? null;
  const shown: Att | null = here === null ? a : nest;
  const edit = (fn: (d: RecordData) => void) =>
    here === null ? editTop(h, KIND, "Menu", fn) : editNested(h, KIND, here, `Menu ${here}`, fn);
  const setTrail = (t: number[]) => update(h.c.setSide, (st) => ({ ...st, trail: t }));
  const open = (m: number) => {
    const at = here ?? root;
    if (m !== at && m !== root && !trail.includes(m)) setTrail([...trail, m]);
  };

  // Header: Custom │ Shared… on the record's own menu; the path and ⏴ Back inside it.
  let header: ReactNode;
  if (here === null) {
    header = (
      <SourceHeader
        h={h}
        kind={KIND}
        a={a}
        current={current}
        what="menu"
        onPick={(id) => {
          update(h.c.setSide, (st) => ({ ...st, trail: [], lists: st.lists.filter((x) => x.loaded.kind !== KIND) }));
          p.setColumn(id);
        }}
      />
    );
  } else {
    const o = nest ? nestOthers(nest) : [];
    const [nShort, nHover] = usersText(o);
    header = (
      <span className="row">
        <button className="small" title="Back to the menu before" onClick={() => setTrail(trail.slice(0, -1))}>
          ⏴ Back
        </button>
        <span className="weak">{[root, ...trail].map((m) => `Menu ${m}`).join(" › ")}</span>
        <Copy text={String(here)} />
        {nest?.choice === "own" ? (
          <>
            <span className="weak">{`a copy just for ${h.name} is made on Save`}</span>
            <button
              className="small"
              onClick={() =>
                update(h.c.setSide, (st) => ({
                  ...st,
                  nested: st.nested.map((x) => (x === nest ? { ...x, choice: changed(x) ? "all" : "undecided" } : x)),
                }))
              }
            >
              Keep sharing
            </button>
          </>
        ) : (
          nest &&
          o.length > 0 && (
            <span className={changed(nest) ? "amber" : "weak"} title={nHover}>
              {changed(nest) ? `Changes it for ${nShort} too` : `Shared with ${nShort}`}
            </span>
          )
        )}
      </span>
    );
  }

  return (
    <div className="listbox" data-field="Gossip">
      <div className="lb-head">
        <span className="strong">Menu</span>
        <Help text={GOSSIP_HELP} />
        <span className="grow" />
        {header}
      </div>
      {shown?.loaded.gossip ? (
        <Menu h={h} a={shown} info={shown.loaded.gossip as GossipInfo} edit={edit} open={open} />
      ) : (
        <div className="weak lb-empty">{here !== null && s.reading.includes(`x:${key(KIND, here)}`) ? "The menu couldn't be read" : "Reading the menu…"}</div>
      )}
    </div>
  );
}

/** One menu: greetings, options, translations. */
function Menu(p: { h: Host; a: Att; info: GossipInfo; edit: Edit; open(m: number): void }) {
  const { h, a, info, edit } = p;
  const d = a.edit;
  const id = a.loaded.id;
  const empty = [MENU, OPTIONS].every((t) => rows(d, t).length === 0);
  if (empty) {
    return (
      <div className="gossip-body">
        <span className="weak">Empty</span>
        <span className="row">
          <button
            className="small"
            title={'"Greetings, $N." and an option that closes the window'}
            onClick={() => {
              const ids = reserve(h, info, 1, 1);
              void edit((x) => {
                addGreeting(x, id, ids.text, ids.broadcast, "Greetings, $N.");
                addOption(x, id, "Goodbye.");
              });
            }}
          >
            + Add a greeting and a Goodbye
          </button>
        </span>
      </div>
    );
  }
  return (
    <div className="gossip-body">
      <Greetings h={h} d={d} id={id} info={info} edit={edit} />
      <Options h={h} d={d} id={id} info={info} edit={edit} open={p.open} />
      <Translations d={d} edit={edit} />
    </div>
  );
}
