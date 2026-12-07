// What every part of the gameobject editor uses: what forge sends (every type's settings
// among it), the names ids are looked up in, and the rules its numbers follow.

import { int, setInt, text } from "../../data/record";
import { TARGETS } from "../../data/targets";
import { DbcNames, FactionNames, LockNames } from "../../data/names";
import type { Ctx } from "../../editor/spec";
import { mainRow } from "../../editor/fields";
import { Lookup, Option } from "../../kit/boxes";
import { ListItem } from "../../kit/recordlist";
import { ask } from "../../kit/windows";
import { Host } from "../../lists/attached";

export const T = "gameobject_template";
export const LOCALES = "locales_gameobject";
export const QUEST_ONLY = 0x4;

// ── What forge sends ────────────────────────────────────────────────────────────────────────────

/** One of a type's settings: [data column number, label, kind, help, rare]. */
export type TypeField = [number, string, string, string, boolean];
type TypeInfo = { type: number; name: string; about: string; fields: TypeField[]; loot: string | null; gossip: string | null };
export type Catalog = {
  /** entry, name, type, model */
  objects: [number, string, number, number][];
  types: { types: TypeInfo[]; flags: [number, string][]; flag_help: string };
};
export type Extra = {
  patch: number;
  effective: number | null;
  starts: number[];
  ends: number[];
  /** Quests with it as an objective: (quest, title, "Use" | "Spell cast"). */
  objective_of: [number, string, string][];
  /** event_scripts steps by id (read only). */
  scripts: Record<string, string[]>;
  /** What makes a "Quest only" object usable: its loot tables' quest drops, the quests with it
   *  as a "use object" objective. */
  quest_use: { loot: Record<string, [number, string][]>; objective_of: number[] };
};
export type C = Ctx<Extra>;

export function names(cat: Catalog | undefined) {
  const types = cat?.types.types ?? [];
  const byType = new Map(types.map((t) => [t.type, t]));
  const typeName = (t: number) => byType.get(t)?.name ?? `type ${t}`;
  const objects = cat?.objects ?? [];
  const list: ListItem[] = objects.map(([id, n, t]) => ({ id, text: n || "(unnamed)", lc: n.toLowerCase(), more: typeName(t) }));
  return {
    types,
    byType,
    typeName,
    typeOptions: types.map((t) => ({ value: t.type, label: t.name, hover: t.about })) as Option[],
    flags: cat?.types.flags ?? [],
    flagHelp: cat?.types.flag_help ?? "",
    list,
    objects: new Lookup(objects.map(([id, n]) => [id, n]), TARGETS.gameobject),
  };
}
export type Names = ReturnType<typeof names>;

/** The names the editor shows besides its own catalog. */
export type State = {
  dbc: DbcNames;
  quests: Lookup;
  creatures: Lookup;
  items: Lookup;
  locks: LockNames;
  factions: FactionNames;
  displays: Lookup;
  listNames: Map<string, string>;
};

// ── Rules ───────────────────────────────────────────────────────────────────────────────────────

export const { row, setRow } = mainRow<Extra>(T);
export const typeOf = (c: C) => int(row(c) ?? {}, "type");
export const data = (k: number) => `data${k}`;


/** What the loot and gossip boxes need from this editor. */
export function host(c: C, st: State): Host {
  return {
    c,
    me: { kind: "object", id: c.loaded.id },
    name: text(row(c) ?? {}, "name") || `gameobject ${c.loaded.id}`,
    noun: "object",
    items: st.items,
    listNames: st.listNames,
  };
}

/** The column its type keeps a setting of this kind in ("lock", "page"), if it has one. */
export const kindColumn = (n: Names, kind: string) => (c: C) => {
  const f = n.byType.get(typeOf(c))?.fields.find((x) => x[2] === kind);
  return f ? data(f[0]) : null;
};

/** A new type with settings set: they're cleared, after asking (they'd mean something else). */
export async function changeType(c: C, n: Names, to: number) {
  const r = row(c);
  if (!r || to === int(r, "type")) return;
  const now = n.byType.get(int(r, "type"));
  const set = [...Array(24).keys()].filter((k) => int(r, data(k)) !== 0);
  if (set.length > 0) {
    const lines = set.map((k) => `${now?.fields.find((f) => f[0] === k)?.[1] ?? data(k)}: ${int(r, data(k))}`);
    const pick = await ask({
      title: "Change the type?",
      body: (
        <span title={lines.join("\n")}>
          {`Its ${set.length} type value${set.length === 1 ? "" : "s"} will be cleared: for a ${n.typeName(to)} they mean something else.`}
        </span>
      ),
      esc: "keep",
      buttons: [
        { key: "make", label: `Make it a ${n.typeName(to)}`, submit: true },
        { key: "keep", label: "Keep the type" },
      ],
    });
    if (pick !== "make") return;
  }
  // Its loot, gossip, lock and text were the old type's: the new type's are read afresh.
  for (const side of ["lists", "lock", "lockKept", "pages", "pagesKept"]) c.setSide(side, () => undefined);
  setRow(c, (x) => {
    setInt(x, "type", to);
    for (let k = 0; k < 24; k++) setInt(x, data(k), 0);
  });
}
