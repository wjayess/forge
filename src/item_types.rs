//! What `item_template`'s numbers mean (VMaNGOS `ItemPrototype.h`, `SharedDefines.h`, 1.12):
//! classes and subclasses, equip slots, quality colours, binding, stats, spell triggers, flags
//! and the smaller lists, for the item editor ([`crate::item_editor`]).

use bevy_egui::egui;

/// `class` → name, and its subclasses (`subclass` → name).
pub const CLASSES: &[(i64, &str, &[(i64, &str)])] = &[
    (0, "Consumable", &[(0, "Consumable")]),
    (
        1,
        "Container",
        &[(0, "Bag"), (1, "Soul bag"), (2, "Herb bag"), (3, "Enchanting bag")],
    ),
    (
        2,
        "Weapon",
        &[
            (0, "One-handed axe"),
            (1, "Two-handed axe"),
            (2, "Bow"),
            (3, "Gun"),
            (4, "One-handed mace"),
            (5, "Two-handed mace"),
            (6, "Polearm"),
            (7, "One-handed sword"),
            (8, "Two-handed sword"),
            (9, "Obsolete"),
            (10, "Staff"),
            (11, "Exotic"),
            (12, "Exotic (two-handed)"),
            (13, "Fist weapon"),
            (14, "Miscellaneous"),
            (15, "Dagger"),
            (16, "Thrown"),
            (17, "Spear"),
            (18, "Crossbow"),
            (19, "Wand"),
            (20, "Fishing pole"),
        ],
    ),
    (3, "Gem (unused)", &[(0, "Gem")]),
    (
        4,
        "Armor",
        &[
            (0, "Miscellaneous"),
            (1, "Cloth"),
            (2, "Leather"),
            (3, "Mail"),
            (4, "Plate"),
            (5, "Buckler"),
            (6, "Shield"),
            (7, "Libram"),
            (8, "Idol"),
            (9, "Totem"),
        ],
    ),
    (5, "Reagent", &[(0, "Reagent")]),
    (
        6,
        "Projectile",
        &[(0, "Wand (unused)"), (1, "Bolt (unused)"), (2, "Arrow"), (3, "Bullet"), (4, "Thrown (unused)")],
    ),
    (
        7,
        "Trade goods",
        &[(0, "Trade goods"), (1, "Parts"), (2, "Explosives"), (3, "Devices")],
    ),
    (8, "Generic", &[(0, "Generic")]),
    (
        9,
        "Recipe",
        &[
            (0, "Book"),
            (1, "Leatherworking pattern"),
            (2, "Tailoring pattern"),
            (3, "Engineering schematic"),
            (4, "Blacksmithing plans"),
            (5, "Cooking recipe"),
            (6, "Alchemy recipe"),
            (7, "First aid manual"),
            (8, "Enchanting formula"),
            (9, "Fishing manual"),
        ],
    ),
    (10, "Money", &[(0, "Money")]),
    (
        11,
        "Quiver",
        &[(0, "Quiver (unused)"), (1, "Quiver (unused)"), (2, "Quiver"), (3, "Ammo pouch")],
    ),
    (12, "Quest", &[(0, "Quest")]),
    (13, "Key", &[(0, "Key"), (1, "Lockpick")]),
    (14, "Permanent", &[(0, "Permanent")]),
    (15, "Junk", &[(0, "Junk")]),
];

pub fn class_name(c: i64) -> String {
    CLASSES
        .iter()
        .find(|x| x.0 == c)
        .map_or_else(|| format!("class {c}"), |x| x.1.to_string())
}

pub fn subclasses(c: i64) -> &'static [(i64, &'static str)] {
    CLASSES.iter().find(|x| x.0 == c).map_or(&[], |x| x.2)
}

/// "Weapon › Dagger".
pub fn kind_name(c: i64, s: i64) -> String {
    match subclasses(c).iter().find(|x| x.0 == s) {
        Some((_, n)) if subclasses(c).len() > 1 => format!("{} › {n}", class_name(c)),
        Some(_) => class_name(c),
        None => format!("{} › subclass {s}", class_name(c)),
    }
}

/// `inventory_type`: where it's worn or held.
pub const SLOTS: &[(i64, &str)] = &[
    (0, "Not equipped"),
    (1, "Head"),
    (2, "Neck"),
    (3, "Shoulder"),
    (4, "Shirt"),
    (5, "Chest"),
    (20, "Chest (robe)"),
    (6, "Waist"),
    (7, "Legs"),
    (8, "Feet"),
    (9, "Wrist"),
    (10, "Hands"),
    (11, "Finger"),
    (12, "Trinket"),
    (16, "Back"),
    (19, "Tabard"),
    (13, "One-hand"),
    (21, "Main hand"),
    (22, "Off hand (weapon)"),
    (17, "Two-hand"),
    (14, "Shield"),
    (23, "Held in off hand"),
    (15, "Ranged (bow)"),
    (26, "Ranged (gun, crossbow, wand)"),
    (25, "Thrown"),
    (24, "Ammo"),
    (28, "Relic"),
    (18, "Bag"),
    (27, "Quiver"),
];

