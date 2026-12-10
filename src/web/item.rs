//! The item editor's back end for the page: a [`Kind`] (everything else about a web editor is
//! [`super::editor`]'s), and the item's own questions:
//!
//! - `item.damage {class, subclass, quality, inventory_type, item_level, delay, ranges}` →
//!   its damage per second, Blizzard's usual for a weapon like it, and Suggest's range
//!   ([`crate::records::items::weapon_damage`]);
//! - `sound.item {class, subclass, material, play}` → `{when}` or null: the sound its material
//!   makes equipped, played when `play`.
//!
//! Its tooltip's questions (`item.words`, `item.spell_lines`, `item.set`) are
//! [`super::tooltip`]'s.
//!
//! The catalog carries every item (for the list and the names), the item looks, and what
//! `item_template`'s numbers mean ([`crate::records::items::types`]), so the page has one source for them.
//!
//! Its preview is a player race's body wearing the item
//! ([`crate::world::models::dressed`]).

use bevy::prelude::*;
use serde_json::{json, Value};

use crate::records::delete::DeletePlan;
use crate::db::{Attachments, Db, Item};
use crate::records::items::types as it;
use crate::records::items::{ItemRecord, NewItem, LIKE_COLUMNS, TEMPLATE};
use crate::records::lists::Owner;
use crate::records::lists;
use crate::records::record::{self, Record};
use crate::world::models::dressed::{self, Wearer, WornItem};
use crate::world::models::PreviewModel;

use super::editor::{Kind, Shared};
use super::{lists::to_saves, names::lock_save, pages::pages_save, WebMsgs, WebOut};

/// The lists an item's editor edits in place, and the column naming each.
const COLUMNS: &[(&str, &str)] = &[("item_loot", lists::BY_ENTRY), ("disenchant", "disenchant_id"), ("suffixes", "random_property")];

fn named(list: &[(i64, &str)]) -> Value {
    Value::Array(list.iter().map(|(v, n)| json!([v, n])).collect())
}

/// Where an item is worn: `[inventory type, name]`.
pub(super) fn slots() -> Value {
    named(it::SLOTS)
}

/// A quality's colour as the page writes one ("#1eff00").
fn colour(rgb: &[u8; 3]) -> String {
    format!("#{:02x}{:02x}{:02x}", rgb[0], rgb[1], rgb[2])
}

/// An item's qualities: `[quality, name, colour]`.
pub(super) fn qualities() -> Value {
    it::QUALITIES.iter().map(|(q, n, c)| json!([q, n, colour(c)])).collect()
}

/// The colour an item of this quality has its name in.
pub(super) fn quality_colour(quality: u32) -> Option<String> {
    it::QUALITIES.iter().find(|(q, _, _)| *q == i64::from(quality)).map(|(_, _, c)| colour(c))
}

fn bits(list: &[(&str, i64, &str)]) -> Value {
    Value::Array(list.iter().map(|(_, b, n)| json!([b, n])).collect())
}

/// What `item_template`'s numbers mean.
fn types() -> Value {
    json!({
        "classes": it::CLASSES.iter().map(|(c, n, subs)| json!([c, n, named(subs)])).collect::<Vec<_>>(),
        "slots": slots(),
        "qualities": qualities(),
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
        // The "Worn in" values the preview can show on a body.
        "shown_worn": dressed::shown_types().collect::<Vec<_>>(),
    })
}

fn sources_json(s: &crate::records::items::Sources) -> Value {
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
    const ALSO: &'static [&'static str] = &["damage", "words", "spell_lines", "set"];

    fn extra(rec: &ItemRecord) -> Value {
        json!({
            "patch": rec.patch,
            "effective": rec.effective(),
            "sources": sources_json(&rec.sources),
            "objective_of": rec.objective_of,
        })
    }

    /// `items`: `[entry, name, quality, class, subclass, slot, display, categories]` per
    /// item; `displays`: `[id, icon]` per look; `types`: what the numbers mean.
    fn catalog_json(db: &Db) -> Value {
        let catalog = db.catalog::<Item>();
        let items: Vec<Value> = catalog
            .items
            .iter()
            .map(|i| json!([i.entry, i.name, i.quality, i.class, i.subclass, i.slot, i.display, i.categories]))
            .collect();
        let displays: Vec<Value> = catalog.icons.iter().map(|(id, icon)| json!([id, icon])).collect();
        json!({ "items": items, "displays": displays, "types": types() })
    }

    /// `row`: the `item_template` row edited (its patch); `lists`: its contents, disenchant
    /// table and random suffixes as edited ([`super::lists`]); `lock`: its lock as edited.
    fn to_save(before: &ItemRecord, after: &Record, args: &Value, sh: &Shared) -> Result<Attachments, String> {
        let row = args["row"].as_u64().unwrap_or(0) as usize;
        if row >= after.rows(TEMPLATE).len() {
            return Err("the patch row edited is gone".into());
        }
        let lists = to_saves(sh.lists, args, Owner::Item, before.entry, row, COLUMNS)?;
        Ok(Attachments { lists, lock: lock_save(args, TEMPLATE, row)?, pages: pages_save(args, TEMPLATE, row)?, scripts: super::script::scripts_save(args)? })
    }

    /// The wizard's values; `like`: the open item's entry, whose look and how it's held (never
    /// its stats) the new one takes ([`LIKE_COLUMNS`]).
    fn to_new(args: &Value, open: Option<&ItemRecord>) -> Result<NewItem, String> {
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
        Ok(NewItem {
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
        })
    }

    /// The item as edited, worn by the race and sex the page picked (`look`: `{race, sex,
    /// row}`, `row` the patch row shown); nothing to show for one that isn't worn or held.
    fn preview(_db: &Db, rec: &Record, look: &Value, sh: &Shared) -> Option<Option<PreviewModel>> {
        let tables = sh.tables?;
        let n = |k: &str| look[k].as_u64().unwrap_or(0);
        Some(rec.rows(TEMPLATE).get(n("row") as usize).and_then(|row| {
            let item = WornItem {
                display: record::int(row, "display_id") as u32,
                inv_type: record::int(row, "inventory_type") as u8,
                sheath: record::int(row, "sheath") as u8,
            };
            let entry = record::int(row, "entry") as u64;
            Wearer { race: n("race") as u8, sex: n("sex") as u8 }.wearing(&[item], tables, entry)
        }))
    }

    /// The locks it's the key of block its delete (Lock.dbc, which only forge's client side
    /// reads).
    fn finish_plan(plan: &mut DeletePlan, sh: &Shared) {
        plan.blockers.extend(crate::records::items::delete::lock_blockers(sh.cat, plan.entry));
    }
}

/// `item.damage` and `sound.item`.
pub fn calls(mut play: ResMut<crate::world::sound::Sounds>, msgs: Res<WebMsgs>, mut out: ResMut<WebOut>) {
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
    use crate::records::items::weapon_damage as wd;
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
