// A gossip menu edited in place (a quest giver's or goober's now, a creature's next): what it
// says when talked to (greeting texts, each with its condition and its variants), the lines a
// player can click (options), and their translations. Read beside the record and saved with
// it, like its loot (lists/loot.tsx holds the shared machinery: Custom │ Shared…, the shared
// question, nested lists, the save).
//
//   attachments: [listsAttachment("object")]
//   <GossipBox h={host} column="data3" row={row} setColumn={…} />
//
// The words are broadcast_text rows (male text, optional female text), shown through npc_text
// (up to 8 variants with a chance each) for greetings, or named by an option's
// option_broadcast_text. They're edited in place (Jacob's choice A): words used elsewhere say
// so in amber and offer "Make its own copy" (a new id, used only here). New options get plain
// words (option_text). An option that opens another menu has ⏵: that menu opens in the same box
// ("Menu 1 › Menu 42", ⏴ Back), edited in place too and saved with the record.

import { ReactNode, useEffect, useState } from "react";
import { float, int, newRow, RecordData, Row, rows, rowsMut, setFloat, setInt, setText, text } from "../data/record";
import { LANGS } from "../data/locales";
import { Copy, Help } from "../kit/basics";
import { Choice, NumberBox, Option, TextArea, TextBox } from "../kit/boxes";
import { Col, ListBox } from "../kit/layout";
import {
  Att,
  changed,
  editNested,
  editTop,
  Host,
  key,
  kindBlockers,
  ListsSide,
  ListWaiting,
  loadNested,
  nestOthers,
  sideOf,
  SourceHeader,
  update,
  usersText,
  useTopList,
} from "./loot";

const KIND = "gossip";
const MENU = "gossip_menu";
const OPTIONS = "gossip_menu_option";
const OPTION_LOCALES = "locales_gossip_menu_option";
const NPC_TEXT = "npc_text";
const BROADCAST = "broadcast_text";
const BROADCAST_LOCALES = "locales_broadcast_text";
const VARIANTS = 8;

/** What forge reads about a menu besides its rows (src/web/lists.rs `gossip_json`). */
export type GossipInfo = {
  conditions: Record<string, string>;
  scripts: Record<string, string[]>;
  text_others: Record<string, number[]>;
  broadcast_others: Record<string, number>;
  poi: Record<string, string>;
  next_text: number;
  next_broadcast: number;
  /** Option icons: [value, name]. */
  icons: [number, string][];
  /** What an option does: [option_id, name, the npc_flags it needs, its usual icon]. */
  actions: [number, string, number, number][];
  /** The services an option can need: [npc_flags bit, name]. */
  npc_flags: [number, string][];
};

export const GOSSIP_HELP =
  "What it says when talked to (gossip_menu, gossip_menu_option): its greeting texts and the options under them. An option that opens another menu has ⏵: it opens that menu here (⏴ Back returns). Custom = its own menu; Shared… = a menu others show too (a change then asks whether it's for all of them or just this one). A menu another menu opens may be shared too: its first change asks the same.";

// ── The rows ────────────────────────────────────────────────────────────────────────────

const btRow = (d: RecordData, b: number) => rows(d, BROADCAST).find((r) => int(r, "entry") === b);
const textRow = (d: RecordData, t: number) => rows(d, NPC_TEXT).find((r) => int(r, "ID") === t);

/** How many places in this menu's rows show broadcast text `b`. */
function refsHere(d: RecordData, b: number): number {
  let n = 0;
  for (const r of rows(d, NPC_TEXT)) for (let k = 0; k < VARIANTS; k++) if (int(r, `BroadcastTextID${k}`) === b) n++;
  for (const r of rows(d, OPTIONS)) n += Number(int(r, "option_broadcast_text") === b) + Number(int(r, "box_broadcast_text") === b);
  return n;
}

/** How many other places show broadcast text `b` (elsewhere in the world, or twice here). */
const elsewhere = (d: RecordData, info: GossipInfo, b: number) => (info.broadcast_others[b] ?? 0) + Math.max(0, refsHere(d, b) - 1);

