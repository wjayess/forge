//! The item editor's back end for the page: a [`Kind`] (everything else about a web editor is
//! [`super::editor`]'s), and the item's own questions:
//!
//! - `item.damage {class, subclass, quality, inventory_type, item_level, delay, ranges}` →
//!   its damage per second, Blizzard's usual for a weapon like it, and Suggest's range
//!   ([`crate::weapon_damage`]);
//! - `sound.item {class, subclass, material, play}` → `{when}` or null: the sound its material
//!   makes equipped, played when `play`.
//!
//! The catalog carries every item (for the list and the names), the item looks, and what
//! `item_template`'s numbers mean ([`crate::item_types`]), so the page has one source for them.

use std::sync::Arc;

use bevy::prelude::*;
use serde_json::{json, Value};

use crate::db::Db;
use crate::item_types as it;
use crate::items::{ItemRecord, NewItem, LIKE_COLUMNS, TEMPLATE};
use crate::lists::Owner;
use crate::lists;
use crate::record::{self, Record};

use super::editor::{plan_json, Kind, Shared};
use super::{lists::to_saves, names::lock_save, WebMsgs, WebOut};

pub struct Item;

/// The lists an item's editor edits in place, and the column naming each.
const COLUMNS: &[(&str, &str)] = &[("item_loot", lists::BY_ENTRY), ("disenchant", "disenchant_id")];

fn named(list: &[(i64, &str)]) -> Value {
    Value::Array(list.iter().map(|(v, n)| json!([v, n])).collect())
}

fn bits(list: &[(&str, i64, &str)]) -> Value {
    Value::Array(list.iter().map(|(_, b, n)| json!([b, n])).collect())
}

/// What `item_template`'s numbers mean.
fn types() -> Value {
    json!({
        "classes": it::CLASSES.iter().map(|(c, n, subs)| json!([c, n, named(subs)])).collect::<Vec<_>>(),
        "slots": named(it::SLOTS),
        "qualities": it::QUALITIES.iter().map(|(q, n, c)| json!([q, n, format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2])])).collect::<Vec<_>>(),
        "bonding": named(it::BONDING),
        "stats": named(it::STATS),
        "triggers": named(it::TRIGGERS),
        "schools": named(it::SCHOOLS),
        "flags": bits(it::FLAGS),
        "flag_help": it::FLAG_HELP,
        "extra_flags": bits(it::EXTRA_FLAGS),
        "bag_families": named(it::BAG_FAMILIES),
        "materials": named(it::MATERIALS),
        "sheaths": named(it::SHEATHS),
        "foods": named(it::FOODS),
        "ammo": named(it::AMMO),
        "page_materials": named(it::PAGE_MATERIALS),
        "rep_ranks": named(it::REP_RANKS),
        "honor_ranks": named(it::HONOR_RANKS),
    })
}

fn sources_json(s: &crate::items::Sources) -> Value {
    json!({
        "creatures": s.creatures.iter().map(|(e, n, how)| json!([e, n, how])).collect::<Vec<_>>(),
        "objects": s.objects.iter().map(|(e, n)| json!([e, n])).collect::<Vec<_>>(),
        "containers": s.containers.iter().map(|(e, n)| json!([e, n])).collect::<Vec<_>>(),
        "shared_lists": s.shared_lists,
        "vendors": s.vendors.iter().map(|(e, n)| json!([e, n])).collect::<Vec<_>>(),
        "quests": s.quests.iter().map(|(e, n, how)| json!([e, n, how])).collect::<Vec<_>>(),
        "more": s.more,
    })
}

