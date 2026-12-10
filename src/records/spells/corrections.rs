//! The server's corrections to a spell: `spell_mod` (a row a spell) and `spell_effect_mod`
//! (a row an effect), which VMaNGOS reads after `spell_template` and whose set columns
//! replace the spell's own (`SpellModMgr::LoadSpellMods`). 523 of Blizzard's spells have the
//! first, 310 the second.
//!
//! The spell editor shows a spell as the server ends up using it ([`Corrections::apply`]), and
//! a column edited there is written to the correction holding it too
//! ([`Corrections::follow`]), or the server would go on using the old value.

use mysql::{Conn, Value};

use crate::changes::history::{History, HistoryError, Item, Row};
use crate::records::record::{self, get, get_mut, int, Record};

const SPELL_MOD: &str = "spell_mod";
const EFFECT_MOD: &str = "spell_effect_mod";
/// The effect a `spell_effect_mod` row corrects (0 = the spell's first).
const EFFECT_INDEX: &str = "EffectIndex";

/// When a correction's column replaces the spell's own, as the server reads it.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Rule {
    /// A whole number at or above 0.
    NotNegative,
    /// Any whole number but -1.
    NotMinusOne,
    /// Any number but -1.
    FloatNotMinusOne,
    /// Any whole number but 0.
    NotZero,
}

impl Rule {
    /// Whether a correction's cell replaces the spell's own value.
    fn in_force(self, cell: &Value) -> bool {
        match (self, cell) {
            (Rule::FloatNotMinusOne, Value::Float(x)) => *x != -1.0,
            (Rule::FloatNotMinusOne, Value::Double(x)) => *x != -1.0,
            (Rule::NotNegative, Value::Int(x)) => *x >= 0,
            (Rule::NotMinusOne, Value::Int(x)) => *x != -1,
            (Rule::NotZero, Value::Int(x)) => *x != 0,
            (Rule::NotZero, Value::UInt(x)) => *x != 0,
            (Rule::NotNegative | Rule::NotMinusOne, Value::UInt(_)) => true,
            _ => false,
        }
    }

    /// What says "the spell's own value".
    fn unset(self) -> i64 {
        match self {
            Rule::NotZero => 0,
            _ => -1,
        }
    }
}

use Rule::{FloatNotMinusOne, NotMinusOne, NotNegative, NotZero};

/// `spell_mod`: (its column, the `spell_template` column it replaces, when).
const SPELL_COLUMNS: [(&str, &str, Rule); 36] = [
    ("procChance", "procChance", NotNegative),
    ("procFlags", "procFlags", NotNegative),
    ("procCharges", "procCharges", NotNegative),
    ("DurationIndex", "durationIndex", NotNegative),
    ("Category", "category", NotNegative),
    ("CastingTimeIndex", "castingTimeIndex", NotNegative),
    ("StackAmount", "stackAmount", NotNegative),
    ("SpellIconID", "spellIconId", NotNegative),
    ("activeIconID", "activeIconId", NotNegative),
    ("manaCost", "manaCost", NotNegative),
    ("Attributes", "attributes", NotNegative),
    ("AttributesEx", "attributesEx", NotNegative),
    ("AttributesEx2", "attributesEx2", NotNegative),
    ("AttributesEx3", "attributesEx3", NotNegative),
    ("AttributesEx4", "attributesEx4", NotNegative),
    ("Custom", "customFlags", NotZero),
    ("InterruptFlags", "interruptFlags", NotNegative),
    ("AuraInterruptFlags", "auraInterruptFlags", NotNegative),
    ("ChannelInterruptFlags", "channelInterruptFlags", NotNegative),
    ("Dispel", "dispel", NotNegative),
    ("Stances", "stances", NotNegative),
    ("StancesNot", "stancesNot", NotNegative),
    ("SpellVisual", "spellVisual1", NotNegative),
    ("ManaCostPercentage", "manaCostPercentage", NotNegative),
    ("StartRecoveryCategory", "startRecoveryCategory", NotNegative),
    ("StartRecoveryTime", "startRecoveryTime", NotNegative),
    ("MaxAffectedTargets", "maxAffectedTargets", NotNegative),
    ("MaxTargetLevel", "maxTargetLevel", NotNegative),
    ("DmgClass", "dmgClass", NotNegative),
    ("rangeIndex", "rangeIndex", NotNegative),
    ("RecoveryTime", "recoveryTime", NotNegative),
    ("CategoryRecoveryTime", "categoryRecoveryTime", NotNegative),
    ("SpellFamilyName", "spellFamilyName", NotNegative),
    ("SpellFamilyFlags", "spellFamilyFlags", NotZero),
    ("Mechanic", "mechanic", NotNegative),
    ("EquippedItemClass", "equippedItemClass", NotMinusOne),
];

