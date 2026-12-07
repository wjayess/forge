// ✚ New quest: a quest in six steps (Basics, Giver, Objectives, Texts, Rewards, Review).

import { ReactNode, useEffect, useRef, useState } from "react";
import { call, NEEDS_DATABASE } from "../../bridge";
import * as R from "../../data/questRewards";
import { ALLIANCE, HORDE } from "../../data/classes";
import type { WizardProps } from "../../editor/spec";
import { Help, Warn } from "../../kit/basics";
import { Choice, IdBox, Lookup, moneyText, NextFreeId, NumberBox, TextArea, TextBox, options } from "../../kit/boxes";
import { FieldRow, Label } from "../../kit/layout";
import { Col, ListBox } from "../../kit/listbox";
import { Modal, Submit } from "../../kit/windows";
import { dropLine, DROPS_NAMED, DropsCount } from "./objectives";
import { Drop, Names, State } from "./shared";

/** An entry and how many. */
type Pair = [number, number];
/** Someone who gives or takes back a quest: an NPC or a quest-giver object. */
type Who2 = { object: boolean; id: number };
const WIZARD_STEPS = ["Basics", "Giver", "Objectives", "Texts", "Rewards", "Review"];
const CODES = "\n\nCodes: $N the player's name · $C class · $R race · $G male:female; · $B line break.";

/** The quest-log line, from the objectives ("Kill 10 Kobold Vermin, then return to Marshal
 *  McBride."). */
export function suggestObjectives(kills: [string, number][], items: [string, number][], ender: string): string {
  const parts = [...kills.map(([n, k]) => `kill ${k} ${n}`), ...items.map(([n, k]) => `bring ${k} ${n}`)];
  if (parts.length === 0) return `Speak to ${ender}.`;
  let t = parts.length === 1 ? parts[0] : `${parts.slice(0, -1).join(", ")} and ${parts[parts.length - 1]}`;
  t = t[0].toUpperCase() + t.slice(1);
  return items.length > 0 ? `${t} to ${ender}.` : `${t}, then return to ${ender}.`;
}

/** Entries with a count, up to `max` (kills, items to collect, reward items). */
function PairsBox(p: {
  title: string;
  help: string;
  what: Col;
  lookup: Lookup;
  max: number;
  list: Pair[];
  set: (l: Pair[]) => void;
  /** A third column (where an item drops). */
  more?: [Col, (id: number) => ReactNode];
}) {
  const put = (i: number, k: 0 | 1, v: number) => p.set(p.list.map((x, j): Pair => (j === i ? (k === 0 ? [v, x[1]] : [x[0], v]) : x)));
  return (
    <ListBox
      title={p.title}
      help={p.help}
      columns={[p.what, { heading: "Count", help: "How many." }, ...(p.more ? [p.more[0]] : [])]}
      rows={p.list.map(([id, k], i) => [
        <IdBox key="i" value={id} lookup={p.lookup} onChange={(v) => put(i, 0, v)} />,
        <NumberBox key="n" width={70} value={k} min={1} max={255} onChange={(v) => put(i, 1, v)} />,
        ...(p.more ? [<span key="m">{p.more[1](id)}</span>] : []),
      ])}
      onAdd={() => p.set([...p.list, [0, 1]])}
      addHover="Add a row"
      addOff={p.list.length >= p.max ? `Up to ${p.max}` : undefined}
      onRemove={(picked) => p.set(p.list.filter((_, i) => !picked.includes(i)))}
    />
  );
}

/** NPC or quest-giver object, then which one. */
function WhoPick({ v, set, n, st }: { v: Who2; set: (w: Who2) => void; n: Names; st: State }) {
  return (
    <span className="row">
      <Choice width={90} value={v.object ? 1 : 0} options={options([[0, "NPC"], [1, "Object"]])} onChange={(k) => (k === 1) !== v.object && set({ object: k === 1, id: 0 })} />
      <IdBox value={v.id} lookup={v.object ? n.givers : st.creatures} onChange={(id) => set({ ...v, id })} />
    </span>
  );
}

/** A long text with its name and ? above it. */
function Block(p: { name: string; help: string; value: string; set: (v: string) => void; rows: number; after?: ReactNode }) {
  return (
    <div className="grid-block">
      <span className="row">
        <Label name={p.name} help={p.help} />
        {p.after}
      </span>
      <TextArea value={p.value} rows={p.rows} onChange={p.set} />
    </div>
  );
}

