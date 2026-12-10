//! Enchantments for the enchantment editor: "+3 Intellect", what a random suffix or an
//! enchanting spell puts on an item.
//!
//! An enchantment is a row of the client's `SpellItemEnchantment.dbc`
//! (`dbc:SpellItemEnchantment`), which the server reads too: saved into forge's patch and the
//! server's copy in one change. What gives one is only read here: the random suffixes naming
//! it ([`crate::records::suffixes`], which a deleted one leaves) and the spells putting it on
//! an item (`spell_template`, which forge can't change: they block a delete).

use bevy::prelude::*;
use mysql::prelude::Queryable;
use mysql::Conn;

use crate::changes::folder::ChangesFolder;
use crate::changes::history::{q, HistoryError, Item};
use crate::client::catalog::Catalogs;
use crate::client::dbc_table::id_of;
use crate::client::schemas::{ITEM_RANDOM_PROPERTIES, SPELL_ITEM_ENCHANTMENT};
use crate::client::tables::{self, Client};
use crate::records::delete::{self, DeletePlan};
use crate::records::items::delete::push_some;
use crate::records::record::{int, set_int, set_text, text, Record};
use crate::records::suffixes;

/// The record's one part: the enchantment's row of the client's table.
pub const ENCHANTS: &str = "dbc:SpellItemEnchantment";
/// The effects an enchantment holds (`Effect1` … `Effect3`, each with its `Amount`,
/// `AmountMax` and `Arg`).
pub const EFFECTS: usize = 3;
/// An effect's columns, each followed by the effect's number.
const EFFECT_COLUMNS: [&str; 4] = ["Effect", "Amount", "AmountMax", "Arg"];
/// The spell effects that put an enchantment on an item, the enchantment in the effect's
/// `effectMiscValue` (VMaNGOS `SPELL_EFFECT_ENCHANT_ITEM`, `…_ENCHANT_ITEM_TEMPORARY`,
/// `…_ENCHANT_HELD_ITEM`).
const ENCHANT_EFFECTS: &str = "53, 54, 92";

fn other(e: impl std::fmt::Display) -> HistoryError {
    HistoryError::Other(e.to_string())
}

/// One enchantment in the editor's list.
#[derive(Clone, Debug)]
pub struct EnchantSummary {
    pub id: u32,
    pub name: String,
}

/// Every enchantment, by id.
#[derive(Default)]
pub struct EnchantCatalog {
    pub enchants: Vec<EnchantSummary>,
}

/// What gives an enchantment.
#[derive(Clone, Debug, PartialEq)]
pub enum GivenBy {
    /// A random suffix (id, name).
    Suffix(u32, String),
    /// A spell putting it on an item (entry, name with its rank).
    Spell(u32, String),
}

impl GivenBy {
    /// What the page calls its kind (`UserLines`: the editor its ✏ opens, if there is one).
    pub fn kind(&self) -> &'static str {
        match self {
            GivenBy::Suffix(..) => "random suffix",
            GivenBy::Spell(..) => "spell",
        }
    }

    pub fn id(&self) -> u32 {
        match self {
            GivenBy::Suffix(id, _) | GivenBy::Spell(id, _) => *id,
        }
    }

    /// "Random suffix of the Owl (5)", "Spell Enchant Chest - Minor Health (7420)".
    pub fn text(&self) -> String {
        match self {
            GivenBy::Suffix(id, name) => format!("Random suffix {name} ({id})"),
            GivenBy::Spell(id, name) => format!("Spell {name} ({id})"),
        }
    }
}

/// An enchantment as read: its row, and what gives it (the suffixes, then the spells).
#[derive(Clone, Debug)]
pub struct EnchantRecord {
    pub id: u32,
    pub record: Record,
    pub given_by: Vec<GivenBy>,
}

