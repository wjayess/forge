//! What names a spell: the items casting it, the enchantments made of it, the creatures
//! whose spell list has it or who teach it, and the spells triggering it. Read with a spell
//! for its editor's Used by, each a line that opens its own editor.

use mysql::prelude::Queryable;
use mysql::Conn;

use crate::changes::history::{q, HistoryError};
use crate::client::dbc_table::id_of;
use crate::client::schemas::SPELL_ITEM_ENCHANTMENT;
use crate::client::tables::Client;
use crate::records::enchants::EFFECTS;
use crate::records::record::{int, text};

/// At most this many of a kind are read.
const SHOWN: usize = 100;
/// The enchantment effects made of a spell, the spell in the effect's `Arg` (a chance on
/// hit, a spell cast while worn).
const SPELL_EFFECTS: [i64; 2] = [1, 3];

/// One thing naming a spell.
#[derive(Clone, Debug, PartialEq)]
pub enum UsedBy {
    /// An item casting it (entry, name).
    Item(u32, String),
    /// An enchantment made of it (id, tooltip line).
    Enchant(u32, String),
    /// A creature whose spell list has it (entry, name).
    Caster(u32, String),
    /// A creature teaching it (entry, name).
    Trainer(u32, String),
    /// A spell triggering it (entry, name with its rank).
    Spell(u32, String),
}

impl UsedBy {
    /// What the page calls its kind (`UserLines`: the editor its ✏ opens).
    pub fn kind(&self) -> &'static str {
        match self {
            UsedBy::Item(..) => "item",
            UsedBy::Enchant(..) => "enchantment",
            UsedBy::Caster(..) | UsedBy::Trainer(..) => "creature",
            UsedBy::Spell(..) => "spell",
        }
    }

    pub fn id(&self) -> u32 {
        match self {
            UsedBy::Item(id, _) | UsedBy::Enchant(id, _) | UsedBy::Caster(id, _) | UsedBy::Trainer(id, _) | UsedBy::Spell(id, _) => *id,
        }
    }

    /// "Item Thunderfury (19019)", "Creature Hogger (448): casts it".
    pub fn text(&self) -> String {
        match self {
            UsedBy::Item(id, name) => format!("Item {name} ({id})"),
            UsedBy::Enchant(id, name) => format!("Enchantment {name} ({id})"),
            UsedBy::Caster(id, name) => format!("Creature {name} ({id}): casts it"),
            UsedBy::Trainer(id, name) => format!("Creature {name} ({id}): teaches it"),
            UsedBy::Spell(id, name) => format!("Spell {name} ({id}): triggers it"),
        }
    }
}

/// `column1 = ? OR column2 = ? …` over a column's numbered slots.
fn any_slot(column: &str, slots: std::ops::RangeInclusive<usize>) -> String {
    slots.map(|k| format!("`{column}{k}` = ?")).collect::<Vec<_>>().join(" OR ")
}

/// The first [`SHOWN`] things of each kind that name a spell: items, enchantments, casters,
/// trainers, spells.
pub fn read(conn: &mut Conn, world: &str, client: &Client, spell: u32) -> Result<Vec<UsedBy>, HistoryError> {
    let w = q(world);
    let mut named = |sql: String, slots: usize| -> Result<Vec<(u32, String)>, HistoryError> {
        let found: Vec<(u32, Option<String>)> = conn.exec(format!("{sql} LIMIT {SHOWN}"), vec![spell; slots])?;
        Ok(found.into_iter().map(|(id, name)| (id, name.unwrap_or_default())).collect())
    };
    let items = named(format!("SELECT `entry`, MAX(`name`) FROM {w}.`item_template` WHERE {} GROUP BY `entry` ORDER BY `entry`", any_slot("spellid_", 1..=5)), 5)?;
    let casters = named(
        format!(
            "SELECT `entry`, MAX(`name`) FROM {w}.`creature_template` WHERE `spell_list_id` IN (SELECT `entry` FROM {w}.`creature_spells` WHERE {}) \
             GROUP BY `entry` ORDER BY `entry`",
            any_slot("spellId_", 1..=8)
        ),
        8,
    )?;
    let trainers = named(
        format!(
            "SELECT `entry`, MAX(`name`) FROM {w}.`creature_template` WHERE `entry` IN (SELECT `entry` FROM {w}.`npc_trainer` WHERE `spell` = ?) \
             OR `trainer_id` IN (SELECT `entry` FROM {w}.`npc_trainer_template` WHERE `spell` = ?) GROUP BY `entry` ORDER BY `entry`"
        ),
        2,
    )?;
    let spells = named(
        format!(
            "SELECT `entry`, MAX(IF(`nameSubtext` = '', `name`, CONCAT(`name`, ' (', `nameSubtext`, ')'))) FROM {w}.`spell_template` \
             WHERE ({}) AND `entry` <> ? GROUP BY `entry` ORDER BY `entry`",
            any_slot("effectTriggerSpell", 1..=3)
        ),
        4,
    )?;

    let mut out: Vec<UsedBy> = items.into_iter().map(|(id, name)| UsedBy::Item(id, name)).collect();
    out.extend(enchants(client, spell)?);
    out.extend(casters.into_iter().map(|(id, name)| UsedBy::Caster(id, name)));
    out.extend(trainers.into_iter().map(|(id, name)| UsedBy::Trainer(id, name)));
    out.extend(spells.into_iter().map(|(id, name)| UsedBy::Spell(id, name)));
    Ok(out)
}

/// The enchantments made of a spell.
fn enchants(client: &Client, spell: u32) -> Result<Vec<UsedBy>, HistoryError> {
    let table = client.read(&SPELL_ITEM_ENCHANTMENT).map_err(|e| HistoryError::Other(e.to_string()))?;
    let made_of = |row: &crate::changes::history::Row| {
        (1..=EFFECTS).any(|k| SPELL_EFFECTS.contains(&int(row, &format!("Effect{k}"))) && int(row, &format!("Arg{k}")) == i64::from(spell))
    };
    Ok(table.rows.iter().filter(|row| made_of(row)).take(SHOWN).map(|row| UsedBy::Enchant(id_of(row), text(row, "Name0"))).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_user_is_named_with_its_id_and_what_it_does() {
        let caster = UsedBy::Caster(448, "Hogger".into());
        assert_eq!((caster.kind(), caster.id(), caster.text()), ("creature", 448, "Creature Hogger (448): casts it".to_string()));
        assert_eq!(UsedBy::Enchant(95, "+3 Intellect".into()).text(), "Enchantment +3 Intellect (95)");
        assert_eq!(any_slot("spellid_", 1..=2), "`spellid_1` = ? OR `spellid_2` = ?");
    }
}
