// Names every editor looks ids up in, from topics forge keeps current (src/web/names.rs,
// src/web/lists.rs): the client's tables, quest titles, creature names, what opens each lock,
// the names forge gives shared lists. Each hook returns the same lookups until forge sends
// new ones.

import { useMemo } from "react";
import { useTopic } from "../bridge";
import { Lookup } from "../kit/boxes";
import { TARGETS } from "./targets";

type Pairs = [number, string][];

const EMPTY = new Lookup();

export type DbcNames = {
  spells: Lookup;
  factions: Lookup;
  skills: Lookup;
  zones: Lookup;
  itemSets: Lookup;
  /** Quest categories (QuestSort.dbc: professions, classes, Seasonal …). */
  questSorts: Lookup;
  /** Quest types (QuestInfo.dbc: Elite, Group, Dungeon …). */
  questTypes: [number, string][];
  emotes: [number, string][];
};

/** Spells, factions, skills, zones, item sets, quest categories and types, emotes (the client's
 *  tables). */
export function useDbcNames(): DbcNames {
  const t = useTopic<{ spells: Pairs; factions: Pairs; skills: Pairs; zones: Pairs; item_sets: Pairs; quest_sorts: Pairs; quest_types: Pairs; emotes: Pairs }>(
    "names.dbc",
  );
  return useMemo(
    () =>
      t
        ? {
            spells: new Lookup(t.spells),
            factions: new Lookup(t.factions, TARGETS.faction),
            skills: new Lookup(t.skills),
            zones: new Lookup(t.zones),
            itemSets: new Lookup(t.item_sets),
            questSorts: new Lookup(t.quest_sorts ?? []),
            questTypes: t.quest_types ?? [],
            emotes: t.emotes ?? [],
          }
        : { spells: EMPTY, factions: EMPTY, skills: EMPTY, zones: EMPTY, itemSets: EMPTY, questSorts: EMPTY, questTypes: [], emotes: [] },
    [t],
  );
}

/** Every quest's title. */
export function useQuestNames(): Lookup {
  const t = useTopic<Pairs>("names.quests");
  return useMemo(() => new Lookup(t ?? [], TARGETS.quest), [t]);
}

/** Every creature's name. */
export function useCreatureNames(): Lookup {
  const t = useTopic<Pairs>("names.creatures");
  return useMemo(() => new Lookup(t ?? [], TARGETS.creature), [t]);
}

export type LockNames = {
  /** Lock types (Lockpicking, Herbalism, Open …) by id. */
  types: Pairs;
  /** Every lock as what opens it ("Pick Lock 25 or Open"), for the lock field's 🔍. */
  locks: Lookup;
};

export function useLockNames(): LockNames {
  const t = useTopic<{ types: Pairs; locks: Pairs }>("lock.catalog");
  return useMemo(() => ({ types: t?.types ?? [], locks: new Lookup(t?.locks ?? []) }), [t]);
}

/** The names forge gives shared lists ("Murloc drops"), by `kind/id`. */
export function useListNames(): Map<string, string> {
  const t = useTopic<[string, number, string][]>("list.names");
  return useMemo(() => new Map((t ?? []).map(([k, id, n]) => [`${k}/${id}`, n])), [t]);
}

/** Every item's name (for keys and quest drops outside the item editor). */
export function useItemNames(): Lookup {
  const t = useTopic<Pairs>("names.items");
  return useMemo(() => new Lookup(t ?? [], TARGETS.item), [t]);
}

/** Every gameobject model as "Chest02 · Battered Chest". */
export function useGoDisplayNames(): Lookup {
  const t = useTopic<Pairs>("names.go_displays");
  return useMemo(() => new Lookup(t ?? []), [t]);
}

export type FactionNames = {
  /** Faction templates (FactionTemplate.dbc) by id. */
  lookup: Lookup;
  /** How the world shows one: "Hostile" … "Friendly", and its colour. */
  reaction: Map<number, [string, string]>;
};

/** Faction templates and the reaction each shows in the world. A template's ✏ opens its
 *  faction (a creature or object names a template, the faction editor edits both). */
export function useFactionNames(): FactionNames {
  const t = useTopic<[number, string, string, string, number][]>("names.factions");
  return useMemo(() => {
    const faction = new Map((t ?? []).map(([id, , , , f]) => [id, f]));
    return {
      lookup: new Lookup(
        (t ?? []).map(([id, n]) => [id, n]),
        { ...TARGETS.faction, props: (id) => ({ id: faction.get(id) ?? 0 }) },
      ),
      reaction: new Map((t ?? []).map(([id, , word, color]) => [id, [word, color]])),
    };
  }, [t]);
}

export type CreatureDisplayNames = {
  /** Every creature display as "Gnoll · Hogger". */
  lookup: Lookup;
  /** The size the server gives a display when the creature's own is 0. */
  scales: Map<number, number>;
};

/** Every creature display (CreatureDisplayInfo) as "model · first creature wearing it". */
export function useCreatureDisplayNames(): CreatureDisplayNames {
  const t = useTopic<[number, string, number][]>("names.creature_displays");
  return useMemo(
    () => ({ lookup: new Lookup((t ?? []).map(([id, n]) => [id, n]), TARGETS.display), scales: new Map((t ?? []).map(([id, , s]) => [id, s])) }),
    [t],
  );
}
