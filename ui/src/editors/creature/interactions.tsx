// The creature editor's Interactions tab: its own pieces (the NPC flags box, the quests it
// starts and ends, what a trainer trains).

import { CLASS_BITS, RACE_BITS } from "../../data/classes";
import { int, setInt } from "../../data/record";
import { QuestLines, type QuestLine } from "../../editor/links";
import { Help } from "../../kit/basics";
import { Choice, IdBox, Option, options } from "../../kit/boxes";
import { FieldRow } from "../../kit/layout";
import { ListBox } from "../../kit/listbox";
import { C, NPC_FLAGS, row, setRow, State } from "./shared";

export function NpcFlags({ c }: { c: C }) {
  const r = row(c);
  if (!r) return null;
  const flags = int(r, "npc_flags");
  const has = NPC_FLAGS.filter(([b]) => (flags & b) !== 0);
  const unknown = flags & ~NPC_FLAGS.reduce((m, [b]) => m | b, 0);
  return (
    <ListBox
      title="NPC flags"
      help="What players can do with it when they talk to it (creature_template.npc_flags): gossip, quest giver, vendor, trainer, flight master and the rest. + adds one, - removes the picked one. Sells, Teaches and Gossip below say what it sells, teaches and says. The server reads these at startup: restart the server (↻) to see a change."
      columns={[{ heading: "Service", help: "One thing it does for players; its ? says what.", fill: true }]}
      rows={has.map(([, n, help]) => [
        <span className="row" key="n">
          {n}
          <Help text={help} />
        </span>,
      ])}
      empty="Nothing: it only stands there"
      note={unknown !== 0 ? <span className="weak">{`and flags forge doesn't name: ${unknown} (Advanced)`}</span> : undefined}
      addOff={has.length === NPC_FLAGS.length ? "It does everything already" : undefined}
      addMenu={(close) => (
        <div className="menu-list scroll">
          {NPC_FLAGS.filter(([b]) => (flags & b) === 0).map(([b, n, help]) => (
            <div
              key={b}
              className="menu-item"
              title={help}
              onClick={() => {
                setRow(c, (x) => setInt(x, "npc_flags", int(x, "npc_flags") | b));
                close();
              }}
            >
              {n}
            </div>
          ))}
        </div>
      )}
      onRemove={(is) => setRow(c, (x) => setInt(x, "npc_flags", is.reduce((m, i) => m & ~has[i][0], int(x, "npc_flags"))))}
    />
  );
}

/** Interactions › Quests: the quests it starts, ends or is an objective of. */
export function Quests({ c, st }: { c: C; st: State }) {
  const { starts, ends, objective_of } = c.loaded;
  const lines: QuestLine[] = [
    ...starts.map((quest) => ({ label: "Starts", help: "A quest it offers players (it's one of the quest's starters). Who starts a quest is changed in the quest editor: ✏.", quest })),
    ...ends.map((quest) => ({ label: "Ends", help: "A quest players turn in to it (it's one of the quest's enders). Who ends a quest is changed in the quest editor: ✏.", quest })),
    ...objective_of.map(([quest, , how]) =>
      how === "Spell cast"
        ? { label: "Spell cast objective", help: "A quest asks players to cast a spell on it (one of the quest's Kill or use objectives, with a spell). Changed in the quest editor: ✏ opens it on General.", quest, fresh: true }
        : { label: "Kill objective", help: "A quest asks players to kill it (one of the quest's Kill or use objectives). Changed in the quest editor: ✏ opens it on General.", quest, fresh: true },
    ),
  ];
  return <QuestLines lines={lines} quests={st.quests} c={c} empty="No quest starts, ends or needs it." />;
}

/** What kind of trainer it is, and whom it turns away (above its Teaches box). */
const TRAINER_TYPES: [number, string][] = [[0, "Class"], [1, "Mounts"], [2, "Professions"], [3, "Pets"]];
/** ChrClasses / ChrRaces ids (a mask's bit n is id n + 1), with what 0 means. */
const byId = (bits: [number, string][], none: string): Option[] => [{ value: 0, label: none }, ...bits.map(([bit, label]) => ({ value: Math.log2(bit) + 1, label })).sort((x, y) => x.value - y.value)];
const TRAINER_CLASSES = byId(CLASS_BITS, "None");
const TRAINER_RACES = byId(RACE_BITS, "Anyone");

export function Trains({ c, st }: { c: C; st: State }) {
  const r = row(c);
  if (!r) return null;
  const set = (col: string) => (v: number) => setRow(c, (x) => setInt(x, col, v));
  return (
    <div className="grid">
      <FieldRow name="Trains" help="What kind of trainer it is. Class: trains its class only. Mounts: trains its race (or anyone exalted with its faction). Professions: trains whoever knows its needed spell. Pets: trains hunters.">
        <Choice value={int(r, "trainer_type")} options={options(TRAINER_TYPES)} onChange={set("trainer_type")} />
      </FieldRow>
      <FieldRow name="Trains class" help="For a class trainer: the class it trains; everyone else is turned away (with None it trains nobody). Other kinds of trainer don't use it.">
        <Choice value={int(r, "trainer_class")} options={TRAINER_CLASSES} onChange={set("trainer_class")} />
      </FieldRow>
      <FieldRow name="Trains race" help="For a mount trainer: the race it trains; players of another race are turned away unless they are exalted with its faction. Anyone = no limit. Other kinds of trainer don't use it.">
        <Choice value={int(r, "trainer_race")} options={TRAINER_RACES} onChange={set("trainer_race")} />
      </FieldRow>
      <FieldRow name="Needs spell" help="For a profession trainer: a spell the player must already know to train with it (the profession itself, for a trainer of its higher ranks). 0 = none. Other kinds of trainer don't use it.">
        <IdBox value={int(r, "trainer_spell")} lookup={st.dbc.spells} onChange={set("trainer_spell")} />
      </FieldRow>
    </div>
  );
}
