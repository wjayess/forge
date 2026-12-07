//! Deleting a quest, from the quest editor. The creature delete's rules
//! ([`crate::records::creatures::delete`]), for quests:
//! - nothing may point at it afterwards: what is only about it goes (its template rows,
//!   translations, its links to who starts and ends it (the NPCs and objects stay, and the
//!   prompt says so by name), its explore area, its game events, and the "starts
//!   quest" of an item that starts it, which the quest editor shows as a starter);
//! - the red Confirm clears another quest's Previous quest / Unlocks
//!   quest / Next in chain / Breadcrumb for and an object's "Needs quest", and deletes an
//!   escort's, an event mail's and a faction change's row;
//! - a condition, a script step completing or failing it, a spell completing it
//!   (`spell_template`, the server's copy of the spells) and a zone aura only block (Cancel);
//! - a quest has no lists of its own, so there is one way to delete it;
//! - its start and complete scripts stay (those tables have no key the history can undo by).
//!
//! One history entry, so one undo puts everything back.

use mysql::prelude::Queryable;
use mysql::{Conn, Value};

use crate::records::delete::{cell, clear, count, delete_items, fix_rows, int, quest_title, rows_of, script_tables, DeletePlan};
use crate::records::gameobjects::types::{self as go_types, K};
use crate::changes::history::{q, read_rows, HistoryError, Item};
use crate::records::items::delete::push_some;
use crate::records::record;

/// Tables whose rows exist only for this quest (keyed by its id): they always go.
const OWNED: &[(&str, &str, &str)] = &[
    ("quest_template", "entry", "its template rows"),
    ("locales_quest", "entry", "translations"),
    // Who starts and ends it: the plan names them instead ([`GIVERS`]).
    ("creature_questrelation", "quest", "its link to an NPC that starts it"),
    ("creature_involvedrelation", "quest", "its link to an NPC that ends it"),
    ("gameobject_questrelation", "quest", "its link to an object that starts it"),
    ("gameobject_involvedrelation", "quest", "its link to an object that ends it"),
    ("areatrigger_involvedrelation", "quest", "its explore area"),
    ("game_event_quest", "quest", "its game events"),
];

/// Who starts and ends it: only the link goes, never the NPC or object, so each line names it
/// and says what it no longer does (table, the template its `id` names, what it is, the verb).
const GIVERS: &[(&str, &str, &str, &str)] = &[
    ("creature_questrelation", "creature_template", "NPC", "starts"),
    ("creature_involvedrelation", "creature_template", "NPC", "ends"),
    ("gameobject_questrelation", "gameobject_template", "Object", "starts"),
    ("gameobject_involvedrelation", "gameobject_template", "Object", "ends"),
];

/// Another quest's fields that name a quest, as the quest editor calls them. A negative
/// value names the same quest (it changes what the link means, not which quest).
const LINKS: &[(&str, &str)] = &[
    ("PrevQuestId", "Previous quest"),
    ("NextQuestId", "Unlocks quest"),
    ("NextQuestInChain", "Next in chain"),
    ("BreadcrumbForQuestId", "Breadcrumb for"),
];

/// Conditions about a quest (`value1` = its id): QUESTREWARDED 8, QUESTTAKEN 9,
/// QUESTAVAILABLE 19, QUEST_NONE 22.
const CONDITION_TYPES: &str = "8, 9, 19, 22";

/// Script commands naming a quest in `datalong`: QUEST_EXPLORED 7, FAIL_QUEST 70.
const SCRIPT_COMMANDS: &str = "7, 70";

/// The spell effect that completes a quest (`EffectMiscValue` = its id): QUEST_COMPLETE.
const COMPLETE_EFFECT: u32 = 16;

/// The `WHERE` for objects whose "Needs quest" (any quest field of their type) is `?`, from
/// [`go_types`], and how many `?` it has.
fn needs_condition() -> (String, usize) {
    let mut parts = Vec::new();
    for (t, _, _) in go_types::TYPES {
        for f in go_types::fields(*t).iter().filter(|f| f.kind == K::Quest) {
            parts.push(format!("(`type` = {t} AND `data{}` = ?)", f.data));
        }
    }
    let n = parts.len();
    (parts.join(" OR "), n)
}

