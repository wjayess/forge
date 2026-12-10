//! What an item's tooltip says that only the client's files know: the game's own words
//! ([`GameStrings`]), each kind of item's name on the slot and type line (ItemSubClass.dbc), a
//! spell's description with its numbers filled in (Spell.dbc, by benilla's expander: "Increases
//! damage and healing done by magical spells and effects by up to 18."), and an item set with
//! its bonuses (ItemSet.dbc). The spell editor has the same expander write a spell's
//! description from the row it is editing, with the row's range and cast time
//! ([`TooltipTables::spell_as`]).
//!
//! Reading these takes a moment (Spell.dbc is large), so whoever shows a tooltip reads them
//! once, off the main thread ([`crate::web`]'s tooltip does).

use anyhow::Result;
use benilla_formats::{
    Chain, ItemSetCatalog, ItemSubClassCatalog, SpellCastTimeCatalog, SpellCatalog, SpellDisplay, SpellDurationCatalog,
    SpellRadiusCatalog, SpellRangeCatalog, TokenContext,
};

use crate::changes::history::Row;
use crate::records::record::{float, get, int, text};

use super::strings::{fill, GameStrings};

/// The item classes ItemSubClass.dbc has rows for (`item_template.class` 0–15).
const ITEM_CLASSES: std::ops::RangeInclusive<u32> = 0..=15;

/// One kind of item (a class and subclass) as the tooltip names it.
pub struct Kind {
    pub class: u32,
    pub subclass: u32,
    /// "Sword", "Plate", "Quiver".
    pub name: String,
    /// The tooltip leaves the name out (a ring is no "Miscellaneous").
    pub hidden: bool,
}

/// An item set as the tooltip lists it.
pub struct Set {
    pub name: String,
    pub items: Vec<u32>,
    /// (pieces worn, what the bonus does), fewest pieces first; a bonus whose spell has no
    /// description is left out, as the client leaves its line out.
    pub bonuses: Vec<(u32, String)>,
    pub skill: u32,
    pub skill_rank: u32,
}

pub struct TooltipTables {
    strings: GameStrings,
    kinds: ItemSubClassCatalog,
    spells: SpellCatalog,
    durations: SpellDurationCatalog,
    radii: SpellRadiusCatalog,
    ranges: SpellRangeCatalog,
    cast_times: SpellCastTimeCatalog,
    sets: ItemSetCatalog,
}

/// What a spell's tooltip says of a row of the server's `spell_template` that only the
/// client's files know.
#[derive(Debug, PartialEq)]
pub struct SpellAs {
    /// Its description with the `$` tokens filled; `None` = it has none.
    pub text: Option<String>,
    /// Its range in yards, least and most; `None` = its range row is missing.
    pub range: Option<(f32, f32)>,
    /// Its range is the caster's reach in melee, whatever the yards say.
    pub melee: bool,
    /// Its cast time at the level it is learned, in ms (0 = instant).
    pub cast_ms: i32,
}

impl TooltipTables {
    pub fn read(chain: &mut Chain) -> Result<Self> {
        Ok(Self {
            strings: GameStrings::read(chain)?,
            kinds: benilla_formats::load_item_sub_classes(chain)?,
            spells: benilla_formats::load_spell_catalog(chain)?,
            durations: benilla_formats::load_spell_durations(chain)?,
            radii: benilla_formats::load_spell_radii(chain)?,
            ranges: benilla_formats::load_spell_ranges(chain)?,
            cast_times: benilla_formats::load_spell_cast_times(chain)?,
            sets: benilla_formats::load_item_sets(chain)?,
        })
    }

    /// Read the item sets again from these archives (after forge changed them).
    pub fn read_sets(&mut self, chain: &mut Chain) -> Result<()> {
        self.sets = benilla_formats::load_item_sets(chain)?;
        Ok(())
    }

    /// One of the game's own lines of text, by its GlobalStrings key.
    pub fn word(&self, key: &str) -> Option<&str> {
        self.strings.get(key)
    }