/** Broadcast text `b`'s rows go when nothing shows it any more (here or elsewhere). */
function dropIfUnused(d: RecordData, info: GossipInfo, b: number) {
  if (b <= 0 || refsHere(d, b) > 0 || (info.broadcast_others[b] ?? 0) > 0) return;
  for (const t of [BROADCAST, BROADCAST_LOCALES]) {
    const list = rowsMut(d, t);
    list.splice(0, list.length, ...list.filter((r) => int(r, "entry") !== b));
  }
}

function newBroadcast(d: RecordData, b: number, male: string): boolean {
  const r = newRow(d, BROADCAST, { entry: b });
  if (!r) return false;
  setText(r, "male_text", male);
  rowsMut(d, BROADCAST).push(r);
  return true;
}

/** A copy of broadcast text `b` (and its translations) as `to`. */
function copyBroadcast(d: RecordData, b: number, to: number) {
  const r = btRow(d, b);
  if (!r) return;
  const c = structuredClone(r);
  setInt(c, "entry", to);
  rowsMut(d, BROADCAST).push(c);
  const l = rows(d, BROADCAST_LOCALES).find((x) => int(x, "entry") === b);
  if (l) {
    const lc = structuredClone(l);
    setInt(lc, "entry", to);
    rowsMut(d, BROADCAST_LOCALES).push(lc);
  }
}

/** A greeting: npc_text `t` with one new broadcast text `b`, shown by menu `id`. */
function addGreeting(d: RecordData, id: number, t: number, b: number, words: string) {
  const nt = newRow(d, NPC_TEXT, { ID: t });
  const menu = newRow(d, MENU, { entry: id, text_id: t, condition_id: 0 });
  if (!nt || !menu || !newBroadcast(d, b, words)) return;
  setInt(nt, "BroadcastTextID0", b);
  setFloat(nt, "Probability0", 1);
  rowsMut(d, NPC_TEXT).push(nt);
  rowsMut(d, MENU).push(menu);
}

/** An option with plain words that closes the window. */
function addOption(d: RecordData, id: number, words: string) {
  const next = rows(d, OPTIONS).reduce((m, r) => Math.max(m, int(r, "id") + 1), 0);
  const r = newRow(d, OPTIONS, { menu_id: id, id: next, option_icon: 0, option_id: 1, npc_option_npcflag: 1, action_menu_id: -1 });
  if (!r) return;
  setText(r, "option_text", words);
  rowsMut(d, OPTIONS).push(r);
}

/** The broadcast texts the menu's greetings and options show. */
function broadcastIds(d: RecordData): number[] {
  const out: number[] = [];
  const add = (b: number) => b > 0 && !out.includes(b) && out.push(b);
  for (const r of rows(d, NPC_TEXT)) for (let k = 0; k < VARIANTS; k++) add(int(r, `BroadcastTextID${k}`));
  for (const r of rows(d, OPTIONS)) {
    add(int(r, "option_broadcast_text"));
    add(int(r, "box_broadcast_text"));
  }
  return out;
}

kindBlockers.set(KIND, (d) =>
  rows(d, OPTIONS).some((r) => int(r, "option_broadcast_text") === 0 && text(r, "option_text").trim() === "") ? "Give every option a text" : null,
);

/** New text ids, handed out before Save (one counter for every menu of the save). */
function reserve(h: Host, info: GossipInfo, texts: number, broadcasts: number): { text: number; broadcast: number } {
  const s = sideOf(h.c);
  const a = {
    text: Math.max(s.alloc?.text ?? 0, info.next_text),
    broadcast: Math.max(s.alloc?.broadcast ?? 0, info.next_broadcast),
  };
  update(h.c.setSide, (st: ListsSide) => ({ ...st, alloc: { text: a.text + texts, broadcast: a.broadcast + broadcasts } }));
  return a;
}

// ── The box ─────────────────────────────────────────────────────────────────────────────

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


type Edit = (fn: (d: RecordData) => void) => Promise<boolean>;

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

// ── Greetings ───────────────────────────────────────────────────────────────────────────

function conditionText(info: GossipInfo, c: number) {
  if (c === 0) return null;
  return <span className="weak">{info.conditions[c] ?? "(described after Save)"}</span>;
}

