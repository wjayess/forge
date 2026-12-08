// Which editor edits each kind of thing an id can name. A Lookup made with one of these gives
// every IdBox using it ✏ and "✚ New …" (kit/opener.tsx):
//
//   new Lookup(pairs, TARGETS.item)
//
// A new editor adds its line here, and its ids open it from every field at once.

import type { Target } from "../kit/opener";

export const TARGETS = {
  creature: { window: "creatures", thing: "creature" },
  gameobject: { window: "gameobjects", thing: "gameobject" },
  item: { window: "items", thing: "item" },
  quest: { window: "quests", thing: "quest" },
  display: { window: "displays", thing: "display" },
  faction: { window: "factions", thing: "faction" },
  text: { window: "texts", thing: "text" },
} satisfies Record<string, Target>;