/** A new quest in six steps (Basics, Giver, Objectives, Texts, Rewards, Review): one
 *  quest_template row (patch 0), who gives and takes it back, the quest-giver flag where it's
 *  missing. XP and money follow Blizzard's tables, as in the editor. */
export function NewQuest(p: WizardProps & { n: Names; st: State }) {
  const { n, st } = p;
  const t = n.rewards;
  const sel = p.app.selection;
  const [v, setV] = useState(() => ({
    title: "",
    level: 1,
    min: 1,
    minAuto: true,
    side: 0,
    zone: 0,
    giver: (sel?.kind === "creature" ? { object: false, id: sel.entry } : sel?.kind === "gameobject" && n.givers.name(sel.entry) ? { object: true, id: sel.entry } : { object: false, id: 0 }) as Who2,
    sameEnder: true,
    ender: { object: false, id: 0 } as Who2,
    makeGiver: true,
    kills: [] as Pair[],
    items: [] as Pair[],
    details: "",
    objectives: "",
    objAuto: true,
    progress: "",
    completion: "",
    step: 5,
    money: 0,
    picked: false,
    rep: null as [number, number] | null,
    choice: [] as Pair[],
    fixed: [] as Pair[],
  }));
  type V = typeof v;
  const set = <K extends keyof V>(k: K, x: V[K]) => setV((o) => ({ ...o, [k]: x }));
  const [at, setAt] = useState(0);
  const [reached, setReached] = useState(0);
  const [id, setId] = useState<number | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [adding, setAdding] = useState(false);
  useEffect(() => {
    void call<number>("quest.next_id").then(setId, () => {});
    // It starts at the zone the camera is in.
    void call<number>("app.zone").then((z) => z > 0 && setV((o) => (o.zone === 0 ? { ...o, zone: z } : o)), () => {});
  }, []);

  // Where the items to collect drop.
  const itemIds = v.items.map((x) => x[0]).filter((x) => x > 0);
  const [drops, setDrops] = useState<Drop[] | null>(null);
  const asked = useRef("");
  useEffect(() => {
    const key = itemIds.join(",");
    if (key === asked.current) return;
    asked.current = key;
    setDrops(null);
    void call<Drop[]>("quest.drops", { items: itemIds }).then((d) => asked.current === key && setDrops(d), () => setDrops([]));
  });

  const ender = v.sameEnder ? v.giver : v.ender;
  const whoName = (w: Who2) => (w.object ? n.givers : st.creatures).name(w.id) ?? "?";
  const used = (l: Pair[]) => l.filter(([e, k]) => e > 0 && k > 0);
  const like = R.like(t, { kind: used(v.kills).length + used(v.items).length > 0 ? 2 : 0, pos: 0, typ: 0 });
  const suggested = () =>
    suggestObjectives(
      used(v.kills).map(([e, k]) => [st.creatures.name(e) ?? "?", k]),
      used(v.items).map(([e, k]) => [st.items.name(e) ?? "?", k]),
      whoName(ender),
    );
  const lacking = [...new Set([v.giver, ender].filter((w) => !w.object && w.id > 0 && !n.questgivers.has(w.id)).map(whoName))];

  const blocker = (s: number): string | null => {
    if (s === 0 && v.title.trim() === "") return "Give it a title";
    if (s === 0 && id === null) return "Waiting for a free id…";
    if (s === 0 && v.min > v.level) return "The min level is above the quest level";
    if (s === 1 && v.giver.id === 0) return "Pick who gives it";
    if (s === 1 && ender.id === 0) return "Pick who takes it back";
    if (s === 2 && [...v.kills, ...v.items].some(([e]) => e === 0)) return "An objective has no creature or item picked";
    return null;
  };
  const go = (s: number) => {
    setError(null);
    setV((o) => {
      let x = o;
      if (s === 3 && o.objAuto) x = { ...x, objectives: suggested() };
      // Until picked: what Blizzard's quests like this one mostly gave.
      if (s === 4 && !o.picked) x = { ...x, step: R.usualStep(like), money: like.money * 2 > like.quests ? 2 : 0 };
      return x;
    });
    setAt(s);
    setReached((r) => Math.max(r, s));
  };

  const xp = R.xp(t, v.level, v.step) ?? 0;
  const money = R.money(t, v.level, v.money) ?? 0;
  const zoneLookup = v.zone < 0 ? st.dbc.questSorts : st.dbc.zones;
  const create = async () => {
    setError(null);
    setAdding(true);
    try {
      const id = await call<number>("quest.add", {
        title: v.title.trim(),
        level: v.level,
        min_level: v.min,
        races: [0, ALLIANCE, HORDE][v.side],
        zone: v.zone,
        giver: v.giver,
        ender,
        make_giver: v.makeGiver,
        kills: used(v.kills),
        items: used(v.items),
        details: v.details,
        objectives: v.objectives,
        progress: v.progress,
        completion: v.completion,
        xp,
        max_money: R.maxLevelMoney(t, v.level, v.step) ?? 0,
        money,
        choice: used(v.choice),
        fixed: used(v.fixed),
        rep: v.rep && v.rep[0] > 0 ? v.rep : [0, 0],
      });
      p.onDone(id);
    } catch (e) {
      setError((e as Error).message);
      setAdding(false);
    }
  };

  const dropsOf = (item: number) => {
    if (item <= 0) return null;
    if (drops === null) return <span className="weak">…</span>;
    const from = drops.filter((d) => d[0] === item);
    if (from.length === 0) return <span className="amber">Nothing drops it yet (give it to a creature's or object's loot later)</span>;
    if (from.length > DROPS_NAMED) return <DropsCount found={from} n={n} st={st} />;
    return <span className="weak">{from.map((d) => dropLine(d, n, st)).join(", ")}</span>;
  };
  const list = (l: Pair[], lookup: Lookup) => used(l).map(([e, k]) => `${k} × ${lookup.name(e) ?? "?"} (${e})`).join(", ");

  const page = [
    // Basics
    <div className="grid" key="0">
      <FieldRow name="Title" help="The quest's name, in the quest log and over the offer.">
        <TextBox value={v.title} onChange={(x) => set("title", x)} />
      </FieldRow>
      <FieldRow name="Quest id" help="Its entry: the next free one, taken again when it's created.">
        <NextFreeId id={id} />
      </FieldRow>
      <FieldRow name="Quest level" help="The quest's level: its colour in the log and its XP.">
        <NumberBox width={70} value={v.level} min={1} max={63} onChange={(x) => setV((o) => ({ ...o, level: x, min: o.minAuto ? Math.max(1, x - 4) : o.min }))} />
      </FieldRow>
      <FieldRow name="Min level" help="The lowest level that can take it. It follows the quest level minus 4, the game's usual gap, until you change it.">
        <NumberBox width={70} value={v.min} min={1} max={63} onChange={(x) => setV((o) => ({ ...o, min: x, minAuto: false }))} />
      </FieldRow>
      <FieldRow name="Side" help="Who can take it: both sides, or only the Alliance or Horde races.">
        <Choice width={120} value={v.side} options={options([[0, "Both"], [1, "Alliance"], [2, "Horde"]])} onChange={(x) => set("side", x)} />
      </FieldRow>
      <FieldRow name="Zone or category" help="Where the quest log files it: a zone, or a category such as a profession or class. It starts at the zone the camera is in.">
        <span className="row">
          <Choice width={110} value={v.zone < 0 ? 1 : 0} options={options([[0, "Zone"], [1, "Category"]])} onChange={(k) => (k === 1) !== v.zone < 0 && set("zone", -v.zone)} />
          <IdBox value={Math.abs(v.zone)} lookup={zoneLookup} onChange={(x) => set("zone", v.zone < 0 ? -x : x)} />
        </span>
      </FieldRow>
    </div>,
    // Giver
    <div key="1">
      <div className="grid">
        <FieldRow name="Given by" help="Who offers it: an NPC, or a quest-giver object (type 2; the server takes no other objects). Starts at the one selected in the world.">
          <WhoPick v={v.giver} set={(w) => set("giver", w)} n={n} st={st} />
        </FieldRow>
        <FieldRow name="Taken back by" help="Who it's turned in to: the same one, or another NPC or quest-giver object.">
          <span className="row">
            <label className="row check">
              <input type="checkbox" checked={v.sameEnder} onChange={(e) => set("sameEnder", e.target.checked)} />
              The same one
            </label>
            {!v.sameEnder && <WhoPick v={v.ender} set={(w) => set("ender", w)} n={n} st={st} />}
          </span>
        </FieldRow>
      </div>
      {lacking.length > 0 && (
        <div className="pad">
          <span className="row">
            <label className="row check">
              <input type="checkbox" checked={v.makeGiver} onChange={(e) => set("makeGiver", e.target.checked)} />
              {`Make ${lacking.join(" and ")} a quest giver`}
            </label>
            <Help text="Sets the quest-giver flag on its creature template (in the same history entry). Without it the NPC offers no quests." />
          </span>
          {!v.makeGiver && <Warn>Without the flag the quest won't show.</Warn>}
        </div>
      )}
    </div>,
    // Objectives
    <div key="2">
      <PairsBox
        title="Kill"
        help="Creatures to kill, and how many (up to 4). Objects to use aren't offered here: they only count when the object itself is set up for the quest (the gameobject editor's job; add them in the quest editor afterwards)."
        what={{ heading: "Creature", help: "The creature to kill.", fill: true }}
        lookup={st.creatures}
        max={4}
        list={v.kills}
        set={(l) => set("kills", l)}
      />
      <PairsBox
        title="Collect"
        help="Items to bring back, and how many (up to 4); they're taken when it's turned in."
        what={{ heading: "Item", help: "The item to bring." }}
        lookup={st.items}
        max={4}
        list={v.items}
        set={(l) => set("items", l)}
        more={[{ heading: "Drops from", help: "Where it drops now (creatures' and objects' loot), with the chance.", fill: true }, dropsOf]}
      />
      {v.kills.length + v.items.length === 0 && <div className="weak pad">No objectives: the player just takes it to whoever takes it back.</div>}
    </div>,
    // Texts
    <div key="3">
      <Block name="Description" help={"The story shown when the quest is offered." + CODES} value={v.details} set={(x) => set("details", x)} rows={6} />
      <Block
        name="Objectives"
        help={'The short summary under "Quest Objectives" in the quest log and the offer. Suggest writes one from the objectives.' + CODES}
        value={v.objectives}
        set={(x) => setV((o) => ({ ...o, objectives: x, objAuto: false }))}
        rows={2}
        after={
          <button className="small" title="Write it from the objectives" onClick={() => setV((o) => ({ ...o, objectives: suggested(), objAuto: true }))}>
            Suggest
          </button>
        }
      />
      <Block name="Progress" help={"What the ender says when spoken to before the quest is done." + CODES} value={v.progress} set={(x) => set("progress", x)} rows={3} />
      <Block name="Completion" help={"What the ender says when the quest is turned in, above the rewards." + CODES} value={v.completion} set={(x) => set("completion", x)} rows={4} />
    </div>,
    // Rewards
    <div key="4">
      <div className="grid">
        <FieldRow name="Importance" help="How much the quest matters in its story; it sets the XP to Blizzard's amount for that step at the quest's level. Hover the box for how Blizzard rated quests like this one.">
          <span className="row" title={`Blizzard's ${like.what}: ${R.top(like)}`}>
            <Choice
              value={v.step}
              options={R.STEPS.map(([, hover], s) => ({ value: s, label: `${R.stepName(s)} · ${R.xp(t, v.level, s) ?? 0} XP`, hover }))}
              onChange={(s) => setV((o) => ({ ...o, step: s, picked: true }))}
            />
          </span>
        </FieldRow>
        <FieldRow name="Money" help="Money for turning it in, as a multiple of what Blizzard's quests of this level usually gave. Hover the box for how often Blizzard gave money for quests like this.">
          <span className="row" title={`Blizzard gave money in ${Math.round((like.money * 100) / Math.max(1, like.quests))}% of ${like.what}`}>
            <Choice
              value={v.money}
              options={R.MONEY.map(([name], k) => ({ value: k, label: k === 0 ? "None" : `${name} · ${moneyText(R.money(t, v.level, k) ?? 0)}` }))}
              onChange={(k) => setV((o) => ({ ...o, money: k, picked: true }))}
            />
          </span>
        </FieldRow>
        {v.rep ? (
          <FieldRow name="Reputation" help="Reputation with a faction for turning it in.">
            <span className="row">
              <IdBox value={v.rep[0]} lookup={st.dbc.factions} onChange={(x) => set("rep", [x, v.rep![1]])} />
              +
              <NumberBox width={80} value={v.rep[1]} min={-100000} max={100000} onChange={(x) => set("rep", [v.rep![0], x])} />
              <button className="icon" title="Remove the reputation reward" onClick={() => set("rep", null)}>
                🗑
              </button>
            </span>
          </FieldRow>
        ) : (
          <FieldRow name="Reputation" help="Reputation with a faction for turning it in.">
            <button className="small" title="Give reputation with a faction" onClick={() => set("rep", [0, 0])}>
              + Add a reputation reward
            </button>
          </FieldRow>
        )}
      </div>
      <PairsBox
        title="Choose one of"
        help="Items the player picks one of when turning it in (up to 6)."
        what={{ heading: "Item", help: "An item to choose.", fill: true }}
        lookup={st.items}
        max={6}
        list={v.choice}
        set={(l) => set("choice", l)}
      />
      <PairsBox
        title="Always given"
        help="Items every player gets for turning it in (up to 4)."
        what={{ heading: "Item", help: "The item given.", fill: true }}
        lookup={st.items}
        max={4}
        list={v.fixed}
        set={(l) => set("fixed", l)}
      />
    </div>,
    // Review
    <div key="5">
      <div className="review">
        {(
          [
            ["Quest", `${v.title.trim()} (${id ?? "?"})`],
            ["Level", `${v.level}, from level ${v.min}`],
            ["Side", ["Both", "Alliance", "Horde"][v.side]],
            ["Zone or category", zoneLookup.name(Math.abs(v.zone)) ?? "none"],
            ["Given by", `${v.giver.object ? "object" : "NPC"} ${whoName(v.giver)} (${v.giver.id})`],
            ["Taken back by", `${ender.object ? "object" : "NPC"} ${whoName(ender)} (${ender.id})`],
            ["Kill", list(v.kills, st.creatures)],
            ["Collect", list(v.items, st.items)],
            ["Objectives", v.objectives],
            ["XP and money", `${xp} XP, ${money > 0 ? moneyText(money) : "no money"}`],
            ["Choose one of", list(v.choice, st.items)],
            ["Always given", list(v.fixed, st.items)],
            ["Reputation", v.rep && v.rep[0] > 0 ? `${v.rep[1] >= 0 ? "+" : ""}${v.rep[1]} ${st.dbc.factions.name(v.rep[0]) ?? "?"}` : ""],
          ] as [string, string][]
        )
          .filter(([k, x]) => x !== "" || k === "Objectives")
          .map(([k, x]) => (
            <div className="review-line" key={k}>
              <span className="strong">{k}</span>
              <span>{x || "none"}</span>
            </div>
          ))}
      </div>
      <div className="weak pad">
        {`Written as one change, "Add quest ${v.title.trim()} (${id ?? "?"})": its quest row (patch 0, so every patch has it) and who gives and takes it${v.makeGiver && lacking.length > 0 ? ", plus the quest-giver flag where it's missing" : ""}. Undo removes all of it. The quest editor opens it afterwards.`}
      </div>
    </div>,
  ];

  const here = blocker(at);
  const last = at === WIZARD_STEPS.length - 1;
  // Create checks every step: the first one still blocked says why.
  const any = WIZARD_STEPS.map((_, s) => blocker(s)).find((b) => b) ?? null;
  return (
    <Modal title="New quest" width={720} onClose={p.onClose}>
      <div className="tabs">
        {WIZARD_STEPS.map((name, s) => (
          <button key={name} className={s === at ? "tab on" : "tab"} disabled={s > reached} title={s > reached ? "Fill in the steps before it first" : undefined} onClick={() => go(s)}>
            {`${s + 1}. ${name}`}
          </button>
        ))}
      </div>
      <div className="wizard-page scroll">{page[at]}</div>
      <div className="hline" />
      <div className="row">
        <button title="Close without adding anything" onClick={p.onClose}>
          Cancel
        </button>
        {error && <span className="red">{error}</span>}
        <span className="grow" />
        {(last ? any : here) && <span className="weak">{last ? any : here}</span>}
        {at > 0 && <button onClick={() => go(at - 1)}>⏴ Back</button>}
        {last ? (
          <Submit disabled={!!any || adding || !p.app.connected} title={adding ? "Adding…" : !p.app.connected ? NEEDS_DATABASE : (any ?? "Add it (Undo takes it back)")} onClick={() => void create()}>
            ✚ Create quest
          </Submit>
        ) : (
          <Submit disabled={!!here} title={here ?? undefined} onClick={() => go(at + 1)}>
            Next ⏵
          </Submit>
        )}
      </div>
    </Modal>
  );
}