/// `spell_effect_mod`: (its column, the `spell_template` column it replaces once the
/// effect's number, 1–3, is put after it, when).
const EFFECT_COLUMNS: [(&str, &str, Rule); 18] = [
    ("Effect", "effect", NotNegative),
    ("EffectDieSides", "effectDieSides", NotMinusOne),
    ("EffectBaseDice", "effectBaseDice", NotNegative),
    ("EffectDicePerLevel", "effectDicePerLevel", FloatNotMinusOne),
    ("EffectRealPointsPerLevel", "effectRealPointsPerLevel", FloatNotMinusOne),
    ("EffectBasePoints", "effectBasePoints", NotMinusOne),
    ("EffectAmplitude", "effectAmplitude", NotNegative),
    ("EffectPointsPerComboPoint", "effectPointsPerComboPoint", FloatNotMinusOne),
    ("EffectChainTarget", "effectChainTarget", NotNegative),
    ("EffectMultipleValue", "effectMultipleValue", FloatNotMinusOne),
    ("EffectMechanic", "effectMechanic", NotNegative),
    ("EffectImplicitTargetA", "effectImplicitTargetA", NotNegative),
    ("EffectImplicitTargetB", "effectImplicitTargetB", NotNegative),
    ("EffectRadiusIndex", "effectRadiusIndex", NotNegative),
    ("EffectApplyAuraName", "effectApplyAuraName", NotNegative),
    ("EffectItemType", "effectItemType", NotNegative),
    ("EffectMiscValue", "effectMiscValue", NotMinusOne),
    ("EffectTriggerSpell", "effectTriggerSpell", NotNegative),
];

/// A number as a whole one.
fn whole(value: &Value) -> i128 {
    match value {
        Value::Int(x) => i128::from(*x),
        Value::UInt(x) => i128::from(*x),
        Value::Float(x) => *x as i128,
        Value::Double(x) => *x as i128,
        _ => 0,
    }
}

fn number(value: &Value) -> f64 {
    match value {
        Value::Float(x) => record::plain(*x),
        Value::Double(x) => *x,
        other => whole(other) as f64,
    }
}

/// `value` in a cell of `cell`'s type (a number stays a number of the cell's own kind).
fn typed(cell: &Value, value: &Value) -> Value {
    match cell {
        Value::Int(_) => Value::Int(whole(value) as i64),
        Value::UInt(_) => Value::UInt(whole(value) as u64),
        Value::Float(_) => Value::Float(number(value) as f32),
        Value::Double(_) => Value::Double(number(value)),
        _ => value.clone(),
    }
}

/// One spell's corrections.
#[derive(Clone, Debug, Default)]
pub struct Corrections {
    /// Its `spell_mod` row and `spell_effect_mod` rows, if any.
    rows: Record,
}

impl Corrections {
    pub fn read(conn: &mut Conn, world: &str, spell: u32) -> Result<Self, HistoryError> {
        Ok(Self { rows: record::load(conn, world, &[(SPELL_MOD, "Id", Value::from(spell)), (EFFECT_MOD, "Id", Value::from(spell))])? })
    }

    /// Every correction cell there is: (table, row, its column, the spell's column, when it
    /// is in force).
    fn cells(&self) -> Vec<(&'static str, usize, &'static str, String, Rule)> {
        let mut out = Vec::new();
        for (at, _) in self.rows.rows(SPELL_MOD).iter().enumerate() {
            out.extend(SPELL_COLUMNS.iter().map(|&(column, replaces, rule)| (SPELL_MOD, at, column, replaces.to_string(), rule)));
        }
        for (at, row) in self.rows.rows(EFFECT_MOD).iter().enumerate() {
            let effect = int(row, EFFECT_INDEX) + 1;
            out.extend(EFFECT_COLUMNS.iter().map(|&(column, replaces, rule)| (EFFECT_MOD, at, column, format!("{replaces}{effect}"), rule)));
        }
        out
    }

    /// Make a spell's row what the server ends up using: each column a correction holds
    /// takes the correction's value.
    pub fn apply(&self, spell: &mut Row) {
        for (table, at, column, replaces, rule) in self.cells() {
            let Some(value) = get(&self.rows.rows(table)[at], column).filter(|value| rule.in_force(value)) else { continue };
            if let Some(cell) = get_mut(spell, &replaces) {
                *cell = typed(cell, value);
            }
        }
    }