impl Kind for Item {
    const KEY: &'static str = "item";
    const ALSO: &'static [&'static str] = &["damage"];
    type Loaded = ItemRecord;

    fn id(loaded: &ItemRecord) -> u32 {
        loaded.entry
    }

    fn record(loaded: &ItemRecord) -> &Record {
        &loaded.record
    }

    fn extra(rec: &ItemRecord) -> Value {
        json!({
            "patch": rec.patch,
            "effective": rec.effective(),
            "sources": sources_json(&rec.sources),
            "pages": rec.pages,
        })
    }

    fn ask_catalog(db: &mut Db) {
        db.load_item_catalog();
    }

    fn refresh_catalog(db: &mut Db) {
        db.reload_item_catalog();
    }

    fn catalog_stamp(db: &Db) -> usize {
        (Arc::as_ptr(&db.item_list) as usize) ^ (Arc::as_ptr(&db.item_displays) as usize).rotate_left(17)
    }

    fn catalog(db: &Db) -> Value {
        let items: Vec<Value> = db
            .item_list
            .iter()
            .map(|i| json!([i.entry, i.name, i.quality, i.class, i.subclass, i.slot, i.display, i.categories]))
            .collect();
        let displays: Vec<Value> = db.item_displays.iter().map(|(id, icon)| json!([id, icon])).collect();
        json!({ "items": items, "displays": displays, "types": types() })
    }

    fn load(db: &mut Db, id: u32) {
        db.load_item(id);
    }

    fn take_loaded(db: &mut Db) -> Option<Result<Box<ItemRecord>, String>> {
        db.item.take()
    }

    /// `row`: the `item_template` row edited (its patch); `lists`: its contents and disenchant
    /// table as edited ([`super::lists`]); `lock`: its lock as edited.
    fn save(db: &mut Db, before: &ItemRecord, after: Record, args: &Value, label: String, sh: &Shared) -> Result<(), String> {
        let row = args["row"].as_u64().unwrap_or(0) as usize;
        if row >= after.rows(TEMPLATE).len() {
            return Err("the patch row edited is gone".into());
        }
        let lists = to_saves(sh.lists, args, Owner::Item, before.entry, row, COLUMNS)?;
        let lock = lock_save(args, TEMPLATE, row)?;
        db.save_item(before.clone(), after, lists, lock, label);
        Ok(())
    }

    fn take_saved(db: &mut Db) -> Option<bool> {
        db.item_saved.take()
    }

    fn ask_next_id(db: &mut Db) {
        db.ask_next_item();
    }

    fn next_id(db: &Db) -> Option<u32> {
        db.next_item
    }

    /// The wizard's values; `like`: the open item's entry, whose look and how it's held (never
    /// its stats) the new one takes ([`LIKE_COLUMNS`]).
    fn add(db: &mut Db, args: &Value, open: Option<&ItemRecord>) -> Result<(), String> {
        let n = |k: &str| args[k].as_i64().unwrap_or(0);
        let name = args["name"].as_str().unwrap_or("").trim().to_string();
        if name.is_empty() {
            return Err("it needs a name".into());
        }
        let like = match (open, args["like"].as_u64()) {
            (Some(o), Some(e)) if u64::from(o.entry) == e => o
                .effective()
                .and_then(|i| o.record.rows(TEMPLATE).get(i))
                .map(|src| {
                    LIKE_COLUMNS
                        .iter()
                        .filter_map(|c| record::get(src, c).map(|v| (c.to_string(), v.clone())))
                        .collect()
                })
                .unwrap_or_default(),
            _ => Vec::new(),
        };
        db.add_item(NewItem {
            entry: 0,
            name,
            class: n("class"),
            subclass: n("subclass"),
            slot: n("inventory_type"),
            quality: n("quality"),
            item_level: n("item_level"),
            required_level: n("required_level"),
            display: n("display_id"),
            like,
        });
        Ok(())
    }

    fn take_added(db: &mut Db) -> Option<Result<u32, String>> {
        db.item_added.take()
    }

    fn plan_delete(db: &mut Db, id: u32) -> Result<(), String> {
        db.plan_item_delete(id);
        Ok(())
    }

    /// The worker's plan, with the locks it's the key of (Lock.dbc, which only forge's client
    /// side reads).
    fn take_plan(db: &mut Db, sh: &Shared) -> Option<Result<Value, String>> {
        let p = db.item_delete_plan.take()?;
        Some(p.map(|mut p| {
            p.blockers.extend(crate::item_delete::lock_blockers(sh.cat, p.entry));
            plan_json(&p)
        }))
    }

    fn delete(db: &mut Db, id: u32, with_lists: bool) -> Result<(), String> {
        db.delete_item(id, with_lists);
        Ok(())
    }

    fn take_deleted(db: &mut Db) -> Option<Result<Vec<String>, String>> {
        db.item_deleted.take().map(|r| r.map(|(_, kept)| kept))
    }
}

/// `item.damage` and `sound.item`.
pub fn calls(mut play: ResMut<crate::sound::Sounds>, msgs: Res<WebMsgs>, mut out: ResMut<WebOut>) {
    for c in msgs.calls("item.damage") {
        out.reply(c.id, Ok(damage(c.args)));
    }
    for c in msgs.calls("sound.item") {
        let n = |k: &str| c.args[k].as_i64().unwrap_or(0);
        let heard = play.items.as_ref().and_then(|t| t.of(n("class"), n("subclass"), n("material")));
        let answer = match heard {
            Some((files, when)) => {
                if c.args["play"].as_bool().unwrap_or(false) {
                    play.play(&files);
                }
                json!({ "when": when })
            }
            None => json!({ "when": null, "read": play.items.is_some() }),
        };
        out.reply(c.id, Ok(answer));
    }
}

/// A weapon's damage per second, Blizzard's usual for one like it, and Suggest's range for
/// the first damage line (the other lines kept).
fn damage(a: &Value) -> Value {
    use crate::weapon_damage as wd;
    let n = |k: &str| a[k].as_i64().unwrap_or(0);
    let ranges: Vec<(f64, f64)> = a["ranges"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|r| (r[0].as_f64().unwrap_or(0.0), r[1].as_f64().unwrap_or(0.0)))
        .collect();
    let delay = n("delay");
    let now = it::dps(&ranges, delay);
    let hand = wd::hand(n("inventory_type"), n("subclass")).filter(|_| n("class") == 2);
    let Some(h) = hand else {
        return json!({ "dps": now, "weapon": false });
    };
    let il = n("item_level");
    let Some(u) = wd::usual(n("quality"), h, il) else {
        let why = if il <= 0 { "Set its item level (General) first" } else { "No Blizzard weapon like it" };
        return json!({ "dps": now, "weapon": true, "why_not": why });
    };
    let speed = delay as f64 / 1000.0;
    let others = if speed > 0.0 {
        ranges.iter().skip(1).map(|(lo, hi)| (lo + hi) / 2.0).sum::<f64>() / speed
    } else {
        0.0
    };
    let (lo, hi) = wd::range((u.dps - others).max(0.1), speed, h);
    json!({
        "dps": now,
        "weapon": true,
        "usual": u.dps,
        "why": u.why,
        "unusual": now.is_some_and(|d| wd::unusual(d, u.dps)),
        "suggest": (speed > 0.0).then(|| json!([lo, hi])),
        "speed": speed,
    })
}