function scriptText(info: GossipInfo, s: number, what: string) {
  if (s === 0) return null;
  const steps = info.scripts[s];
  return (
    <span className="weak" title={`gossip_scripts (read only):\n${steps ? steps.join("\n") : "No steps found"}`}>
      {`${what} script ${s}`}
    </span>
  );
}

function Greetings(p: { h: Host; d: RecordData; id: number; info: GossipInfo; edit: Edit }) {
  const { h, d, info, edit } = p;
  const menus = rows(d, MENU);
  return (
    <>
      <span className="row">
        <span className="strong">Greeting</span>
        <Help text="What it says first when a player talks to it. With several greeting texts, the one whose condition holds is shown (the highest condition id wins), else the default one (condition 0). A greeting with several variants shows one of them, picked by their chances." />
      </span>
      {menus.map((m, i) => {
        const t = Math.max(0, int(m, "text_id"));
        const cond = int(m, "condition_id");
        const others = info.text_others[t] ?? [];
        return (
          <div key={`${i}/${t}`} className="greeting">
            <span className="row wrap">
              <span className="strong">{`Greeting ${t}`}</span>
              <Copy text={String(t)} />
              <span>{cond === 0 ? "· shown by default; condition" : "· shown when condition"}</span>
              <NumberBox value={cond} min={0} max={16_777_215} onChange={(v) => void edit((x) => setInt(rowsMut(x, MENU)[i], "condition_id", v))} />
              <Help text={'Condition: a conditions id that must hold for this greeting to show; 0 = the default one. Conditions are edited elsewhere. "starts script N": a gossip_scripts id run when it shows (steps on hover, read only).'} />
              {conditionText(info, cond)}
              {scriptText(info, int(m, "script_id"), "· starts")}
              <button
                className="icon"
                title="Remove this greeting"
                onClick={() =>
                  void edit((x) => {
                    const list = rowsMut(x, MENU);
                    list.splice(i, 1);
                    const stillShown = others.length > 0 || list.some((r) => int(r, "text_id") === t);
                    if (stillShown) return;
                    const texts = rowsMut(x, NPC_TEXT);
                    const k = texts.findIndex((r) => int(r, "ID") === t);
                    if (k < 0) return;
                    const [nt] = texts.splice(k, 1);
                    for (let s = 0; s < VARIANTS; s++) dropIfUnused(x, info, int(nt, `BroadcastTextID${s}`));
                  })
                }
              >
                🗑
              </button>
            </span>
            {others.length > 0 && (
              <span className="row wrap">
                <span className="amber">{`also shown by menu ${others.slice(0, 8).join(", ")}`}</span>
                <Help text="Other menus show this greeting too: an edit to its words changes them there as well. Make its own copy gives this menu the same greeting under a new id." />
                <button
                  className="small"
                  title="This greeting under a new id, shown only here"
                  onClick={() => {
                    const ids = reserve(h, info, 1, 0);
                    void edit((x) => {
                      const nt = textRow(x, t);
                      if (!nt) return;
                      const c = structuredClone(nt);
                      setInt(c, "ID", ids.text);
                      rowsMut(x, NPC_TEXT).push(c);
                      setInt(rowsMut(x, MENU)[i], "text_id", ids.text);
                    });
                  }}
                >
                  Make its own copy
                </button>
              </span>
            )}
            <Variants h={h} d={d} t={t} info={info} edit={edit} />
          </div>
        );
      })}
      <span className="row">
        <button
          className="small"
          title="Another text, shown when its condition holds (set it after adding)"
          onClick={() => {
            const ids = reserve(h, info, 1, 1);
            void edit((x) => addGreeting(x, p.id, ids.text, ids.broadcast, ""));
          }}
        >
          + Add greeting text
        </button>
      </span>
    </>
  );
}

