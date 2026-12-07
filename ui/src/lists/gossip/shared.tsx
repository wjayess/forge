// What every part of the gossip box uses: a menu's tables, what forge reads beside them, the
// changes the box makes to their rows (a new greeting or option, words copied to be its own,
// texts nothing shows any more dropped), and what stands beside a condition and a script.

import { int, newRow, RecordData, rows, rowsMut, setFloat, setInt, setText, text } from "../../data/record";
import { Host, kindBlockers, ListsSide, sideOf, update } from "../attached";

export const KIND = "gossip";
export const MENU = "gossip_menu";
export const OPTIONS = "gossip_menu_option";
export const OPTION_LOCALES = "locales_gossip_menu_option";
export const NPC_TEXT = "npc_text";
export const BROADCAST = "broadcast_text";
export const BROADCAST_LOCALES = "locales_broadcast_text";
export const VARIANTS = 8;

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

export const btRow = (d: RecordData, b: number) => rows(d, BROADCAST).find((r) => int(r, "entry") === b);
export const textRow = (d: RecordData, t: number) => rows(d, NPC_TEXT).find((r) => int(r, "ID") === t);

/** How many places in this menu's rows show broadcast text `b`. */
function refsHere(d: RecordData, b: number): number {
  let n = 0;
  for (const r of rows(d, NPC_TEXT)) for (let k = 0; k < VARIANTS; k++) if (int(r, `BroadcastTextID${k}`) === b) n++;
  for (const r of rows(d, OPTIONS)) n += Number(int(r, "option_broadcast_text") === b) + Number(int(r, "box_broadcast_text") === b);
  return n;
}

/** How many other places show broadcast text `b` (elsewhere in the world, or twice here). */
export const elsewhere = (d: RecordData, info: GossipInfo, b: number) => (info.broadcast_others[b] ?? 0) + Math.max(0, refsHere(d, b) - 1);

/** Broadcast text `b`'s rows go when nothing shows it any more (here or elsewhere). */
export function dropIfUnused(d: RecordData, info: GossipInfo, b: number) {
  if (b <= 0 || refsHere(d, b) > 0 || (info.broadcast_others[b] ?? 0) > 0) return;
  for (const t of [BROADCAST, BROADCAST_LOCALES]) {
    const list = rowsMut(d, t);
    list.splice(0, list.length, ...list.filter((r) => int(r, "entry") !== b));
  }
}

export function newBroadcast(d: RecordData, b: number, male: string): boolean {
  const r = newRow(d, BROADCAST, { entry: b });
  if (!r) return false;
  setText(r, "male_text", male);
  rowsMut(d, BROADCAST).push(r);
  return true;
}

/** A copy of broadcast text `b` (and its translations) as `to`. */
export function copyBroadcast(d: RecordData, b: number, to: number) {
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
export function addGreeting(d: RecordData, id: number, t: number, b: number, words: string) {
  const nt = newRow(d, NPC_TEXT, { ID: t });
  const menu = newRow(d, MENU, { entry: id, text_id: t, condition_id: 0 });
  if (!nt || !menu || !newBroadcast(d, b, words)) return;
  setInt(nt, "BroadcastTextID0", b);
  setFloat(nt, "Probability0", 1);
  rowsMut(d, NPC_TEXT).push(nt);
  rowsMut(d, MENU).push(menu);
}

/** An option with plain words that closes the window. */
export function addOption(d: RecordData, id: number, words: string) {
  const next = rows(d, OPTIONS).reduce((m, r) => Math.max(m, int(r, "id") + 1), 0);
  const r = newRow(d, OPTIONS, { menu_id: id, id: next, option_icon: 0, option_id: 1, npc_option_npcflag: 1, action_menu_id: -1 });
  if (!r) return;
  setText(r, "option_text", words);
  rowsMut(d, OPTIONS).push(r);
}

/** The broadcast texts the menu's greetings and options show. */
export function broadcastIds(d: RecordData): number[] {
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
export function reserve(h: Host, info: GossipInfo, texts: number, broadcasts: number): { text: number; broadcast: number } {
  const s = sideOf(h.c);
  const a = {
    text: Math.max(s.alloc?.text ?? 0, info.next_text),
    broadcast: Math.max(s.alloc?.broadcast ?? 0, info.next_broadcast),
  };
  update(h.c.setSide, (st: ListsSide) => ({ ...st, alloc: { text: a.text + texts, broadcast: a.broadcast + broadcasts } }));
  return a;
}

/** How a part of the box changes the menu's rows; resolves with whether it was changed (a
 *  shared menu asks first). */
export type Edit = (fn: (d: RecordData) => void) => Promise<boolean>;

/** What a condition checks, after its id. */
export function conditionText(info: GossipInfo, c: number) {
  if (c === 0) return null;
  return <span className="weak">{info.conditions[c] ?? "(described after Save)"}</span>;
}

/** The script a greeting or option runs, its steps on hover (read only). */
export function scriptText(info: GossipInfo, s: number, what: string) {
  if (s === 0) return null;
  const steps = info.scripts[s];
  return (
    <span className="weak" title={`gossip_scripts (read only):\n${steps ? steps.join("\n") : "No steps found"}`}>
      {`${what} script ${s}`}
    </span>
  );
}
