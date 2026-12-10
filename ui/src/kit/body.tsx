// A player race's body to show something worn on: the races and sexes there are, the body
// picked last (kept from one record to the next), and the model view with the race and
// Male │ Female buttons under it. forge draws the body (src/world/models/dressed.rs).
//
//   const body = (c.side.worn as Body | undefined) ?? lastBody.for(races);
//   <BodyPreview help="…" body={body} onPick={(b) => c.setSide("worn", () => b)} />

import { OneOf } from "./boxes";
import { Preview } from "./modelview";

/** The player races (ChrRaces.dbc ids; a race mask's bit is 1 << (id − 1)), the Alliance's
 *  row then the Horde's. */
const RACES = [
  { value: 1, label: "Human" }, { value: 3, label: "Dwarf" }, { value: 4, label: "Night elf" }, { value: 7, label: "Gnome" },
  { value: 2, label: "Orc" }, { value: 5, label: "Undead" }, { value: 6, label: "Tauren" }, { value: 8, label: "Troll" },
];
const SEXES = [{ value: 0, label: "Male" }, { value: 1, label: "Female" }];

export type Body = { race: number; sex: number };

/** The body picked last. Until a race is picked it is the first one allowed. */
class LastBody {
  private race: number | null = null;
  private sex = 0;

  /** The body a record open to `races` (a race mask; 0 or less = everyone) opens on. */
  for(races: number): Body {
    const first = RACES.find((r) => races <= 0 || races & (1 << (r.value - 1)));
    return { race: this.race ?? first?.value ?? RACES[0].value, sex: this.sex };
  }

  keep(body: Body) {
    this.race = body.race;
    this.sex = body.sex;
  }
}
export const lastBody = new LastBody();

/** forge's model view of `body`, with the race and sex picked under it. */
export function BodyPreview(p: { help: string; body: Body; onPick(body: Body): void }) {
  const pick = (change: Partial<Body>) => {
    const next = { ...p.body, ...change };
    lastBody.keep(next);
    p.onPick(next);
  };
  const under = (
    <div className="worn-picks">
      <OneOf value={p.body.race} options={RACES} per={4} onChange={(race) => pick({ race })} />
      <OneOf value={p.body.sex} options={SEXES} per={2} onChange={(sex) => pick({ sex })} />
    </div>
  );
  return <Preview help={p.help} size={260} under={under} />;
}