pub fn slot_name(t: i64) -> String {
    SLOTS
        .iter()
        .find(|x| x.0 == t)
        .map_or_else(|| format!("slot {t}"), |x| x.1.to_string())
}

/// `quality`: name and the client's colour (`ItemQualityColors`).
pub const QUALITIES: &[(i64, &str, [u8; 3])] = &[
    (0, "Poor", [0x9d, 0x9d, 0x9d]),
    (1, "Common", [0xff, 0xff, 0xff]),
    (2, "Uncommon", [0x1e, 0xff, 0x00]),
    (3, "Rare", [0x00, 0x70, 0xdd]),
    (4, "Epic", [0xa3, 0x35, 0xee]),
    (5, "Legendary", [0xff, 0x80, 0x00]),
    (6, "Artifact", [0xe6, 0xcc, 0x80]),
];

pub fn quality_color(q: i64) -> egui::Color32 {
    let c = QUALITIES.iter().find(|x| x.0 == q).map_or([0xff; 3], |x| x.2);
    egui::Color32::from_rgb(c[0], c[1], c[2])
}

/// `bonding`.
pub const BONDING: &[(i64, &str)] = &[
    (0, "Doesn't bind"),
    (1, "Binds when picked up"),
    (2, "Binds when equipped"),
    (3, "Binds when used"),
    (4, "Quest item"),
];

/// `stat_type1..10` (`ItemModType`).
pub const STATS: &[(i64, &str)] = &[
    (7, "Stamina"),
    (4, "Strength"),
    (3, "Agility"),
    (5, "Intellect"),
    (6, "Spirit"),
    (1, "Health"),
    (0, "Mana"),
];

/// `spelltrigger_1..5`.
pub const TRIGGERS: &[(i64, &str)] = &[(0, "Use"), (1, "Equip"), (2, "Chance on hit")];

/// `dmg_type1..5` and resistances: schools.
pub const SCHOOLS: &[(i64, &str)] = &[
    (0, "Physical"),
    (1, "Holy"),
    (2, "Fire"),
    (3, "Nature"),
    (4, "Frost"),
    (5, "Shadow"),
    (6, "Arcane"),
];

/// `flags` (`ItemPrototypeFlags`), with what each does.
pub const FLAGS: &[(&str, i64, &str)] = &[
    ("flags", 0x2, "Conjured"),
    ("flags", 0x4, "Can be opened"),
    ("flags", 0x10, "Deprecated"),
    ("flags", 0x20, "Indestructible"),
    ("flags", 0x40, "Player cast"),
    ("flags", 0x80, "No equip cooldown"),
    ("flags", 0x200, "Wrapper"),
    ("flags", 0x400, "Ignores bag space"),
    ("flags", 0x800, "Party loot"),
    ("flags", 0x2000, "Charter"),
    ("flags", 0x4000, "Has text"),
    ("flags", 0x8000, "Can't be disenchanted"),
    ("flags", 0x10000, "Real-time duration"),
    ("flags", 0x20000, "No creator name"),
    ("flags", 0x80000, "Unique equipped"),
];

pub const FLAG_HELP: &str = "Conjured: made by a spell (a mage's food); gone after a while offline.\n\
Can be opened: right-click opens its contents (its loot).\n\
Deprecated: shown with a red icon.\n\
Indestructible: can't be destroyed (totems).\n\
No equip cooldown: its Use works right after equipping.\n\
Wrapper: wraps another item (gift wrap).\n\
Party loot: everyone in the party can loot one.\n\
Charter: a guild charter.\n\
Has text: it can be read.\n\
Can't be disenchanted.\n\
Real-time duration: its duration counts down offline too.\n\
No creator name: made items don't say who made them.\n\
Unique equipped: only one can be worn at a time (VMaNGOS checks it; the 1.12 client doesn't).";

/// `extra_flags` (`ItemExtraFlags`, VMaNGOS' own).
pub const EXTRA_FLAGS: &[(&str, i64, &str)] = &[
    ("extra_flags", 0x1, "Mail stationery"),
    ("extra_flags", 0x2, "Drops whatever the quest status"),
    ("extra_flags", 0x4, "Not obtainable"),
];

/// `bag_family`.
pub const BAG_FAMILIES: &[(i64, &str)] = &[
    (0, "Any item"),
    (1, "Arrows"),
    (2, "Bullets"),
    (3, "Soul shards"),
    (6, "Herbs"),
    (7, "Enchanting supplies"),
    (8, "Engineering supplies"),
    (9, "Keys"),
];

/// `material`: the sound it makes.
pub const MATERIALS: &[(i64, &str)] = &[
    (-1, "Consumable"),
    (0, "None"),
    (1, "Metal"),
    (2, "Wood"),
    (3, "Liquid"),
    (4, "Jewelry"),
    (5, "Chain"),
    (6, "Plate"),
    (7, "Cloth"),
    (8, "Leather"),
];

