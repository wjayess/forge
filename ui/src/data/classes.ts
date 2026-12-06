// The 1.12 classes and races as bits of a mask (ChrClasses.dbc / ChrRaces.dbc ids as 1 << (id − 1)):
// item_template.allowable_class / allowable_race, quest_template.RequiredClasses / RequiredRaces.

export const CLASS_BITS: [number, string][] = [
  [1, "Warrior"], [2, "Paladin"], [4, "Hunter"], [8, "Rogue"], [16, "Priest"],
  [64, "Shaman"], [128, "Mage"], [256, "Warlock"], [1024, "Druid"],
];
export const RACE_BITS: [number, string][] = [
  [1, "Human"], [4, "Dwarf"], [8, "Night Elf"], [64, "Gnome"],
  [2, "Orc"], [16, "Undead"], [32, "Tauren"], [128, "Troll"],
];
export const ALL_CLASSES = CLASS_BITS.reduce((m, [b]) => m | b, 0);
export const ALL_RACES = 255;
export const ALLIANCE = 1 | 4 | 8 | 64;
export const HORDE = 2 | 16 | 32 | 128;

/** A mask that lets everyone in: none set (0 or −1) or every one. */
export const everyone = (v: number, all: number) => v <= 0 || (v & all) === all;
