//! Deleting an item (its template), from the item editor. The creature delete's rules
//! ([`crate::records::creatures::delete`]), for items:
//! - nothing may point at it afterwards: the rows keyed to its entry go (template rows,
//!   translations, its use targets, its forbidden-item rows, its own contents), and so do its
//!   disenchant table and its random suffix list, never one another item uses (kept and
//!   named);
//! - the red Confirm takes it out of loot tables, vendors and shared
//!   vendor lists, weapon sets (that hand emptied), quests (the slot goes, later ones move up)
//!   and faction changes;
//! - new characters' start items, premade sets, the auction house bot, a script step making or
//!   taking it, a condition, a spell making it or using it as a reagent or tool
//!   (`spell_template`, the server's copy of the spells), a spell effect change and a lock
//!   it's the key of (Lock.dbc, checked by the editor: [`lock_blockers`]) only block (Cancel);
//! - the quest it starts and its page text stay (a note says when the quest is left with no
//!   starter); copies test characters hold are the server's to clear (it drops unknown items
//!   from a character at login).
//!
//! One history entry, so one undo puts everything back.

use std::path::Path;

use mysql::prelude::Queryable;
use mysql::{Conn, Value};

use crate::records::delete::{
    cell, clear, count, delete_items, drop_slot, fix_rows, int, quest_title, rows_of, script_tables, DeletePlan, PlanList,
};
use crate::changes::history::{q, HistoryError, Item};
use crate::records::lists::Owner;
use crate::records::lists;

/// Tables whose rows exist only for this item (keyed by its entry): they always go.
const OWNED: &[(&str, &str, &str)] = &[
    ("item_template", "entry", "its template rows"),
    ("locales_item", "entry", "translations"),
    ("item_required_target", "entry", "what it can be used on"),
    ("forbidden_items", "entry", "its forbidden-item rows"),
    ("item_loot_template", "entry", "what opening it gives"),
];

/// Loot tables (`item` = an item unless `mincountOrRef` < 0, a shared drop list) and what
/// each holds.
const LOOT_TABLES: &[(&str, &str)] = &[
    ("creature_loot_template", "Kill loot table"),
    ("pickpocketing_loot_template", "Pickpocket loot table"),
    ("skinning_loot_template", "Skinning loot table"),
    ("gameobject_loot_template", "Object loot table"),
    ("fishing_loot_template", "Fishing loot of area"),
    ("item_loot_template", "The contents of item"),
    ("disenchant_loot_template", "Disenchant table"),
    ("mail_loot_template", "Mail loot table"),
    ("reference_loot_template", "Shared drop list"),
];

/// `quest_template` columns naming an item, by what the quest does with it.
pub(crate) const QUEST_COLUMNS: &[(&str, usize, &str)] = &[
    ("ReqItemId", 4, "Collect objective for Quest {}: this objective will be removed."),
    ("ReqSourceId", 4, "Source item of an objective of Quest {}: this item will be removed."),
    ("RewChoiceItemId", 6, "Reward choice of Quest {}: this choice will be removed."),
    ("RewItemId", 4, "Reward of Quest {}: this reward will be removed."),
    ("SrcItemId", 0, "Item given at the start of Quest {}: this field will be cleared."),
];

/// Spell effects making an item (`effectItemType` = its entry): CREATE_ITEM (24),
/// SUMMON_CHANGE_ITEM (34); and the aura CHANNEL_DEATH_ITEM (86). Elsewhere `effectItemType`
/// is a class mask, not an item.
const MAKE_EFFECTS: &str = "24, 34";
const DEATH_ITEM_AURA: u32 = 86;

/// Script commands naming an item in `datalong`: CREATE_ITEM (17), REMOVE_ITEM (40).
const SCRIPT_COMMANDS: &str = "17, 40";

/// Conditions on an item in `value1`: ITEM (2), ITEM_EQUIPPED (3), ITEM_WITH_BANK (23).
const CONDITION_TYPES: &str = "2, 3, 23";

/// At most this many blockers of one kind are named; the rest are counted.
const NAMED: usize = 8;

/// The name an item goes by (its newest row ≤ `patch`, else any).
fn item_name(conn: &mut Conn, world: &str, patch: u32, entry: u32) -> Result<String, HistoryError> {
    crate::records::sql::template_name(conn, world, patch, "item_template", "name", entry)
}