/// Every enchantment, by id.
pub fn list(client: &Client) -> Result<Vec<EnchantSummary>, HistoryError> {
    let table = client.read(&SPELL_ITEM_ENCHANTMENT).map_err(other)?;
    Ok(table.rows.iter().map(|row| EnchantSummary { id: id_of(row), name: text(row, "Name0") }).collect())
}

/// One enchantment.
pub fn load(conn: &mut Conn, world: &str, client: &Client, id: u32) -> Result<EnchantRecord, HistoryError> {
    let table = client.read(&SPELL_ITEM_ENCHANTMENT).map_err(other)?;
    let row = table.find(id).cloned().ok_or_else(|| other(format!("there is no enchantment {id}")))?;
    let mut record = Record::default();
    tables::describe(&mut record, ENCHANTS, &table);
    record.rows_mut(ENCHANTS).push(row);
    let mut given_by = suffixes_giving(client, id)?;
    given_by.extend(spells_giving(conn, world, id)?);
    Ok(EnchantRecord { id, record, given_by })
}

/// The random suffixes that give an enchantment.
fn suffixes_giving(client: &Client, id: u32) -> Result<Vec<GivenBy>, HistoryError> {
    let table = client.read(&ITEM_RANDOM_PROPERTIES).map_err(other)?;
    Ok(table.rows.iter().filter(|row| suffixes::enchants(row).contains(&id)).map(|row| GivenBy::Suffix(id_of(row), text(row, "Name0"))).collect())
}

/// The spells that put an enchantment on an item, each once whatever builds its rows are
/// for.
fn spells_giving(conn: &mut Conn, world: &str, id: u32) -> Result<Vec<GivenBy>, HistoryError> {
    if !crate::records::sql::has_column(conn, world, "spell_template", "effectMiscValue3")? {
        return Ok(Vec::new());
    }
    let puts = (1..=3).map(|k| format!("(`effect{k}` IN ({ENCHANT_EFFECTS}) AND `effectMiscValue{k}` = ?)")).collect::<Vec<_>>().join(" OR ");
    let spells: Vec<(u32, Option<String>, Option<String>)> = conn.exec(
        format!("SELECT `entry`, MAX(`name`), MAX(`nameSubtext`) FROM {}.`spell_template` WHERE {puts} GROUP BY `entry` ORDER BY `entry`", q(world)),
        (id, id, id),
    )?;
    Ok(spells
        .into_iter()
        .map(|(entry, name, rank)| {
            let (name, rank) = (name.unwrap_or_default(), rank.unwrap_or_default());
            GivenBy::Spell(entry, if rank.is_empty() { name } else { format!("{name} ({rank})") })
        })
        .collect())
}

/// The next free enchantment id.
pub fn next_id(client: &Client) -> Result<u32, HistoryError> {
    Ok(client.read(&SPELL_ITEM_ENCHANTMENT).map_err(other)?.next_id())
}

/// The items that save an enchantment as edited (`after`: its row).
pub fn save_items(client: &Client, after: &Record) -> Result<Vec<Item>, HistoryError> {
    let Some(row) = after.rows(ENCHANTS).first() else { return Ok(Vec::new()) };
    let table = client.read(&SPELL_ITEM_ENCHANTMENT).map_err(other)?;
    Ok(tables::put_items(&SPELL_ITEM_ENCHANTMENT, &table, std::slice::from_ref(row)))
}

/// What the ✚ New enchantment wizard asks for.
#[derive(Clone, Debug)]
pub struct NewEnchant {
    /// Its tooltip line.
    pub name: String,
    /// The enchantment whose effects, glow and flags it starts with (0: none).
    pub like: u32,
}