    /// Every kind of item the client names.
    pub fn kinds(&self) -> Vec<Kind> {
        ITEM_CLASSES
            .flat_map(|class| self.kinds.subclasses_of(class).into_iter().map(move |subclass| (class, subclass)))
            .filter_map(|(class, subclass)| {
                let name = self.kinds.display_name(class, subclass)?.to_string();
                Some(Kind { class, subclass, name, hidden: self.kinds.hides_name(class, subclass) })
            })
            .collect()
    }

    /// What a spell does, as an item's Use / Equip / Chance on hit line says it: its
    /// description with every `$` token filled in for no caster in particular (level-less,
    /// as a chat link's tooltip). `None` for a spell with no description (the client prints no
    /// line for one, such as a key's "Opening").
    pub fn spell_text(&self, id: u32) -> Option<String> {
        self.describe(self.spells.get(id)?)
    }

    /// A spell's tooltip as `row` would make it read: a row of the server's
    /// `spell_template`, as the spell editor has it edited (the description itself and every
    /// number its tokens read are the row's; another spell's numbers are the client's).
    pub fn spell_as(&self, id: u32, row: &Row) -> SpellAs {
        let mut spell = SpellDisplay { id, ..Default::default() };
        as_edited(&mut spell, row);
        let range = self.ranges.get(spell.range_index);
        SpellAs {
            text: self.describe(&spell),
            range: range.map(|r| (r.min, r.max)),
            melee: range.is_some_and(|r| r.is_melee()),
            cast_ms: self.cast_times.get(int(row, "castingTimeIndex") as u32).map_or(0, |t| t.base_ms),
        }
    }

    /// Take spells read again (after forge changed one).
    pub fn put_spells(&mut self, spells: SpellCatalog) {
        self.spells = spells;
    }

    fn describe(&self, spell: &SpellDisplay) -> Option<String> {
        let description = spell.description.as_deref().filter(|d| !d.is_empty())?;
        let ctx = TokenContext {
            durations: &self.durations,
            radii: &self.radii,
            ranges: Some(&self.ranges),
            level: &|_| 0,
            lookup: &|other| self.spells.get(other),
            mods: None,
            power_cost: &|_| -1,
            power_per_second: &|_| 0,
            unmodified_points: false,
            gender: &|| 0,
            home_area: &|| None,
            global: &|key| self.strings.get(key).map(str::to_string),
            printf: &fill,
        };
        Some(benilla_formats::substitute(description, spell, &ctx)).filter(|text| !text.is_empty())
    }

    pub fn set(&self, id: u32) -> Option<Set> {
        let set = self.sets.set(id)?;
        let mut bonuses: Vec<(u32, String)> =
            set.bonuses.iter().filter_map(|&(pieces, spell)| Some((pieces, self.spell_text(spell)?))).collect();
        bonuses.sort_by_key(|(pieces, _)| *pieces);
        Some(Set {
            name: set.name.clone(),
            items: set.items.clone(),
            bonuses,
            skill: set.required_skill,
            skill_rank: set.required_skill_rank,
        })
    }
}

