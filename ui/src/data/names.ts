// Names every editor looks ids up in, from topics forge keeps current (src/web/names.rs,
// src/web/lists.rs): the client's tables, quest titles, creature names, what opens each lock,
// the names forge gives shared lists. Each hook returns the same lookups until forge sends
// new ones.

import { useEffect, useMemo, useState } from "react";
import { call, useTopic, type AppState } from "../bridge";
import { Lookup } from "../kit/boxes";
import type { Target } from "../kit/opener";
import { TARGETS } from "./targets";

type Pairs = [number, string][];

/** The client tables `names.dbc` carries (its key: [what the page calls it, what its ids
 *  name]; data/targets.ts). */
const DBC = {
  spells: TARGETS.spell,
  factions: TARGETS.faction,
  skills: TARGETS.skill,
  zones: TARGETS.area,
  maps: TARGETS.map,
  itemSets: TARGETS.itemSet,
  questSorts: TARGETS.questSort,
  emotes: TARGETS.emote,
  sounds: TARGETS.sound,
  taxiPaths: TARGETS.taxiPath,
  mails: TARGETS.mail,
  suffixes: TARGETS.suffix,
  petSpells: TARGETS.petSpells,
  bloods: TARGETS.blood,
  spellFocus: TARGETS.spellFocus,
  languages: TARGETS.language,
  auctionHouses: TARGETS.auctionHouse,
  pageLooks: TARGETS.pageLook,
} satisfies Record<string, Target>;

/** The topic's key for one of them ("itemSets" → "item_sets"). */
const snake = (k: string) => k.replace(/[A-Z]/g, (c) => "_" + c.toLowerCase());

/** One Lookup per client table; and the quest types (QuestInfo.dbc: Elite, Group, Dungeon …),
 *  a plain dropdown's options. */
export type DbcNames = { [K in keyof typeof DBC]: Lookup } & { questTypes: Pairs };

/** The client's tables' names (every caller shares the same lookups until forge sends new
 *  ones: after a faction change). */
export function useDbcNames(): DbcNames {
  const t = useTopic<Record<string, Pairs>>("names.dbc");
  return useMemo(() => {
    const all = Object.fromEntries(Object.entries(DBC).map(([k, target]) => [k, new Lookup(t?.[snake(k)] ?? [], target)]));
    return { ...all, questTypes: t?.quest_types ?? [] } as DbcNames;
  }, [t]);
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
  return useMemo(() => ({ types: t?.types ?? [], locks: new Lookup(t?.locks ?? [], TARGETS.lock) }), [t]);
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
  return useMemo(() => new Lookup(t ?? [], TARGETS.objectModel), [t]);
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

export type WorldNames = {
  /** Game events (`game_event`): "Midsummer Fire Festival". */
  events: Lookup;
  /** Area triggers (`areatrigger_template`): "Stormwind - Visitor's Center". */
  triggers: Lookup;
  /** Random suffix lists (`item_enchantment_template`), by their suffixes: "of the Bear, of
   *  the Eagle and 18 more". */
  suffixes: Lookup;
};

type World = { events: Pairs; triggers: Pairs; suffixes: [number, number[]][] };

/** What `names.world` last answered, and the history it was asked at. */
let world: { at: number; p: Promise<World> } | null = null;

/** A suffix list said by its first two suffixes. */
const suffixList = (ids: number[], names: Lookup) => {
  const said = ids.slice(0, 2).map((id) => names.name(id) ?? `suffix ${id}`);
  return ids.length > 2 ? `${said.join(", ")} and ${ids.length - 2} more` : said.join(" and ");
};

/** Game events, area triggers and random suffix lists with their names (the world
 *  database's, read again after each change). */
export function useWorldNames(): WorldNames {
  const history = useTopic<AppState>("app")?.history ?? 0;
  const dbc = useDbcNames();
  const [got, setGot] = useState<World | null>(null);
  useEffect(() => {
    if (!world || world.at !== history) {
      const p = call<World>("names.world", {});
      world = { at: history, p };
      p.catch(() => (world = null));
    }
    let live = true;
    world.p.then((v) => live && setGot(v), () => {});
    return () => {
      live = false;
    };
  }, [history]);
  return useMemo(
    () => ({
      events: new Lookup(got?.events ?? [], TARGETS.gameEvent),
      triggers: new Lookup(got?.triggers ?? [], TARGETS.areaTrigger),
      suffixes: new Lookup((got?.suffixes ?? []).map(([id, ids]) => [id, suffixList(ids, dbc.suffixes)]), TARGETS.suffix),
    }),
    [got, dbc],
  );
}
