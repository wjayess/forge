// Every kind of thing an id can name, and which editor edits it. Every Lookup is made with
// one of these (kit/opener.tsx), so every IdBox naming one has the same ✏ and "✚ New …":
//
//   new Lookup(pairs, TARGETS.item)
//
// A line with a `window` opens that editor; one without has its ✏ greyed out. A new editor
// gives its line a window, and its ids open it from every field at once. A text is edited in
// place, right under its id box, so its line has no window and its boxes no ✏ (`makeHere`).

import type { Target } from "../kit/opener";

export const TARGETS = {
  // Edited in their own editors.
  creature: { thing: "creature", window: "creatures" },
  gameobject: { thing: "gameobject", window: "gameobjects" },
  item: { thing: "item", window: "items" },
  quest: { thing: "quest", window: "quests" },
  display: { thing: "display", window: "displays" },
  faction: { thing: "faction", window: "factions" },
  condition: { thing: "condition", window: "conditions" },
  itemSet: { thing: "item set", window: "itemsets" },
  suffix: { thing: "random suffix", window: "suffixes" },
  enchant: { thing: "enchantment", window: "enchants" },
  spell: { thing: "spell", window: "spells" },
  // Edited in place, under the id box that names it (the inline text editor, lists/text/).
  text: { thing: "text" },
  // No editor yet.
  skill: { thing: "skill" },
  area: { thing: "zone" },
  map: { thing: "map" },
  questSort: { thing: "quest category" },
  lock: { thing: "lock" },
  emote: { thing: "emote" },
  model: { thing: "model" },
  itemLook: { thing: "item look" },
  objectModel: { thing: "gameobject model" },
  itemModel: { thing: "item model" },
  sound: { thing: "sound" },
  taxiPath: { thing: "flight path" },
  mail: { thing: "mail template" },
  glow: { thing: "glow" },
  petSpells: { thing: "pet spell list" },
  blood: { thing: "blood" },
  spellFocus: { thing: "spell focus" },
  castTime: { thing: "cast time" },
  duration: { thing: "duration" },
  range: { thing: "range" },
  radius: { thing: "radius" },
  spellIcon: { thing: "spell icon" },
  language: { thing: "language" },
  auctionHouse: { thing: "auction house" },
  pageLook: { thing: "page look" },
  areaTrigger: { thing: "area trigger" },
  gameEvent: { thing: "game event" },
  page: { thing: "text page" },
  // A script: its id alone doesn't say which table it is in, so only a field that knows the
  // table opens it (a step's generic script: `genericTarget` in lists/scripts/shared.tsx).
  script: { thing: "script" },
  // Edited inside the record that has them (a creature's weapons, gossip, spell list), so
  // there is no window to open.
  weaponSet: { thing: "weapon set" },
  gossipMenu: { thing: "gossip menu" },
  spellList: { thing: "spell list" },
} satisfies Record<string, Target>;
