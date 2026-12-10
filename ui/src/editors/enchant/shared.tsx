// What every part of the enchantment editor uses: what forge sends, what an effect's numbers
// mean (the server's Player::ApplyEnchantment), and an effect in words.

import { int, Row } from "../../data/record";
import type { DbcNames } from "../../data/names";
import type { Slots } from "../../editor/slots";
import type { Ctx, RowCtx } from "../../editor/spec";
import { mainRow } from "../../editor/fields";
import { Option, options } from "../../kit/boxes";
import type { ListItem } from "../../kit/recordlist";

/** The client's enchantment table: a row per enchantment (`Name0` its tooltip line, then up
 *  to three effects: `Effect1`, `Amount1`, `AmountMax1`, `Arg1` …). */
export const ENCHANTS = "dbc:SpellItemEnchantment";

// ── What forge sends ────────────────────────────────────────────────────────────────────────────

export type Catalog = {
  /** id, tooltip line */
  enchants: [number, string][];
  /** How many effects an enchantment holds. */
  effects: number;
};
export type Extra = {
  /** What gives it: kind ("random suffix", "spell"), id, line. */
  users: [string, number, string][];
};
export type C = Ctx<Extra>;
export type RC = RowCtx<Extra>;

export function names(cat: Catalog | undefined) {
  return {
    list: (cat?.enchants ?? []).map(([id, name]): ListItem => {
      const text = name || "(no tooltip line)";
      return { id, text, lc: text.toLowerCase() };
    }),
    effects: effectSlots(cat?.effects ?? 3),
  };
}
export type Names = ReturnType<typeof names>;

/** The names the editor shows besides its own catalog. */
export type State = { dbc: DbcNames };

// ── The enchantment's row ───────────────────────────────────────────────────────────────────────

export const { row, setRow, rowCtx } = mainRow<Extra>(ENCHANTS);

/** What an effect can be (`Effect`). The table also knows 6, damage by weapon speed for
 *  shamans, which no enchantment uses: one stored shows as unusual. */
export const KIND = { hit: 1, damage: 2, worn: 3, resist: 4, stat: 5 } as const;

export const KINDS: Option[] = [
  { value: KIND.stat, label: "Gives a stat", hover: "Points of one stat while the item is worn. The server does it by itself, with no spell; none of the game's own enchantments does it this way." },
  { value: KIND.worn, label: "Casts a spell while worn", hover: "The spell is on its wearer for as long as the item is worn: how nearly every enchantment of the game gives its stats." },
  { value: KIND.hit, label: "Chance on hit", hover: "A hit with the weapon can cast the spell: on its wielder when the spell helps, else on what was hit." },
  { value: KIND.damage, label: "Adds weapon damage", hover: "Points of damage on each hit of the weapon it is on." },
  { value: KIND.resist, label: "Adds armor or resistance", hover: "Points of armor or of one resistance while the item is worn." },
];

/** A stat effect's `Arg` (the server's ITEM_MOD numbers; it knows no others here). */
export const STATS = options([[7, "Stamina"], [4, "Strength"], [3, "Agility"], [5, "Intellect"], [6, "Spirit"], [1, "Health"], [0, "Mana"]]);
/** An armor or resistance effect's `Arg` (a spell school). */
export const SCHOOLS = options([[0, "Armor"], [1, "Holy resistance"], [2, "Fire resistance"], [3, "Nature resistance"], [4, "Frost resistance"], [5, "Shadow resistance"], [6, "Arcane resistance"]]);

/** Whether an effect of this kind names a spell in `Arg`. */
export const castsSpell = (kind: number) => kind === KIND.hit || kind === KIND.worn;
/** Whether an effect of this kind is nothing without an amount. */
export const needsAmount = (kind: number) => kind === KIND.damage || kind === KIND.resist || kind === KIND.stat;

function effectSlots(n: number): Slots {
  return {
    title: "Effects",
    help: "What the enchantment does to whoever wears the item, on the server. The game shows none of it: an item's tooltip says only the Tooltip line, so keep the two in step.",
    n,
    cols: ["Effect", "Amount", "AmountMax", "Arg"],
    used: 1,
    full: `An enchantment holds at most ${n} effects`,
    columns: [
      { heading: "Does", help: "What kind of effect it is. Each line of the list says what it does on its hover." },
      { heading: "What", help: "What the effect acts with or on: the spell it casts, the stat, or armor or which resistance. Weapon damage has nothing to pick.", fill: true },
      {
        heading: "Amount",
        help: "How many points it gives. For Chance on hit: the chance in percent, where 0 leaves it to the server (the spell's own procs a minute when it has that, else once a minute). A spell cast while worn has no amount: the spell says how much.",
      },
    ],
  };
}

const label = (list: Option[], value: number, what: string) => list.find((o) => o.value === value)?.label ?? `${what} ${value}`;

/** One effect in words: "+40 Intellect", "Minor Speed while worn". */
function effectWords(r: Row, k: number, st: State): string {
  const [kind, amount, arg] = [int(r, `Effect${k}`), int(r, `Amount${k}`), int(r, `Arg${k}`)];
  const spell = st.dbc.spells.name(arg) ?? (arg === 0 ? "a spell" : `spell ${arg}`);
  switch (kind) {
    case KIND.hit:
      return `Chance on hit: ${spell}`;
    case KIND.damage:
      return `+${amount} weapon damage`;
    case KIND.worn:
      return `${spell} while worn`;
    case KIND.resist:
      return `+${amount} ${label(SCHOOLS, arg, "school").toLowerCase()}`;
    case KIND.stat:
      return `+${amount} ${label(STATS, arg, "stat")}`;
    default:
      return `Effect ${kind}`;
  }
}

/** What the enchantment does, an entry per effect. */
export const doesWords = (r: Row, n: Names, st: State): string[] =>
  [...Array(n.effects.n).keys()].map((i) => i + 1).filter((k) => int(r, `Effect${k}`) !== 0).map((k) => effectWords(r, k, st));