/// A new enchantment as one change's items. Returns its id.
pub fn new_enchant(client: &Client, new: &NewEnchant) -> Result<(u32, Vec<Item>), HistoryError> {
    let table = client.read(&SPELL_ITEM_ENCHANTMENT).map_err(other)?;
    let id = table.next_id();
    let mut row = table.blank(id);
    let like = table.find(new.like);
    // What says which languages the name has: the copied enchantment's, else the first one's.
    if let Some(model) = like.or(table.rows.first()) {
        set_int(&mut row, "NameFlags", int(model, "NameFlags"));
    }
    if let Some(like) = like {
        let effects = (1..=EFFECTS).flat_map(|k| EFFECT_COLUMNS.map(|column| format!("{column}{k}")));
        for column in effects.chain(["ItemVisual", "Flags"].map(String::from)) {
            set_int(&mut row, &column, int(like, &column));
        }
    }
    set_text(&mut row, "Name0", new.name.trim());
    Ok((id, tables::put_items(&SPELL_ITEM_ENCHANTMENT, &table, &[row])))
}

/// What deleting an enchantment would do: its row goes, and under the red Confirm it leaves
/// every random suffix that gives it. A spell putting it on an item blocks it: forge can't
/// change spells.
pub fn plan_delete(conn: &mut Conn, world: &str, client: &Client, id: u32) -> Result<DeletePlan, HistoryError> {
    let table = client.read(&SPELL_ITEM_ENCHANTMENT).map_err(other)?;
    let row = table.find(id).ok_or_else(|| other(format!("there is no enchantment {id}")))?;
    let mut plan = DeletePlan { entry: id, name: text(row, "Name0"), ..Default::default() };
    plan.also.push(Item { table: ENCHANTS.to_string(), before: Some(row.clone()), after: None });
    plan.always.push("its row of the client's enchantment table, which the server reads too (1 row)".to_string());
    let spells = spells_giving(conn, world, id)?.iter().map(|spell| format!("{} puts it on an item (give the spell's effect another enchantment first).", spell.text())).collect();
    push_some(&mut plan.blockers, spells, "spells");
    let suffix_table = client.read(&ITEM_RANDOM_PROPERTIES).map_err(other)?;
    let mut leaves = Vec::new();
    for suffix in suffix_table.rows.iter().filter(|suffix| suffixes::enchants(suffix).contains(&id)) {
        plan.fixes.change(suffixes::SUFFIXES, suffix, |r| suffixes::drop_enchant(r, id));
        leaves.push(format!("Random suffix {} ({}): this enchantment will be removed.", text(suffix, "Name0"), id_of(suffix)));
    }
    push_some(&mut plan.fixable, leaves, "random suffixes");
    Ok(plan)
}

/// The items that delete an enchantment by its plan (with `fix`, out of the suffixes).
pub fn delete_items(conn: &mut Conn, world: &str, plan: &DeletePlan, fix: bool) -> Result<Vec<Item>, HistoryError> {
    delete::delete_items(conn, world, plan, &[], fix)
}

/// The enchantments' names follow the game's table: when it changes (an enchantment editor
/// save, an undo, the changes folder read again), they are read again from the client,
/// forge's patch included, and the suffixes' names made of them with them.
pub fn follow_table(db: Res<crate::db::Db>, folder: Option<Res<ChangesFolder>>, mut catalogs: ResMut<Catalogs>, mut seen: Local<u64>) {
    let Some(folder) = folder else { return };
    if *seen == db.enchants_gen {
        return;
    }
    *seen = db.enchants_gen;
    match folder.client().chain() {
        Ok(mut chain) => catalogs.read_enchants(&mut chain),
        Err(e) => warn!("forge: reading the enchantment table: {e:#}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_gives_an_enchantment_is_named_with_its_id() {
        assert_eq!(GivenBy::Suffix(5, "of the Owl".into()).text(), "Random suffix of the Owl (5)");
        let spell = GivenBy::Spell(7420, "Enchant Chest - Minor Health".into());
        assert_eq!((spell.kind(), spell.id(), spell.text()), ("spell", 7420, "Spell Enchant Chest - Minor Health (7420)".to_string()));
    }
}