/** A greeting's variants (up to 8; the game picks one by chance). */
function Variants(p: { h: Host; d: RecordData; t: number; info: GossipInfo; edit: Edit }) {
  const { h, d, t, info, edit } = p;
  const nt = textRow(d, t);
  if (!nt) return <span className="red">{`Greeting ${t} is missing from npc_text`}</span>;
  const withText = (fn: (r: Row) => void) =>
    edit((x) => {
      const r = rowsMut(x, NPC_TEXT).find((y) => int(y, "ID") === t);
      if (r) fn(r);
    });
  const slots = [...Array(VARIANTS).keys()].filter((s) => int(nt, `BroadcastTextID${s}`) !== 0);
  const many = slots.length > 1;
  const free = [...Array(VARIANTS).keys()].find((s) => int(nt, `BroadcastTextID${s}`) === 0);
  return (
    <>
      {slots.map((s, n) => {
        const b = Math.max(0, int(nt, `BroadcastTextID${s}`));
        const words = (
          <Words
            h={h}
            d={d}
            b={b}
            info={info}
            edit={edit}
            onCopy={(to) => void withText((r) => setInt(r, `BroadcastTextID${s}`, to))}
          />
        );
        if (!many) return <div key={s}>{words}</div>;
        return (
          <div key={s} className={n > 0 ? "variant" : "col"}>
            <span className="row">
              <span className="strong">{`Variant ${n + 1}`}</span>
              <span>chance</span>
              <Help text="How likely this variant is to be the one shown, against the others' chances." />
              <NumberBox
                decimal
                width={60}
                value={float(nt, `Probability${s}`)}
                min={0}
                max={100}
                onChange={(v) => void withText((r) => setFloat(r, `Probability${s}`, v))}
              />
              <button
                className="icon"
                title="Remove this variant"
                onClick={() =>
                  void edit((x) => {
                    const r = rowsMut(x, NPC_TEXT).find((y) => int(y, "ID") === t);
                    if (!r) return;
                    setInt(r, `BroadcastTextID${s}`, 0);
                    setFloat(r, `Probability${s}`, 0);
                    dropIfUnused(x, info, b);
                  })
                }
              >
                🗑
              </button>
            </span>
            {words}
          </div>
        );
      })}
      {free !== undefined && (
        <span className="row">
          <button
            className="small"
            title="Other words for the same greeting; the game picks one by chance"
            onClick={() => {
              const ids = reserve(h, info, 0, 1);
              void edit((x) => {
                const r = rowsMut(x, NPC_TEXT).find((y) => int(y, "ID") === t);
                if (!r || !newBroadcast(x, ids.broadcast, "")) return;
                setInt(r, `BroadcastTextID${free}`, ids.broadcast);
                setFloat(r, `Probability${free}`, 1);
              });
            }}
          >
            + Add variant
          </button>
        </span>
      )}
    </>
  );
}

/** A broadcast text's words: the text (as many lines as it needs), the female players' text
 *  when it differs, and a note when it's used elsewhere ("Make its own copy"). */
function Words(p: { h: Host; d: RecordData; b: number; info: GossipInfo; edit: Edit; onCopy(to: number): void }) {
  const { h, d, b, info, edit } = p;
  const [asked, setAsked] = useState(false);
  const r = btRow(d, b);
  if (!r) return <span className="red">{`Text ${b} is missing from broadcast_text`}</span>;
  const male = text(r, "male_text");
  const female = text(r, "female_text");
  const same = female === "" || female === male;
  const n = elsewhere(d, info, b);
  const withRow = (fn: (x: Row) => void) =>
    edit((x) => {
      const y = rowsMut(x, BROADCAST).find((z) => int(z, "entry") === b);
      if (y) fn(y);
    });
  return (
    <div className="col" style={{ alignItems: "stretch" }}>
      <span className="row wrap">
        <span className="weak">{`text ${b}`}</span>
        <Copy text={String(b)} />
        {n > 0 && (
          <>
            <span className="amber">{n === 1 ? "also used in 1 other place" : `also used in ${n} other places`}</span>
            <Help text="These words are also used elsewhere (other menus, scripts' lines): an edit changes them there too. Make its own copy gives this place the same words under a new id." />
            <button
              className="small"
              title="The same words under a new id, used only here"
              onClick={() => {
                const ids = reserve(h, info, 0, 1);
                void edit((x) => copyBroadcast(x, b, ids.broadcast)).then((done) => done && p.onCopy(ids.broadcast));
              }}
            >
              Make its own copy
            </button>
          </>
        )}
      </span>
      <TextArea
        value={male}
        rows={1}
        onChange={(v) =>
          void withRow((x) => {
            setText(x, "male_text", v);
            // Female text the same as the male (or none): it follows the male text.
            if (same && female !== "") setText(x, "female_text", v);
          })
        }
      />
      {!same || asked ? (
        <>
          <span className="weak">For female players:</span>
          <TextArea value={female} rows={1} onChange={(v) => void withRow((x) => setText(x, "female_text", v))} />
        </>
      ) : (
        <span className="row">
          <button
            className="small"
            title={'Some lines change with the player\'s gender ("sir" / "madam")'}
            onClick={() => void withRow((x) => setText(x, "female_text", male)).then((done) => done && setAsked(true))}
          >
            + Add words for female players
          </button>
        </span>
      )}
    </div>
  );
}