/// Push `lines` as blockers, the first [`NAMED`] by name and the rest as "…and N more `what`".
pub(crate) fn push_some(out: &mut Vec<String>, lines: Vec<String>, what: &str) {
    let more = lines.len().saturating_sub(NAMED);
    out.extend(lines.into_iter().take(NAMED));
    if more > 0 {
        out.push(format!("…and {more} more {what}."));
    }
}

/// What deleting item `entry` would do. `world` is the world database; `names` the changes
/// folder (the names of shared lists); `characters` the server's
/// characters DB (its copies are only counted, and only when it can be read).
pub fn plan(
    conn: &mut Conn,
    world: &str,
    names: &Path,
    characters: Option<&str>,
    patch: u32,
    entry: u32,
) -> Result<DeletePlan, HistoryError> {
    if count(conn, world, "item_template", "entry", entry)? == 0 {
        return Err(HistoryError::Other(format!("item {entry} doesn't exist")));
    }
    let mut p = DeletePlan {
        entry,
        name: item_name(conn, world, patch, entry)?,
        ..Default::default()
    };

    // Rows that always go.
    for &(table, column, what) in OWNED {
        let n = count(conn, world, table, column, entry)?;
        if n > 0 {
            p.always.push(format!("{what} ({n} row{})", if n == 1 { "" } else { "s" }));
        }
    }

    // References inside other records: the red Confirm takes most away; the rest block.
    for &(table, what) in LOOT_TABLES {
        // Its own contents go with it.
        let own = if table == "item_loot_template" { " AND `entry` <> ?" } else { "" };
        let mut args = vec![Value::from(entry)];
        if table == "item_loot_template" {
            args.push(Value::from(entry));
        }
        let rows = rows_of(conn, world, table, "mincountOrRef", &format!("`item` = ? AND `mincountOrRef` >= 0{own} ORDER BY `entry`"), args)?;
        let mut ids: Vec<i64> = Vec::new();
        for r in rows {
            let id = int(cell(&r, "entry"));
            if !ids.contains(&id) {
                ids.push(id);
            }
            p.fixes.delete(table, &r);
        }
        let lines = ids.into_iter().map(|id| format!("{what} {id} ({table}) drops it: this drop will be removed.")).collect();
        push_some(&mut p.fixable, lines, &format!("{table} lists"));
    }
    let rows = rows_of(conn, world, "npc_vendor", "item", "`item` = ? ORDER BY `entry`", vec![Value::from(entry)])?;
    let mut lines = Vec::new();
    for r in rows {
        let e = int(cell(&r, "entry")) as u32;
        p.fixes.delete("npc_vendor", &r);
        let n = crate::records::sql::template_name(conn, world, patch, "creature_template", "name", e)?;
        lines.push(format!("Vendor {n} ({e}) sells it: this item will be removed from what it sells."));
    }
    push_some(&mut p.fixable, lines, "vendors");
    let rows = rows_of(conn, world, "npc_vendor_template", "item", "`item` = ? ORDER BY `entry`", vec![Value::from(entry)])?;
    let mut lines = Vec::new();
    for r in rows {
        p.fixes.delete("npc_vendor_template", &r);
        lines.push(format!("Shared vendor list {} sells it: this item will be removed from the list.", int(cell(&r, "entry"))));
    }
    push_some(&mut p.fixable, lines, "shared vendor lists");
    // A weapon set holding it: that hand is emptied (a set left with nothing goes). Its items
    // are its key, so the row is replaced.
    let rows = rows_of(conn, world, "creature_equip_template", "item3", "? IN (`item1`, `item2`, `item3`) ORDER BY `entry`", vec![Value::from(entry)])?;
    let mut lines = Vec::new();
    for r in rows {
        let mut after = r.clone();
        for c in ["item1", "item2", "item3"] {
            if int(cell(&after, c)) == i64::from(entry) {
                clear(&mut after, c);
            }
        }
        p.fixes.delete("creature_equip_template", &r);
        if ["item1", "item2", "item3"].iter().any(|c| int(cell(&after, c)) != 0) {
            p.fixes.add("creature_equip_template", after);
        }
        let line = format!("Weapon set {} holds it: this hand will be emptied.", int(cell(&r, "entry")));
        if !lines.contains(&line) {
            lines.push(line);
        }
    }
    push_some(&mut p.fixable, lines, "weapon sets");
    // Quests naming it: that slot goes (the later ones move up), or the start item is cleared.
    let mut lines = Vec::new();
    for &(base, n, what) in QUEST_COLUMNS {
        let cols: Vec<String> = if n == 0 { vec![q(base)] } else { (1..=n).map(|k| q(&format!("{base}{k}"))).collect() };
        let rows = rows_of(conn, world, "quest_template", "SrcItemId", &format!("? IN ({}) ORDER BY `entry`, `patch`", cols.join(", ")), vec![Value::from(entry)])?;
        let count = base.replace("Id", "Count");
        for r in rows {
            let quest = int(cell(&r, "entry")) as u32;
            p.fixes.change("quest_template", &r, |row| {
                if n == 0 {
                    if int(cell(row, base)) == i64::from(entry) {
                        clear(row, base);
                        clear(row, &count);
                    }
                } else {
                    for k in (1..=n).rev() {
                        if int(cell(row, &format!("{base}{k}"))) == i64::from(entry) {
                            drop_slot(row, &[base, &count], |f, j| format!("{f}{j}"), n, k);
                        }
                    }
                }
            });
            let title = quest_title(conn, world, patch, quest)?;
            let line = what.replace("{}", &format!("{title} ({quest})"));
            if !lines.contains(&line) {
                lines.push(line);
            }
        }
    }
    push_some(&mut p.fixable, lines, "quests");
    for (table, column, what) in [
        ("playercreateinfo_item", "itemid", "new characters start with it"),
        ("player_premade_item", "item", "premade characters get it"),
        ("auctionhousebot", "item", "the auction house bot sells it"),
    ] {
        let n = count(conn, world, table, column, entry)?;
        if n > 0 {
            p.blockers.push(format!(
                "{}{} ({n} {table} row{}).",
                what[..1].to_uppercase(),
                &what[1..],
                if n == 1 { "" } else { "s" }
            ));
        }
    }
    if let Some(line) = fix_rows(
        conn,
        world,
        "player_factionchange_items",
        "horde_id",
        "? IN (`alliance_id`, `horde_id`)",
        vec![Value::from(entry)],
        "A faction change swaps it",
        &mut p.fixes,
    )? {
        p.fixable.push(line);
    }
    let mut lines = Vec::new();
    for t in script_tables(conn, world)? {
        if !crate::records::sql::has_column(conn, world, &t, "datalong")? {
            continue;
        }
        let ids: Vec<u32> = conn.exec(
            format!(
                "SELECT DISTINCT `id` FROM {}.{} WHERE `command` IN ({SCRIPT_COMMANDS}) AND `datalong` = ? \
                 ORDER BY `id`",
                q(world),
                q(&t)
            ),
            (entry,),
        )?;
        lines.extend(ids.into_iter().map(|id| format!("A script step gives or takes it ({t} {id}).")));
    }
    push_some(&mut p.blockers, lines, "script steps");
    if crate::records::sql::has_column(conn, world, "conditions", "value1")? {
        let ids: Vec<u32> = conn.exec(
            format!(
                "SELECT `condition_entry` FROM {}.`conditions` WHERE `type` IN ({CONDITION_TYPES}) \
                 AND `value1` = ? ORDER BY `condition_entry`",
                q(world)
            ),
            (entry,),
        )?;
        let lines = ids.into_iter().map(|id| format!("Condition {id} checks for it.")).collect();
        push_some(&mut p.blockers, lines, "conditions");
    }
    if crate::records::sql::has_column(conn, world, "spell_template", "effectItemType3")? {
        let makes = (1..=3)
            .map(|k| {
                format!(
                    "((`effect{k}` IN ({MAKE_EFFECTS}) OR `effectApplyAuraName{k}` = {DEATH_ITEM_AURA}) \
                     AND `effectItemType{k}` = ?)"
                )
            })
            .collect::<Vec<_>>()
            .join(" OR ");
        let uses = (1..=8)
            .map(|k| format!("`reagent{k}`"))
            .chain((1..=2).map(|k| format!("`totem{k}`")))
            .collect::<Vec<_>>()
            .join(", ");
        let spells: Vec<(u32, Option<String>, u8)> = conn.exec(
            format!(
                "SELECT `entry`, MAX(`name`), MAX(CASE WHEN {makes} THEN 1 ELSE 0 END) \
                 FROM {}.`spell_template` WHERE ({makes}) OR ? IN ({uses}) \
                 GROUP BY `entry` ORDER BY `entry`",
                q(world)
            ),
            // `makes` twice (3 each), then the reagents and tools.
            vec![Value::from(entry); 7],
        )?;
        let lines = spells
            .into_iter()
            .map(|(s, name, makes)| {
                format!(
                    "Spell {} ({s}) {} (spell_template: the DBC editor will change spells).",
                    name.unwrap_or_default(),
                    if makes == 1 { "makes it" } else { "needs it (a reagent or tool)" }
                )
            })
            .collect();
        push_some(&mut p.blockers, lines, "spells");
    }
    if crate::records::sql::has_column(conn, world, "spell_effect_mod", "EffectItemType")? {
        let ids: Vec<u32> = conn.exec(
            format!(
                "SELECT DISTINCT `Id` FROM {}.`spell_effect_mod` WHERE `EffectItemType` = ? ORDER BY `Id`",
                q(world)
            ),
            (entry,),
        )?;
        for s in ids {
            p.blockers.push(format!("Spell {s}'s effect change names it (spell_effect_mod)."));
        }
    }

    // Worth knowing.
    if crate::records::sql::has_column(conn, world, "item_template", "start_quest")? {
        let quests: Vec<u32> = conn.exec(
            format!(
                "SELECT DISTINCT `start_quest` FROM {}.`item_template` WHERE `entry` = ? \
                 AND `start_quest` > 0 ORDER BY `start_quest`",
                q(world)
            ),
            (entry,),
        )?;
        for quest in quests {
            let mut others = count(conn, world, "creature_questrelation", "quest", quest)?
                + count(conn, world, "gameobject_questrelation", "quest", quest)?;
            let items: Option<u64> = conn.exec_first(
                format!(
                    "SELECT COUNT(*) FROM {}.`item_template` WHERE `start_quest` = ? AND `entry` <> ?",
                    q(world)
                ),
                (quest, entry),
            )?;
            others += items.unwrap_or(0);
            if others == 0 {
                let title = quest_title(conn, world, patch, quest)?;
                p.notes.push(format!("Quest {title} ({quest}) will have no one starting it."));
            }
        }
    }
    if let Some(chars) = characters {
        // Only when forge may read it.
        let n: Result<Option<u64>, _> = conn.exec_first(
            format!("SELECT COUNT(*) FROM {}.`item_instance` WHERE `item_id` = ?", q(chars)),
            (entry,),
        );
        if let Ok(Some(n)) = n {
            if n > 0 {
                p.notes.push(format!(
                    "Characters hold {n} cop{}: the server removes {} at their next login.",
                    if n == 1 { "y" } else { "ies" },
                    if n == 1 { "it" } else { "them" }
                ));
            }
        }
    }

    // Its disenchant table and its random suffix list (any of its patch rows).
    let names = lists::list_names(names).unwrap_or_default();
    for kind in [&lists::DISENCHANT, &lists::SUFFIXES] {
        let Some(column) = kind.item_column() else { continue };
        if !crate::records::sql::has_column(conn, world, "item_template", column)? {
            continue;
        }
        let ids: Vec<u32> = conn.exec(
            format!("SELECT DISTINCT {c} FROM {}.`item_template` WHERE `entry` = ? AND {c} > 0 ORDER BY {c}", q(world), c = q(column)),
            (entry,),
        )?;
        for id in ids {
            let l = lists::load(conn, world, patch, kind, id)?;
            let shared_with: Vec<String> =
                l.users.iter().filter(|u| !u.is(Owner::Item, entry)).map(|u| u.text()).collect();
            p.lists.push(PlanList { kind, id, title: lists::list_title(&names, kind, id), shared_with });
        }
    }
    // A quest left with no objective goes too.
    crate::records::delete::delete_emptied_quests(conn, world, patch, &mut p)?;
    Ok(p)
}

/// Locks (Lock.dbc) `entry` is the key of, as blockers: read by the editor from the client's
/// catalog (the DB worker has no DBCs). Changing a lock is the DBC editor's job.
pub fn lock_blockers(cat: &crate::client::catalog::Catalogs, entry: u32) -> Vec<String> {
    let mut ids: Vec<u32> = cat
        .locks
        .iter()
        .filter(|(_, cases)| cases.contains(&crate::client::catalog::LockCase::Item(entry)))
        .map(|(id, _)| *id)
        .collect();
    ids.sort_unstable();
    ids.into_iter()
        .map(|id| format!("Lock {id} opens with it as the key (Lock.dbc: the DBC editor will change locks)."))
        .collect()
}

/// The items that delete the item (and a disenchant table or suffix list only it uses; with `fix`, what
/// the red Confirm takes away).
pub fn items(conn: &mut Conn, world: &str, plan: &DeletePlan, fix: bool) -> Result<Vec<Item>, HistoryError> {
    delete_items(conn, world, plan, OWNED, fix)
}

#[cfg(test)]
#[path = "delete_tests.rs"]
mod tests;
