// The spell's tooltip as the game writes it, beside the fields of General: its name and
// rank, what it costs and how far it reaches, its cast time and cooldown, then its
// description with the $ numbers filled in. It follows the record as edited: forge fills the
// description from the edited row (src/web/tooltip.rs, `item.spell_as`), and the lines'
// words are the game's own (editor/tipdata.ts).

import { useEffect, useState } from "react";
import { call } from "../../bridge";
import { int, Row, rowToWire, text } from "../../data/record";
import { TipData, useTipData } from "../../editor/tipdata";
import { GameIcon, GameTip, HelpedTip, TIP, TipLine } from "../../kit/gametip";
import { ATTRIBUTE, ATTRIBUTE_EX, C, HEALTH, RAGE, row, State } from "./shared";

const HELP =
  "The spell's tooltip as the game writes it, as edited: its name and rank, cost and range, cast time and cooldown, then its description with the $ numbers filled in from its effects, duration and range. It is the spell for a caster of its own level with no talents; a cost in percent of base mana isn't shown.";

/** What forge reads of the edited row from the client's files. */
type Said = {
  /** The description with its numbers filled in; null = it has none. */
  text: string | null;
  /** Least and most, in yards; null = its range row is missing. */
  range: [number, number] | null;
  /** Its range is the caster's reach in melee. */
  melee: boolean;
  /** Its cast time in ms. */
  cast: number;
};

/** forge's reading of the row, asked again each time the row changes (the last answer stays
 *  until the next is in, so the tooltip never blinks). */
function useSaid(id: number, r: Row | null, asOf: number): Said | undefined {
  const [said, setSaid] = useState<Said>();
  const sent = r ? JSON.stringify(rowToWire(r)) : "";
  useEffect(() => {
    if (!sent) return;
    let live = true;
    const land = (s: Said | undefined) => void (live && setSaid(s));
    call<Said>("item.spell_as", { id, row: JSON.parse(sent) }).then(land, () => land(undefined));
    return () => {
      live = false;
    };
  }, [id, sent, asOf]);
  return said;
}

/** The key a cost of each power is said with. */
const COST_KEYS = ["MANA_COST", "RAGE_COST", "FOCUS_COST", "ENERGY_COST", "HAPPINESS_COST"];

/** The tooltip's lines for one spell row, a method per line. */
class Lines {
  private constructor(
    private readonly r: Row,
    private readonly tip: TipData,
    private readonly said: Said | undefined,
  ) {}

  static of(r: Row, tip: TipData, said: Said | undefined): TipLine[] {
    const l = new Lines(r, tip, said);
    const lines: TipLine[] = [{ text: text(r, "name"), right: text(r, "nameSubtext") || undefined, title: true }];
    const pair = (left: string | null, right: string | null) => {
      if (left !== null || right !== null) lines.push({ text: left ?? "", right: right ?? undefined });
    };
    if (l.passive) {
      lines.push({ text: tip.say("SPELL_PASSIVE") ?? "" });
    } else {
      pair(l.cost(), l.range());
      pair(l.cast(), l.cooldown());
    }
    if (said?.text) lines.push({ text: said.text, color: TIP.gold });
    return lines;
  }

  private get passive(): boolean {
    return (int(this.r, "attributes") & ATTRIBUTE.passive) !== 0;
  }

  /** What it costs, as shown: rage is kept in tenths. */
  private get costShown(): number {
    const cost = int(this.r, "manaCost");
    return int(this.r, "powerType") === RAGE ? Math.floor(cost / 10) : cost;
  }

  private cost(): string | null {
    const power = int(this.r, "powerType");
    if (this.costShown <= 0) return null;
    return this.tip.say(power === HEALTH ? "HEALTH_COST" : (COST_KEYS[power] ?? "MANA_COST"), this.costShown);
  }

  /** "30 yd range", or "8-25" with a least; a spell cast on oneself has none. Melee reads as
   *  the 5 yd the game works out for it. */
  private range(): string | null {
    const [least, most] = this.said?.melee ? [0, 5] : (this.said?.range ?? [0, 0]);
    if (most <= 0) return null;
    return this.tip.say("SPELL_RANGE", least > 0 ? `${Math.round(least)}-${Math.round(most)}` : `${Math.round(most)}`);
  }

  private cast(): string | null {
    const ms = this.said?.cast ?? 0;
    if (ms >= 60_000) return this.tip.say("SPELL_CAST_TIME_MIN", ms / 60_000);
    if (ms > 0) return this.tip.say("SPELL_CAST_TIME_SEC", ms / 1000);
    if (int(this.r, "attributes") & ATTRIBUTE.nextSwing) return this.tip.say("SPELL_ON_NEXT_SWING");
    if (int(this.r, "attributesEx") & ATTRIBUTE_EX.channeled) return this.tip.say("SPELL_CAST_CHANNELED");
    // "Instant cast" only for a spell that costs mana; any other is "Instant".
    return this.tip.say(int(this.r, "powerType") === 0 && this.costShown > 0 ? "SPELL_CAST_TIME_INSTANT" : "SPELL_CAST_TIME_INSTANT_NO_MANA");
  }

  /** The longer of its own cooldown and its group's. */
  private cooldown(): string | null {
    const ms = Math.max(int(this.r, "recoveryTime"), int(this.r, "categoryRecoveryTime"));
    if (ms <= 0) return null;
    return ms >= 60_000 ? this.tip.say("SPELL_RECAST_TIME_MIN", ms / 60_000) : this.tip.say("SPELL_RECAST_TIME_SEC", ms / 1000);
  }
}

/** The spell's icon and tooltip, as edited. */
export function SpellTip({ c, st }: { c: C; st: State }) {
  const r = row(c);
  const tip = useTipData([], 0);
  const said = useSaid(c.loaded.id, r, tip.spellsAsOf);
  if (!r) return null;
  return (
    <HelpedTip help={HELP} icon={<GameIcon name={st.dbc.spellIcons.name(int(r, "spellIconId"))} />}>
      <GameTip lines={Lines.of(r, tip, said)} />
    </HelpedTip>
  );
}