// ── Options ─────────────────────────────────────────────────────────────────────────────

const OPTION_COLUMNS: Col[] = [
  { heading: "Icon", help: "The small picture before the line (a speech bubble, a bag, a book …)." },
  { heading: "Text", help: 'The line the player clicks. "text N" under it: its words are broadcast text N, edited in place.', fill: true },
  {
    heading: "Does",
    help: 'What clicking it does: talk (then opens another menu, closes the window, or stays), or one of the services (vendor, trainer, flight master …). Picking one sets the service it needs and its usual icon. ⏵ opens the menu it leads to, here. "marks map point": puts a flag on the player\'s map (points_of_interest); "runs script N": a gossip_scripts id (steps on hover).',
  },
  {
    heading: "Shown only if",
    help: '"it\'s a …": the creature needs that service (Interactions › NPC flags) for the line to show. Condition: a conditions id that must hold too; 0 = none (conditions are edited elsewhere).',
  },
];

const THEN: Option[] = [
  { value: 0, label: "then opens menu" },
  { value: 1, label: "then closes the window" },
  { value: 2, label: "then stays on this menu" },
];

function Options(p: { h: Host; d: RecordData; id: number; info: GossipInfo; edit: Edit; open(m: number): void }) {
  const { h, d, info, edit } = p;
  const list = rows(d, OPTIONS);
  const setOpt = (i: number, fn: (r: Row) => void) =>
    edit((x) => {
      const r = rowsMut(x, OPTIONS)[i];
      if (r) fn(r);
    });
  const icons: Option[] = info.icons.map(([value, label]) => ({ value, label }));
  const cells = list.map((r, i): ReactNode[] => {
    const b = Math.max(0, int(r, "option_broadcast_text"));
    const kind = int(r, "option_id");
    const known = info.actions.some((x) => x[0] === kind);
    const actions: Option[] = [
      ...info.actions.map(([value, label]) => ({ value, label })),
      ...(known ? [] : [{ value: kind, label: `type ${kind}` }]),
    ];
    const menu = int(r, "action_menu_id");
    const then = menu > 0 ? 0 : menu < 0 ? 1 : 2;
    const flag = int(r, "npc_option_npcflag");
    const needs = info.npc_flags.filter(([bit]) => (flag & bit) !== 0).map(([, n]) => n);
    const poi = int(r, "action_poi_id");
    const bt = b !== 0 ? btRow(d, b) : undefined;
    const n = b !== 0 ? elsewhere(d, info, b) : 0;
    return [
      <Choice key="i" width={100} value={int(r, "option_icon")} options={icons} onChange={(v) => void setOpt(i, (x) => setInt(x, "option_icon", v))} />,
      <span className="col" key="t" style={{ alignItems: "stretch", flex: 1, minWidth: 0 }}>
        {b === 0 ? (
          <TextBox value={text(r, "option_text")} onChange={(v) => void setOpt(i, (x) => setText(x, "option_text", v))} />
        ) : bt ? (
          <>
            <TextBox
              value={text(bt, "male_text")}
              onChange={(v) =>
                void edit((x) => {
                  const y = rowsMut(x, BROADCAST).find((z) => int(z, "entry") === b);
                  if (!y) return;
                  const follows = text(y, "female_text") === text(y, "male_text");
                  setText(y, "male_text", v);
                  if (follows) setText(y, "female_text", v);
                })
              }
            />
            <span className="row wrap">
              <span className="weak">{`text ${b}`}</span>
              {n > 0 && (
                <>
                  <span className="amber">{`used in ${n} other place${n === 1 ? "" : "s"}`}</span>
                  <Help text="These words are also used elsewhere: an edit changes them there too. Make its own copy gives this option the same words under a new id." />
                  <button
                    className="small"
                    title="The same words under a new id, used only here"
                    onClick={() => {
                      const ids = reserve(h, info, 0, 1);
                      void edit((x) => {
                        copyBroadcast(x, b, ids.broadcast);
                        setInt(rowsMut(x, OPTIONS)[i], "option_broadcast_text", ids.broadcast);
                      });
                    }}
                  >
                    Make its own copy
                  </button>
                </>
              )}
            </span>
          </>
        ) : (
          <span className="red">{`text ${b} is missing`}</span>
        )}
      </span>,
      <span className="col" key="d">
        <Choice
          value={kind}
          options={actions}
          onChange={(v) => {
            const a = info.actions.find((x) => x[0] === v);
            if (!a || v === kind) return;
            void setOpt(i, (x) => {
              setInt(x, "option_id", a[0]);
              setInt(x, "npc_option_npcflag", a[2]);
              setInt(x, "option_icon", a[3]);
              if (a[0] !== 1 && int(x, "action_menu_id") < 0) setInt(x, "action_menu_id", 0);
            });
          }}
        />
        {kind === 1 && <Choice value={then} options={THEN} onChange={(v) => v !== then && void setOpt(i, (x) => setInt(x, "action_menu_id", [1, -1, 0][v]))} />}
        {kind === 1 && menu > 0 && (
          <span className="row">
            <NumberBox value={menu} min={1} max={8_388_607} onChange={(v) => void setOpt(i, (x) => setInt(x, "action_menu_id", v))} />
            <button className="small" title={`Open menu ${menu} here (⏴ Back returns)`} onClick={() => p.open(menu)}>
              ⏵
            </button>
          </span>
        )}
        {poi !== 0 && <span className="weak">{`marks map point ${poi} ${info.poi[poi] ?? ""}`}</span>}
        {scriptText(info, int(r, "action_script_id"), "runs")}
      </span>,
      <span className="col" key="s">
        {needs.length > 0 && <span className="weak">{`it's a ${needs.join(" or ")}`}</span>}
        <span className="row">
          condition
          <NumberBox value={int(r, "condition_id")} min={0} max={16_777_215} onChange={(v) => void setOpt(i, (x) => setInt(x, "condition_id", v))} />
        </span>
        {conditionText(info, int(r, "condition_id"))}
      </span>,
    ];
  });
  return (
    <ListBox
      title="Options"
      help="The lines a player can click, in this order. Each shows only when it has the service it needs (and its condition holds). + adds one that closes the window; - removes the picked one."
      columns={OPTION_COLUMNS}
      rows={cells}
      empty="No options: only the greeting shows"
      addHover="Add a line that closes the window"
      onAdd={() => void edit((x) => addOption(x, p.id, ""))}
      onRemove={(is) =>
        void edit((x) => {
          for (const i of is) {
            const [r] = rowsMut(x, OPTIONS).splice(i, 1);
            if (!r) continue;
            const oid = int(r, "id");
            const l = rowsMut(x, OPTION_LOCALES);
            l.splice(0, l.length, ...l.filter((y) => int(y, "id") !== oid));
            dropIfUnused(x, info, int(r, "option_broadcast_text"));
            dropIfUnused(x, info, int(r, "box_broadcast_text"));
          }
        })
      }
    />
  );
}

// ── Translations ────────────────────────────────────────────────────────────────────────

/** Every English text (greetings, options) with a box for its words in the picked language;
 *  a locales row is made once something is typed. */
function Translations(p: { d: RecordData; edit: Edit }) {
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