/// Give a spell the values of a row of the server's `spell_template`: the description and
/// every number a description's `$` tokens can read (a column the row lacks is left).
fn as_edited(spell: &mut SpellDisplay, row: &Row) {
    let has = |column: &str| get(row, column).is_some();
    let whole = |column: &str, into: &mut u32| {
        if has(column) {
            *into = int(row, column) as u32;
        }
    };
    if has("description") {
        spell.description = Some(text(row, "description"));
    }
    whole("durationIndex", &mut spell.duration_index);
    whole("rangeIndex", &mut spell.range_index);
    whole("procChance", &mut spell.proc_chance);
    whole("procCharges", &mut spell.proc_charges);
    whole("stackAmount", &mut spell.stack_amount);
    whole("maxAffectedTargets", &mut spell.max_affected_targets);
    whole("maxTargetLevel", &mut spell.max_target_level);
    whole("baseLevel", &mut spell.base_level);
    whole("maxLevel", &mut spell.max_level);
    whole("spellLevel", &mut spell.spell_level);
    for effect in 0..3 {
        let column = |stem: &str| format!("{stem}{}", effect + 1);
        whole(&column("effect"), &mut spell.effects[effect]);
        whole(&column("effectAmplitude"), &mut spell.effect_amplitude[effect]);
        whole(&column("effectApplyAuraName"), &mut spell.effect_apply_aura[effect]);
        whole(&column("effectRadiusIndex"), &mut spell.effect_radius_index[effect]);
        whole(&column("effectChainTarget"), &mut spell.effect_chain_targets[effect]);
        whole(&column("effectTriggerSpell"), &mut spell.effect_trigger_spell[effect]);
        let signed = |stem: &str, into: &mut i32| {
            if has(&column(stem)) {
                *into = int(row, &column(stem)) as i32;
            }
        };
        signed("effectBasePoints", &mut spell.effect_base_points[effect]);
        signed("effectDieSides", &mut spell.effect_die_sides[effect]);
        signed("effectBaseDice", &mut spell.effect_base_dice[effect]);
        signed("effectMiscValue", &mut spell.effect_misc_value[effect]);
        let real = |stem: &str, into: &mut f32| {
            if has(&column(stem)) {
                *into = float(row, &column(stem)) as f32;
            }
        };
        real("effectMultipleValue", &mut spell.effect_multiple_value[effect]);
        real("dmgMultiplier", &mut spell.damage_multiplier[effect]);
        real("effectPointsPerComboPoint", &mut spell.effect_points_per_combo_point[effect]);
        real("effectRealPointsPerLevel", &mut spell.effect_real_points_per_level[effect]);
        if has(&column("effectDicePerLevel")) {
            spell.effect_dice_per_level[effect] = float(row, &column("effectDicePerLevel")) as i32;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Against the real client (`FORGE_TEST_DATA=<client>/Data`): the words, kinds, a spell's
    /// text with its numbers in, and a set.
    #[test]
    fn the_real_tables_read() {
        let Some(data) = std::env::var_os("FORGE_TEST_DATA") else { return };
        let mut chain = Chain::open(std::path::Path::new(&data)).expect("the client's archives");
        let t = TooltipTables::read(&mut chain).expect("the tooltip's tables");
        assert_eq!(t.word("ITEM_BIND_ON_PICKUP"), Some("Binds when picked up"));
        let kinds = t.kinds();
        let kind = |c, s| kinds.iter().find(|k| k.class == c && k.subclass == s).expect("the kind");
        assert_eq!(kind(2, 7).name, "Sword");
        assert_eq!(kind(4, 4).name, "Plate");
        assert!(kind(4, 0).hidden, "a ring's \"Miscellaneous\" is never printed");
        // Spell 9417 (Increase Spell Dam 12): its `$s1` filled in.
        let text = t.spell_text(9417).expect("its description");
        assert!(text.contains("by up to 12") && !text.contains('$'), "{text}");
        // The same words from an edited row: 14 to 22 damage becomes 100 to 108.
        let row: Row = vec![
            ("description".into(), mysql::Value::Bytes(b"Deals $s1 Fire damage over $d.".to_vec())),
            ("effectBasePoints1".into(), mysql::Value::Int(99)),
            ("effectDieSides1".into(), mysql::Value::Int(9)),
            ("effectBaseDice1".into(), mysql::Value::Int(1)),
            ("durationIndex".into(), mysql::Value::Int(1)),
            ("rangeIndex".into(), mysql::Value::Int(4)),
            ("castingTimeIndex".into(), mysql::Value::Int(5)),
        ];
        let said = SpellAs { text: Some("Deals 100 to 108 Fire damage over 10 sec.".into()), range: Some((0.0, 30.0)), melee: false, cast_ms: 2000 };
        assert_eq!(t.spell_as(133, &row), said);
        // Set 1 (The Gladiator): five pieces and its bonuses in order.
        let set = t.set(1).expect("the set");
        assert_eq!(set.items.len(), 5);
        assert!(set.bonuses.windows(2).all(|w| w[0].0 <= w[1].0));
    }
}
