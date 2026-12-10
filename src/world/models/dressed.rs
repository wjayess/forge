//! A player race's body wearing items, for the item editor's preview (one item) and the item
//! set editor's (the whole set): armour on the body, a helm and shoulders as their own models,
//! a cloak on the back, weapons and a shield in hand. The body is the race's own model with a
//! skin, face and hair picked among what the race has: the same ones each time for the same
//! item or set, so it doesn't change as that is edited.

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};

use benilla_formats::{CreatureModel, NpcAppearance};

use super::{DisplayTables, PreviewModel};
use crate::db::EquipItem;
use crate::records::displays::LookRanges;

/// Where an item shows on a body.
#[derive(Clone, Copy)]
enum Place {
    /// A slot of [`NpcAppearance::equipment`]: head, shoulder, shirt, chest, belt, legs, feet,
    /// wrist, hands, tabard.
    Worn(usize),
    Cloak,
    /// In hand: a slot of [`PreviewModel::held`], and the sheath state that draws it.
    Held(usize, u8),
}

/// Where each `item_template.inventory_type` shows. One not listed shows nothing on a body
/// (a ring, a trinket, a bag, ammo).
const PLACES: &[(u8, Place)] = &[
    (1, Place::Worn(0)),
    (3, Place::Worn(1)),
    (4, Place::Worn(2)),
    (5, Place::Worn(3)),
    (20, Place::Worn(3)),
    (6, Place::Worn(4)),
    (7, Place::Worn(5)),
    (8, Place::Worn(6)),
    (9, Place::Worn(7)),
    (10, Place::Worn(8)),
    (19, Place::Worn(9)),
    (16, Place::Cloak),
    // One-hand, main hand, two-hand.
    (13, Place::Held(0, 1)),
    (21, Place::Held(0, 1)),
    (17, Place::Held(0, 1)),
    // Off hand, shield, held in the off hand.
    (22, Place::Held(1, 1)),
    (14, Place::Held(1, 1)),
    (23, Place::Held(1, 1)),
    // Bow, thrown, gun or crossbow or wand.
    (15, Place::Held(2, 2)),
    (25, Place::Held(2, 2)),
    (26, Place::Held(2, 2)),
];

/// The inventory type of a weapon either hand can hold.
const ONE_HAND: u8 = 13;
/// The sheath state that draws what the main and off hand hold.
const DRAWN: u8 = 1;

impl Place {
    /// Where an item of this inventory type shows.
    fn of(inv_type: u8) -> Option<Place> {
        PLACES.iter().find(|(shown, _)| *shown == inv_type).map(|(_, place)| *place)
    }
}

/// The inventory types that show on a body.
pub fn shown_types() -> impl Iterator<Item = u8> {
    PLACES.iter().map(|(inv_type, _)| *inv_type)
}

/// An item as it's worn: its look, where it goes and how it hangs.
pub struct WornItem {
    /// `ItemDisplayInfo` id.
    pub display: u32,
    /// `item_template.inventory_type`.
    pub inv_type: u8,
    /// `item_template.sheath`.
    pub sheath: u8,
}

/// Who wears it: a race (`ChrRaces` id) and sex (0 male, 1 female).
pub struct Wearer {
    pub race: u8,
    pub sex: u8,
}