/// `sheath`: where a weapon rests.
pub const SHEATHS: &[(i64, &str)] = &[
    (0, "None"),
    (1, "Main hand (back)"),
    (2, "Off hand (back)"),
    (3, "Large weapon, left"),
    (4, "Large weapon, right"),
    (5, "Hip, left"),
    (6, "Hip, right"),
    (7, "Shield"),
];

/// `food_type`: what a hunter's pet will eat.
pub const FOODS: &[(i64, &str)] = &[
    (0, "Not pet food"),
    (1, "Meat"),
    (2, "Fish"),
    (3, "Cheese"),
    (4, "Bread"),
    (5, "Fungus"),
    (6, "Fruit"),
];

/// `ammo_type`: the ammo a ranged weapon fires.
pub const AMMO: &[(i64, &str)] = &[(0, "None"), (2, "Arrows"), (3, "Bullets")];

/// `page_material`: the page's background.
pub const PAGE_MATERIALS: &[(i64, &str)] = &[
    (0, "None"),
    (1, "Parchment"),
    (2, "Stone"),
    (3, "Marble"),
    (4, "Silver"),
    (5, "Bronze"),
    (6, "Valentine"),
];

/// `required_reputation_rank`.
pub const REP_RANKS: &[(i64, &str)] = &[
    (0, "Hated"),
    (1, "Hostile"),
    (2, "Unfriendly"),
    (3, "Neutral"),
    (4, "Friendly"),
    (5, "Honored"),
    (6, "Revered"),
    (7, "Exalted"),
];

/// `required_honor_rank`: PvP ranks (Alliance / Horde titles).
pub const HONOR_RANKS: &[(i64, &str)] = &[
    (0, "None"),
    (5, "Private / Scout"),
    (6, "Corporal / Grunt"),
    (7, "Sergeant / Sergeant"),
    (8, "Master Sergeant / Senior Sergeant"),
    (9, "Sergeant Major / First Sergeant"),
    (10, "Knight / Stone Guard"),
    (11, "Knight-Lieutenant / Blood Guard"),
    (12, "Knight-Captain / Legionnaire"),
    (13, "Knight-Champion / Centurion"),
    (14, "Lieutenant Commander / Champion"),
    (15, "Commander / Lieutenant General"),
    (16, "Marshal / General"),
    (17, "Field Marshal / Warlord"),
    (18, "Grand Marshal / High Warlord"),
];

/// `allowable_race` bits.
pub const RACE_BITS: &[(&str, i64, &str)] = &[
    ("allowable_race", 1, "Human"),
    ("allowable_race", 4, "Dwarf"),
    ("allowable_race", 8, "Night Elf"),
    ("allowable_race", 64, "Gnome"),
    ("allowable_race", 2, "Orc"),
    ("allowable_race", 16, "Undead"),
    ("allowable_race", 32, "Tauren"),
    ("allowable_race", 128, "Troll"),
];
pub const ALL_RACES: i64 = 255;
pub const ALLIANCE: i64 = 1 | 4 | 8 | 64;
pub const HORDE: i64 = 2 | 16 | 32 | 128;

/// `allowable_class` bits.
pub const CLASS_BITS: &[(&str, i64, &str)] = &[
    ("allowable_class", 1, "Warrior"),
    ("allowable_class", 2, "Paladin"),
    ("allowable_class", 4, "Hunter"),
    ("allowable_class", 8, "Rogue"),
    ("allowable_class", 16, "Priest"),
    ("allowable_class", 64, "Shaman"),
    ("allowable_class", 128, "Mage"),
    ("allowable_class", 256, "Warlock"),
    ("allowable_class", 1024, "Druid"),
];
pub const ALL_CLASSES: i64 = 1 | 2 | 4 | 8 | 16 | 64 | 128 | 256 | 1024;

/// Whether a race or class mask lets everyone use it (−1, 0, or every bit).
pub fn everyone(v: i64, all: i64) -> bool {
    v <= 0 || v & all == all
}

/// Damage per second of a weapon's damage ranges (`dmg_min/max1..5`) at `delay` ms.
pub fn dps(ranges: &[(f64, f64)], delay_ms: i64) -> Option<f64> {
    if delay_ms <= 0 {
        return None;
    }
    let sum: f64 = ranges.iter().map(|(a, b)| (a + b) / 2.0).sum();
    (sum > 0.0).then(|| sum / (delay_ms as f64 / 1000.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_and_dps() {
        assert_eq!(kind_name(2, 15), "Weapon › Dagger");
        assert_eq!(kind_name(12, 0), "Quest");
        assert_eq!(slot_name(17), "Two-hand");
        assert!(everyone(-1, ALL_CLASSES));
        assert!(everyone(32767, ALL_CLASSES));
        assert!(!everyone(8, ALL_CLASSES));
        // 2–4 and 1–3 every 2 s: (3 + 2) / 2 = 2.5 per second.
        assert_eq!(dps(&[(2.0, 4.0), (1.0, 3.0)], 2000), Some(2.5));
        assert_eq!(dps(&[(0.0, 0.0)], 2000), None);
    }
}