/// What deleting quest `entry` would do. `world` is the world database; `characters` the server's
/// characters DB (only counted, and only when it can be read).
pub fn plan(
    conn: &mut Conn,
    world: &str,
    characters: Option<&str>,
    patch: u32,
    entry: u32,
) -> Result<DeletePlan, HistoryError> {
    if count(conn, world, "quest_template", "entry", entry)? == 0 {
        return Err(HistoryError::Other(format!("quest {entry} doesn't exist")));
    }
    let mut p = DeletePlan {
        entry,
        name: quest_title(conn, world, patch, entry)?,
        ..Default::default()
    };

    // Rows that always go.
    for &(table, column, what) in OWNED {
        if GIVERS.iter().any(|g| g.0 == table) {
            continue;
        }
        let n = count(conn, world, table, column, entry)?;
        if n > 0 {
            p.always.push(format!("{what} ({n} row{})", if n == 1 { "" } else { "s" }));
        }
    }
    for &(table, template, what, does) in GIVERS {
        let who: Vec<(u32, Option<String>)> = conn.exec(
            format!(
                "SELECT r.`id`, (SELECT MAX(t.`name`) FROM {w}.`{template}` t WHERE t.`entry` = r.`id`) \
                 FROM {w}.`{table}` r WHERE r.`quest` = ? GROUP BY r.`id` ORDER BY r.`id`",
                w = q(world)
            ),
            (entry,),
        )?;
        let lines = who
            .into_iter()
            .map(|(id, name)| format!("{what} {} ({id}) no longer {does} this quest", name.unwrap_or_default()))
            .collect();
        push_some(&mut p.always, lines, &format!("that no longer {} this quest", does.trim_end_matches('s')));
    }
    if crate::records::sql::has_column(conn, world, "item_template", "start_quest")? {
        let items: Vec<(u32, Option<String>)> = conn.exec(
            format!(
                "SELECT `entry`, MAX(`name`) FROM {}.`item_template` WHERE `start_quest` = ? \
                 GROUP BY `entry` ORDER BY `entry`",
                q(world)
            ),
            (entry,),
        )?;
        let lines = items
            .into_iter()
            .map(|(i, name)| format!("Item {} ({i}) no longer starts this quest", name.unwrap_or_default()))
            .collect();
        push_some(&mut p.always, lines, "items");
    }

    // References inside other records: the red Confirm takes most away; the rest block.
    // Other quests linking it: that link is cleared.
    let links: Vec<&(&str, &str)> = {
        let mut have = Vec::new();
        for l in LINKS {
            if crate::records::sql::has_column(conn, world, "quest_template", l.0)? {
                have.push(l);
            }
        }
        have
    };
    if !links.is_empty() {
        let any = links.iter().map(|(c, _)| format!("ABS(`{c}`) = ?")).collect::<Vec<_>>().join(" OR ");
        let mut args = vec![Value::from(entry)];
        args.extend(vec![Value::from(entry); links.len()]);
        let rows = rows_of(conn, world, "quest_template", "entry", &format!("`entry` <> ? AND ({any}) ORDER BY `entry`, `patch`"), args)?;
        let mut lines = Vec::new();
        for row in rows {
            let other = int(cell(&row, "entry")) as u32;
            let as_what: Vec<&str> = links
                .iter()
                .filter(|(c, _)| int(cell(&row, c)).unsigned_abs() == u64::from(entry))
                .map(|(_, name)| *name)
                .collect();
            p.fixes.change("quest_template", &row, |r| {
                for (c, _) in &links {
                    if int(cell(r, c)).unsigned_abs() == u64::from(entry) {
                        clear(r, c);
                    }
                }
            });
            let title = quest_title(conn, world, patch, other)?;
            let line = format!("Quest {title} ({other}), {}: this link will be cleared.", as_what.join(" and "));
            if !lines.contains(&line) {
                lines.push(line);
            }
        }
        push_some(&mut p.fixable, lines, "quests");
    }
    // Objects that need it (Needs quest): that field is cleared.
    let (needs, n) = needs_condition();
    if n > 0 {
        let rows = rows_of(conn, world, "gameobject_template", "data23", &format!("({needs}) ORDER BY `entry`, `patch`"), vec![Value::from(entry); n])?;
        let mut lines = Vec::new();
        for row in rows {
            let t = int(cell(&row, "type"));
            p.fixes.change("gameobject_template", &row, |r| {
                for f in go_types::fields(t).iter().filter(|f| f.kind == K::Quest) {
                    let c = format!("data{}", f.data);
                    if int(cell(r, &c)) == i64::from(entry) {
                        clear(r, &c);
                    }
                }
            });
            let name = match cell(&row, "name") {
                Some(Value::Bytes(b)) => String::from_utf8_lossy(b).into_owned(),
                _ => String::new(),
            };
            let line = format!("Object {name} ({}), Needs quest: this field will be cleared.", int(cell(&row, "entry")));
            if !lines.contains(&line) {
                lines.push(line);
            }
        }
        push_some(&mut p.fixable, lines, "objects");
    }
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
        lines.extend(ids.into_iter().map(|id| format!("A script step completes or fails it ({t} {id}).")));
    }
    push_some(&mut p.blockers, lines, "script steps");
    if crate::records::sql::has_column(conn, world, "spell_template", "effectMiscValue3")? {
        let cond = (1..=3)
            .map(|k| format!("(`effect{k}` = {COMPLETE_EFFECT} AND `effectMiscValue{k}` = ?)"))
            .collect::<Vec<_>>()
            .join(" OR ");
        let spells: Vec<(u32, Option<String>)> = conn.exec(
            format!(
                "SELECT `entry`, MAX(`name`) FROM {}.`spell_template` WHERE {cond} \
                 GROUP BY `entry` ORDER BY `entry`",
                q(world)
            ),
            vec![Value::from(entry); 3],
        )?;
        let lines = spells
            .into_iter()
            .map(|(s, name)| {
                format!(
                    "Spell {} ({s}) completes it (spell_template: the DBC editor will change spells).",
                    name.unwrap_or_default()
                )
            })
            .collect();
        push_some(&mut p.blockers, lines, "spells");
    }
    if crate::records::sql::has_column(conn, world, "spell_area", "quest_start")? {
        let spells: Vec<u32> = conn.exec(
            format!(
                "SELECT DISTINCT `spell` FROM {}.`spell_area` WHERE ? IN (`quest_start`, `quest_end`) \
                 ORDER BY `spell`",
                q(world)
            ),
            (entry,),
        )?;
        let lines = spells.into_iter().map(|s| format!("A zone aura depends on it (spell_area, spell {s}).")).collect();
        push_some(&mut p.blockers, lines, "zone auras");
    }
    for (table, column, cond, what) in [
        ("script_escort_data", "quest", "`quest` = ?", "An escort is for it"),
        ("game_event_mail", "quest", "`quest` = ?", "A game event's mail waits for it"),
        ("player_factionchange_quests", "horde_id", "? IN (`alliance_id`, `horde_id`)", "A faction change swaps it"),
    ] {
        let args = vec![Value::from(entry); cond.matches('?').count()];
        if let Some(line) = fix_rows(conn, world, table, column, cond, args, what, &mut p.fixes)? {
            p.fixable.push(line);
        }
    }

    // Worth knowing.
    if count(conn, world, "quest_start_scripts", "id", entry)? + count(conn, world, "quest_end_scripts", "id", entry)? > 0 {
        p.notes.push("Its start and complete scripts stay (forge can't undo those tables).".into());
    }
    if let Some(chars) = characters {
        // Only when forge may read it.
        let n: Result<Option<u64>, _> = conn.exec_first(
            format!("SELECT COUNT(*) FROM {}.`character_queststatus` WHERE `quest` = ?", q(chars)),
            (entry,),
        );
        if let Ok(Some(n)) = n {
            if n > 0 {
                p.notes.push(format!(
                    "{n} character{} it in the log or done: the server drops it at their next login.",
                    if n == 1 { " has" } else { "s have" }
                ));
            }
        }
    }
    Ok(p)
}

/// The items that delete the quest: its own rows, and every row of an item that starts it
/// with "starts quest" back at 0. Refused while a blocker stands.
pub fn items(conn: &mut Conn, world: &str, plan: &DeletePlan, fix: bool) -> Result<Vec<Item>, HistoryError> {
    let mut items = delete_items(conn, world, plan, OWNED, fix)?;
    if crate::records::sql::has_column(conn, world, "item_template", "start_quest")? {
        let rows = read_rows(
            conn,
            &format!("SELECT * FROM {}.`item_template` WHERE `start_quest` = ?", q(world)),
            vec![Value::from(plan.entry)],
        )?;
        for row in rows {
            let mut after = row.clone();
            record::set_int(&mut after, "start_quest", 0);
            items.push(Item { table: "item_template".into(), before: Some(row), after: Some(after) });
        }
    }
    Ok(items)
}

#[cfg(test)]
#[path = "delete_tests.rs"]
mod tests;