impl Wearer {
    /// This body wearing `items`, or `None` when none of them shows on a body or the client
    /// has no such race. `seed` picks its features (the item's entry or the set's id: one body
    /// each). Where two items want one place the later one has it, but a second one-hand
    /// weapon goes to the off hand; with weapons in both the hands and the ranged slot, the
    /// hands' are the ones drawn.
    pub fn wearing(&self, items: &[WornItem], tables: &DisplayTables, seed: u64) -> Option<PreviewModel> {
        let placed: Vec<(&WornItem, Place)> = items.iter().filter_map(|item| Some((item, Place::of(item.inv_type)?))).collect();
        if placed.is_empty() {
            return None;
        }
        let mut body = self.appearance(tables.looks.get(&(self.race, self.sex)), seed);
        let mut shown = PreviewModel::of(
            CreatureModel {
                model_path: self.model_path(tables)?,
                scale: 1.0,
                textures: Default::default(),
                npc_appearance: None,
                blood_display: 0,
                blood_model: -1,
                collision_height: 0.0,
            },
            1.0,
        );
        for (item, place) in placed {
            match place {
                Place::Worn(slot) => body.equipment[slot] = item.display,
                Place::Cloak => shown.cloak = item.display,
                Place::Held(slot, sheath) => {
                    let second = slot == 0 && item.inv_type == ONE_HAND && shown.held[0].display != 0;
                    shown.held[if second { 1 } else { slot }] = EquipItem { display: item.display, inv_type: item.inv_type, sheath: item.sheath };
                    if shown.sheath != DRAWN {
                        shown.sheath = sheath;
                    }
                }
            }
        }
        shown.model.npc_appearance = Some(body);
        Some(shown)
    }

    /// The race's own model: `Character\Human\Male\HumanMale.mdx`.
    fn model_path(&self, tables: &DisplayTables) -> Option<String> {
        let (_, file) = tables.races.as_ref()?.names(u32::from(self.race))?;
        let sex = if self.sex == 1 { "Female" } else { "Male" };
        Some(format!("Character\\{file}\\{sex}\\{file}{sex}.mdx"))
    }

    /// A body with nothing on: its features picked by `seed` within what the race and sex have
    /// (`ranges`; without them, the first of each).
    fn appearance(&self, ranges: Option<&LookRanges>, seed: u64) -> NpcAppearance {
        let pick = |what: &str, among: u32| -> u8 {
            let mut h = DefaultHasher::new();
            (seed, self.race, self.sex, what).hash(&mut h);
            (h.finish() % u64::from(among.max(1))) as u8
        };
        let none = LookRanges::default();
        let r = ranges.unwrap_or(&none);
        let skin = pick("skin", r.skins);
        let hair_style = pick("hair", r.hair_styles);
        NpcAppearance {
            race: self.race,
            sex: self.sex,
            skin,
            face: pick("face", r.faces.get(&u32::from(skin)).copied().unwrap_or(0)),
            hair_style,
            hair_color: pick("hair colour", r.hair_colors.get(&u32::from(hair_style)).copied().unwrap_or(0)),
            facial_hair: pick("facial hair", r.facial_hair),
            equipment: [0; 10],
            bake_name: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn features_stay_within_what_the_race_has() {
        let ranges = LookRanges {
            skins: 3,
            faces: [(0, 2), (1, 4), (2, 1)].into(),
            hair_styles: 5,
            hair_colors: (0..5).map(|style| (style, 2)).collect(),
            facial_hair: 0,
        };
        let who = Wearer { race: 1, sex: 0 };
        for seed in 0..200 {
            let a = who.appearance(Some(&ranges), seed);
            assert!(a.skin < 3 && a.hair_style < 5 && a.hair_color < 2 && a.facial_hair == 0);
            assert!(u32::from(a.face) < ranges.faces[&u32::from(a.skin)]);
            // The same item gets the same body.
            let again = who.appearance(Some(&ranges), seed);
            assert_eq!((a.skin, a.face, a.hair_style, a.hair_color), (again.skin, again.face, again.hair_style, again.hair_color));
        }
        // Without the tables: the first of each.
        let bare = who.appearance(None, 7);
        assert_eq!((bare.skin, bare.face, bare.hair_style), (0, 0, 0));
    }

    #[test]
    fn each_shown_type_has_one_place() {
        let mut seen: Vec<u8> = shown_types().collect();
        let n = seen.len();
        seen.sort_unstable();
        seen.dedup();
        assert_eq!(seen.len(), n);
    }
}