    /// The spell's columns a correction holds.
    pub fn held(&self) -> Vec<String> {
        let mut held: Vec<String> = self
            .cells()
            .into_iter()
            .filter(|(table, at, column, _, rule)| get(&self.rows.rows(table)[*at], column).is_some_and(|value| rule.in_force(value)))
            .map(|(.., replaces, _)| replaces)
            .collect();
        held.dedup();
        held
    }

    /// The corrections once these spell columns have changed (`changed`: column, new value):
    /// a correction holding one takes the new value, or lets go of the column when it can't
    /// say that value (the spell's own, which is changed too, is then used).
    fn followed(&self, changed: &[(String, Value)]) -> Record {
        let mut after = self.rows.clone();
        for (table, at, column, replaces, rule) in self.cells() {
            let Some((_, value)) = changed.iter().find(|(c, _)| *c == replaces) else { continue };
            let range = self.rows.limits.get(&(table.to_string(), column.to_string())).copied();
            let Some(cell) = get_mut(&mut after.rows_mut(table)[at], column).filter(|cell| rule.in_force(cell)) else { continue };
            let fits = range.is_none_or(|(least, most)| (i128::from(least)..=i128::from(most)).contains(&whole(value)));
            let new = typed(cell, value);
            *cell = if fits && rule.in_force(&new) { new } else { typed(cell, &Value::Int(rule.unset())) };
        }
        after
    }

    /// The items that make the corrections follow these changed spell columns.
    pub fn follow(&self, h: &mut History, conn: &mut Conn, changed: &[(String, Value)]) -> Result<Vec<Item>, HistoryError> {
        record::diff_record(h, conn, &self.rows, &self.followed(changed))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn corrections() -> Corrections {
        let mut rows = Record::default();
        rows.rows_mut(SPELL_MOD).push(vec![("Id".into(), Value::Int(133)), ("DurationIndex".into(), Value::Int(21)), ("manaCost".into(), Value::Int(-1)), ("Custom".into(), Value::Int(0))]);
        rows.rows_mut(EFFECT_MOD).push(vec![
            ("Id".into(), Value::Int(133)),
            (EFFECT_INDEX.into(), Value::Int(1)),
            ("EffectBasePoints".into(), Value::Int(40)),
            ("EffectMultipleValue".into(), Value::Float(-1.0)),
        ]);
        rows.limits.insert((SPELL_MOD.into(), "DurationIndex".into()), (-2147483648, 2147483647));
        Corrections { rows }
    }

    fn spell() -> Row {
        vec![
            ("durationIndex".into(), Value::UInt(3)),
            ("manaCost".into(), Value::UInt(30)),
            ("customFlags".into(), Value::UInt(4)),
            ("effectBasePoints1".into(), Value::Int(13)),
            ("effectBasePoints2".into(), Value::Int(0)),
            ("effectMultipleValue2".into(), Value::Float(0.5)),
        ]
    }

    #[test]
    fn a_set_correction_replaces_the_spells_own() {
        let mut row = spell();
        corrections().apply(&mut row);
        assert_eq!(get(&row, "durationIndex"), Some(&Value::UInt(21)), "set: it wins, in the spell's own type");
        assert_eq!(get(&row, "effectBasePoints2"), Some(&Value::Int(40)), "the second effect's");
        assert_eq!(get(&row, "effectBasePoints1"), Some(&Value::Int(13)));
        assert_eq!(get(&row, "manaCost"), Some(&Value::UInt(30)), "-1: the spell's own");
        assert_eq!(get(&row, "customFlags"), Some(&Value::UInt(4)), "0: the spell's own");
        assert_eq!(get(&row, "effectMultipleValue2"), Some(&Value::Float(0.5)));
        assert_eq!(corrections().held(), ["durationIndex", "effectBasePoints2"]);
    }

    #[test]
    fn an_edited_column_is_written_to_the_correction_holding_it() {
        let c = corrections();
        let after = c.followed(&[("durationIndex".into(), Value::UInt(8)), ("manaCost".into(), Value::UInt(50)), ("effectBasePoints2".into(), Value::Int(-1))]);
        assert_eq!(get(&after.rows(SPELL_MOD)[0], "DurationIndex"), Some(&Value::Int(8)));
        assert_eq!(get(&after.rows(SPELL_MOD)[0], "manaCost"), Some(&Value::Int(-1)), "not held: left alone");
        assert_eq!(get(&after.rows(EFFECT_MOD)[0], "EffectBasePoints"), Some(&Value::Int(-1)), "-1 can't be said: the spell's own is used");
        let big = c.followed(&[("durationIndex".into(), Value::UInt(4_000_000_000))]);
        assert_eq!(get(&big.rows(SPELL_MOD)[0], "DurationIndex"), Some(&Value::Int(-1)), "too large for the column: it lets go");
    }
}
