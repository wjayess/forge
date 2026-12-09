// What every part of the display editor uses: what forge sends, the names ids are looked up
// in, and the rules a display's numbers follow.

import { int, RecordData, rows, rowsMut, sameRow, setText, text } from "../../data/record";
import { TARGETS } from "../../data/targets";
import type { Ctx, RowCtx } from "../../editor/spec";
import { Lookup, Option } from "../../kit/boxes";
import { ListItem } from "../../kit/recordlist";

export const INFO = "dbc:CreatureDisplayInfo";
export const EXTRA = "dbc:CreatureDisplayInfoExtra";
export const ADDON = "creature_display_info_addon";
/** The client build VMaNGOS serves (1.12.1): the addon row it uses is the newest at or below it. */
const BUILD = 5875;

// ── What forge sends ────────────────────────────────────────────────────────────────────────────

export type Catalog = {
  /** id, list text ("Gnoll · Hogger"), creatures wearing it, has a humanoid look */
  displays: [number, string, number, boolean][];
  /** id, name, path, the model's own scale */
  models: [number, string, string, number][];
  /** id, name, and its hello / goodbye / annoyed sound kits */
  voices: [number, string, number, number, number][];
  sound_sets: [number, string][];
  /** The sound kits that have files to play. */
  kits: number[];
  /** model → the skin sets its displays use, most used first */
  skins: [number, [string, string, string][]][];
  item_looks: [number, string][];
  looks: { race: number; sex: number; skins: number; faces: [number, number][]; hair_styles: number; hair_colors: [number, number][]; facial_hair: number }[];
};

/** What a loaded display has besides its rows. */
export type Extra = {
  /** Creatures wearing it (entry, name). */
  users: [number, string][];
  /** Other displays sharing its humanoid look. */
  extra_shared: number[];
  /** The id a new humanoid look (or a copy of a shared one) gets. */
  next_extra: number;
};
export type C = Ctx<Extra>;
export type RC = RowCtx<Extra>;

/** The creature whose ✏ opened the editor: Save can make a copy just for it. */
export type From = { entry: number; name: string; column: string };

/** The catalog as the editor uses it. */
export function names(cat: Catalog | undefined) {
  const c: Catalog = cat ?? { displays: [], models: [], voices: [], sound_sets: [], kits: [], skins: [], item_looks: [], looks: [] };
  const users = (n: number, humanoid: boolean) =>
    (humanoid ? "Humanoid · " : "") + (n === 0 ? "worn by no creature" : n === 1 ? "worn by 1 creature" : `worn by ${n} creatures`);
  const items: ListItem[] = c.displays.map(([id, t, n, h]) => {
    const more = users(n, h);
    return { id, text: t, lc: t.toLowerCase(), more: more[0].toUpperCase() + more.slice(1) };
  });
  return {
    items,
    displays: new Lookup(c.displays.map(([id, t]) => [id, t]), TARGETS.display),
    models: new Lookup(c.models.map(([id, n]) => [id, n]), TARGETS.model),
    model: new Map(c.models.map(([id, name, path, scale]) => [id, { name, path, scale }])),
    itemLooks: new Lookup(c.item_looks, TARGETS.itemLook),
    voices: [{ value: 0, label: "None" }, ...c.voices.map(([id, n]) => ({ value: id, label: n }))] as Option[],
    voice: new Map(c.voices.map(([id, , hello, goodbye, pissed]) => [id, { hello, goodbye, pissed }])),
    soundSets: [{ value: 0, label: "The model's own" }, ...c.sound_sets.map(([id, n]) => ({ value: id, label: `Like ${n}` }))] as Option[],
    kits: new Set(c.kits),
    skins: new Map(c.skins),
    looks: new Map(c.looks.map((l) => [`${l.race}/${l.sex}`, l])),
  };
}
export type Names = ReturnType<typeof names>;

// ── Rules ───────────────────────────────────────────────────────────────────────────────────────

/** The addon row the server uses (newest build ≤ 1.12.1's); −1 = none. */
export function addonRow(rec: RecordData): number {
  let at = -1;
  rows(rec, ADDON).forEach((r, i) => {
    if (int(r, "build") <= BUILD && (at < 0 || int(r, "build") > int(rows(rec, ADDON)[at], "build"))) at = i;
  });
  return at;
}

/** The humanoid look was changed while other displays share it. */
export function sharedLookChanged(c: C): boolean {
  const was = rows(c.loaded.record, EXTRA)[0];
  const is = rows(c.rec, EXTRA)[0];
  return c.loaded.extra_shared.length > 0 && !!was && !!is && !sameRow(was, is) && int(was, "ID") === int(is, "ID");
}

/** The humanoid look's values a baked texture paints over: race and sex (a bake is one body),
 *  skin, face, hair and facial hair, and the items painted onto the body (shirt, chest, belt,
 *  legs, feet, wrists, hands, tabard; a helm and shoulders are models of their own). */
const BAKED = ["Race", "Sex", "SkinColor", "FaceType", "HairStyle", "HairColor", "FacialHair", "Equipment2", "Equipment3", "Equipment4", "Equipment5", "Equipment6", "Equipment7", "Equipment8", "Equipment9"];

/** A change a baked texture would hide clears it, silently (it's only a file name: Revert or
 *  undo restore it). Only the moment a value changes: a bake typed in again (Advanced) stays. */
export function followBake(before: RecordData, after: RecordData) {
  const was = rows(before, EXTRA)[0];
  const is = rows(after, EXTRA)[0];
  if (!was || !is || text(is, "BakeName") === "") return;
  if (BAKED.some((c) => int(was, c) !== int(is, c))) setText(rowsMut(after, EXTRA)[0], "BakeName", "");
}

/** The race and sex a character model's path says ("Character\Orc\Female\OrcFemale.mdx"). */
export function raceSexOf(path: string): [number, number] {
  const p = path.toLowerCase();
  const races: [string, number][] = [["\\human\\", 1], ["\\orc\\", 2], ["\\dwarf\\", 3], ["\\nightelf\\", 4], ["\\scourge\\", 5], ["\\tauren\\", 6], ["\\gnome\\", 7], ["\\troll\\", 8], ["\\goblin\\", 9]];
  return [races.find(([k]) => p.includes(k))?.[1] ?? 1, p.includes("\\female\\") ? 1 : 0];
}

export const RACES: Option[] = ["Human", "Orc", "Dwarf", "Night Elf", "Undead", "Tauren", "Gnome", "Troll", "Goblin"].map((label, i) => ({ value: i + 1, label }));
export const SLOTS = ["Head", "Shoulders", "Shirt", "Chest", "Belt", "Legs", "Feet", "Wrists", "Hands", "Tabard"];

export const PREVIEW_HELP =
  "The display as it is now, edits included, drawn as the world draws creatures. It stands where the camera is in the world, so it's lit like that place.\n\n" +
  "Drag it with the left mouse button to turn it (left and right) or look over and under it (up and down, up to 70°), with the right one to slide the view (never far from the model); scroll over it to zoom. Recenter puts the view back. Enlarge shows it big, with the same controls.\n\n" +
  "Not shown: opacity (forge draws every creature solid).";
