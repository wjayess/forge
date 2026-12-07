//! Saving lists: one list's rows ([`save_items`]), and the lists edited inside a record, in
//! that record's own change ([`save_attached`]: in place, or as a copy of its own that the
//! owner is pointed at; [`save_promotes`]: a creature's own rows made a shared list).

use super::*;

/// The items that save `after` over `before` (a new list: every row inserted).
pub fn save_items(
    h: &mut History,
    conn: &mut Conn,
    before: &ListRecord,
    after: &Record,
) -> Result<Vec<Item>, HistoryError> {
    record::diff_record(h, conn, &before.record, after)
}

/// A list edited in place in another editor (a creature's drops and weapons, a chest's loot),
/// saved with its owner in the same history entry.
#[derive(Clone, Debug)]
pub struct AttachedSave {
    /// The list as read (id 0: it has none yet).
    pub before: ListRecord,
    /// Its rows as edited.
    pub after: Record,
    /// Its own copy: the rows go under a new id and only the owner points at it ("Just for
    /// Name", or a list it didn't have). Else the list is changed in place, for every user.
    pub own: bool,
    /// The owner's template row that names it.
    pub row: usize,
    /// The owner's column naming it (`loot_id`, a chest's `data1`).
    pub column: &'static str,
    pub owner: Owner,
    pub entry: u32,
    /// A list opened inside another (a menu an option opens, a shared drop list a loot row
    /// rolls): that list's (kind key, id). Its own copy is pointed at from there, not from the
    /// owner's row. Nested lists come before their parents in the slice.
    pub parent: Option<(&'static str, u32)>,
}

/// The column an own list "by entry" is named by (an item's contents: `item_loot_template`
/// rows under the item's own entry). Nothing points at it, so Save never repoints it.
pub const BY_ENTRY: &str = "entry";

/// Every kind of list a creature has, with the `creature_template` column naming it
/// ([`BY_ENTRY`] = its own rows under its entry: vendor items, trainer spells, AI events).
pub fn creature_columns() -> Vec<(&'static str, &'static str)> {
    let mut out: Vec<_> = KINDS.iter().filter_map(|k| Some((k.key, k.column?))).collect();
    out.push((GOSSIP.key, "gossip_menu_id"));
    for own in [&VENDOR, &TRAINER, &AI_EVENTS] {
        out.push((own.key, BY_ENTRY));
    }
    out
}

/// The items that save the lists edited in place, pointing the owner's row (in `after`, table
/// `template`) at what they became: an own copy gets the next free id (the owner's entry when
/// free, as VMaNGOS does for loot); a list left with no rows that only the owner used is let go
/// (its id back to 0). The caller adds the owner's own items after these.
#[allow(clippy::too_many_arguments)]
pub fn save_attached(
    h: &mut History,
    conn: &mut Conn,
    world: &str,
    _patch: u32,
    template: &str,
    after: &mut Record,
    lists: &[AttachedSave],
) -> Result<Vec<Item>, HistoryError> {
    let mut items = Vec::new();
    let mut lists: Vec<AttachedSave> = lists.to_vec();
    // Ids handed out in this save, by table: two copies never take the same one.
    let mut handed: HashMap<&'static str, u32> = HashMap::new();
    for n in 0..lists.len() {
        let a = lists[n].clone();
        let kind = a.before.kind;
        let empty = owned_parts(kind).iter().all(|(t, _)| a.after.rows(t).is_empty());
        let point = |after: &mut Record, id: u32| {
            if a.column == BY_ENTRY || a.parent.is_some() {
                return;
            }
            if let Some(r) = after.rows_mut(template).get_mut(a.row) {
                record::set_int(r, a.column, id as i64);
            }
        };
        if a.own {
            if empty {
                point(after, 0);
                continue;
            }
            // Loot takes the owner's entry when free, a spell list entry × 10 (VMaNGOS'
            // habits); the rest are numbered on their own.
            let prefer = match kind.layout {
                Layout::Loot if kind.key != DISENCHANT.key && a.parent.is_none() => Some(a.entry),
                Layout::Spells => a.entry.checked_mul(10),
                _ => None,
            };
            let mut id = next_id(conn, world, kind, prefer)?;
            if let Some(last) = handed.get(kind.table) {
                if id <= *last {
                    id = last + 1;
                }
            }
            handed.insert(kind.table, id);
            // Its rows under the new id; the texts a gossip menu shows (npc_text,
            // broadcast_text) stay where they are, saved as edited.
            let mut before = a.before.record.clone();
            let mut rec = a.after.clone();
            for (t, c) in owned_parts(kind) {
                before.rows_mut(t).clear();
                for r in rec.rows_mut(t) {
                    record::set_int(r, c, id as i64);
                }
            }
            items.extend(record::diff_record(h, conn, &before, &rec)?);
            point(after, id);
            if let Some(parent) = a.parent {
                // The list it's inside points at the copy now.
                if let Some(p) = lists[n + 1..]
                    .iter_mut()
                    .find(|p| p.before.kind.key == parent.0 && p.before.id == parent.1)
                {
                    repoint(&mut p.after, p.before.kind, kind, a.before.id, id);
                }
            }
        } else {
            if a.after.parts == a.before.record.parts {
                continue;
            }
            items.extend(save_items(h, conn, &a.before, &a.after)?);
            let alone = a.before.users.iter().all(|u| u.is(a.owner, a.entry));
            if empty && alone {
                point(after, 0);
            }
        }
    }
    Ok(items)
}

/// Points a list's rows (`rec`, of kind `parent`) that name list `old` of kind `child` at
/// `new`: a menu's options opening it, a loot table's rows rolling it.
pub fn repoint(rec: &mut Record, parent: &ListKind, child: &ListKind, old: u32, new: u32) {
    if child.layout == Layout::Gossip {
        for r in rec.rows_mut(OPTIONS) {
            if int(r, "action_menu_id") == old as i64 {
                record::set_int(r, "action_menu_id", new as i64);
            }
        }
    } else if child.key == REFERENCE.key {
        for r in rec.rows_mut(parent.table) {
            if int(r, "mincountOrRef") == -(old as i64) {
                record::set_int(r, "mincountOrRef", -(new as i64));
                record::set_int(r, "item", new as i64);
            }
        }
    }
}

/// "Same as" another creature's own vendor items or trainer spells: on Save its rows move into
/// a new shared list (`shared`, e.g. `npc_vendor_template`) and both creatures point at it, in
/// the same history entry (choice).
#[derive(Clone, Debug)]
pub struct Promote {
    /// The kind of its own rows (`VENDOR`, `TRAINER`).
    pub own: &'static ListKind,
    /// The shared kind they become (`VENDOR_TEMPLATE`, `TRAINER_TEMPLATE`).
    pub shared: &'static ListKind,
    /// The creature whose own rows they are.
    pub from: u32,
    /// The saving creature's template row to point at the new list.
    pub row: usize,
}

/// The items for each [`Promote`]: the new shared list's rows, the other creature's own rows
/// gone, every one of its `creature_template` rows pointed at the new list, and the saving
/// creature's row (in `after`) too. Refused when the other creature already uses a shared list
/// of that kind (a creature names only one).
#[allow(clippy::too_many_arguments)]
pub fn save_promotes(
    h: &mut History,
    conn: &mut Conn,
    world: &str,
    patch: u32,
    template: &str,
    after: &mut Record,
    promotes: &[Promote],
) -> Result<Vec<Item>, HistoryError> {
    let mut items = Vec::new();
    for p in promotes {
        let column = p.shared.column.expect("a shared list the template names");
        let theirs = record::load(conn, world, &[(template, "entry", Value::from(p.from))])?;
        let name = theirs
            .rows(template)
            .last()
            .map(|r| record::text(r, "name"))
            .unwrap_or_else(|| format!("creature {}", p.from));
        if theirs.rows(template).iter().any(|r| int(r, column) != 0) {
            return Err(HistoryError::Other(format!(
                "{name} already uses a shared {} as well as its own; pick that one instead",
                p.shared.noun
            )));
        }
        let own = load(conn, world, patch, p.own, p.from)?;
        if own.record.rows(p.own.table).is_empty() {
            return Err(HistoryError::Other(format!("{name} has no {} any more", p.own.title.to_lowercase())));
        }
        let id = next_id(conn, world, p.shared, None)?;
        let fresh = load(conn, world, patch, p.shared, id)?;
        let mut rec = fresh.record.clone();
        *rec.rows_mut(p.shared.table) = own
            .record
            .rows(p.own.table)
            .iter()
            .cloned()
            .map(|mut r| {
                record::set_int(&mut r, p.shared.id_column, id as i64);
                r
            })
            .collect();
        items.extend(save_items(h, conn, &fresh, &rec)?);
        let mut gone = own.record.clone();
        gone.rows_mut(p.own.table).clear();
        items.extend(save_items(h, conn, &own, &gone)?);
        let mut pointed = theirs.clone();
        for r in pointed.rows_mut(template) {
            record::set_int(r, column, id as i64);
        }
        items.extend(record::diff_record(h, conn, &theirs, &pointed)?);
        if let Some(r) = after.rows_mut(template).get_mut(p.row) {
            record::set_int(r, column, id as i64);
        }
    }
    Ok(items)
}
