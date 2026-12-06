//! The quest editor's back end for the page: a [`Kind`] (everything else about a web editor is
//! [`super::editor`]'s).
//!
//! The catalog is every quest (the list, chain links for "Blizzard quests like this"), every
//! gameobject with its type (starters, enders and "use object" targets), the creatures that
//! are quest givers (the wizard's "Make X a quest giver"), and Blizzard's reward tables
//! ([`crate::quest_rewards`]), which the page reads the same way.
//!
//! A quest's item starters are `item_template.start_quest` on each item: the page edits them as
//! a list beside the record (`starters` in the save) and [`crate::quests::save_items`] moves
//! the items' rows.
//!
//! Call `quest.drops {items}` → `[[item, object, source, chance, quest_only]]`: where those
//! items drop (the wizard's Collect step).

use std::sync::Arc;

use bevy::prelude::*;
use serde_json::{json, Value};

use crate::db::{Db, SpawnKind};
use crate::quest_rewards::data;
use crate::quests::{DropSource, NewQuest, QuestRecord, QUESTGIVER_FLAG};
use crate::record::Record;

use super::editor::{plan_json, Kind, Shared};
use super::{WebMsgs, WebOut};

pub struct Quest;

fn ptr<T>(a: &Arc<T>) -> usize {
    Arc::as_ptr(a) as *const u8 as usize
}

fn drops_json(d: &[DropSource]) -> Value {
    Value::Array(d.iter().map(|d| json!([d.item, d.object, d.source, d.chance, d.quest_only])).collect())
}

impl Kind for Quest {
    const KEY: &'static str = "quest";
    const ALSO: &'static [&'static str] = &["drops"];
    type Loaded = QuestRecord;

    fn id(loaded: &QuestRecord) -> u32 {
        loaded.entry
    }

    fn record(loaded: &QuestRecord) -> &Record {
        &loaded.record
    }

    /// The row the server uses, the items that start it, its script steps (read only) and
    /// where the items it asks for drop.
    fn extra(rec: &QuestRecord) -> Value {
        let scripts: serde_json::Map<String, Value> = rec
            .scripts
            .iter()
            .map(|(t, rows)| {
                let steps: Vec<Value> = rows
                    .iter()
                    .map(|s| {
                        json!([
                            crate::record::cell(s, "delay"),
                            crate::record::cell(s, "command"),
                            crate::record::cell(s, "comments")
                        ])
                    })
                    .collect();
                (t.clone(), Value::Array(steps))
            })
            .collect();
        json!({
            "patch": rec.patch,
            "effective": rec.effective(),
            "item_starters": rec.item_starters,
            "scripts": scripts,
            "drops": drops_json(&rec.drops),
        })
    }

    fn ask_catalog(db: &mut Db) {
        db.load_quest_catalog();
    }

    fn catalog_stamp(db: &Db) -> usize {
        ptr(&db.quests) ^ ptr(&db.templates).rotate_left(17)
    }

    /// `quests`: `[entry, title, level, min_level, zone, next_in_chain]`; `objects`: `[entry,
    /// name, type]`; `questgivers`: creatures with the quest-giver flag; `rewards`: Blizzard's
    /// tables (XP and level-60 money per level × step, usual money per level, quest shapes).
    fn catalog(db: &Db) -> Value {
        let quests: Vec<Value> = db
            .quests
            .iter()
            .map(|q| json!([q.entry, q.title, q.level, q.min_level, q.zone, q.next_in_chain]))
            .collect();
        let objects: Vec<Value> = db
            .templates
            .iter()
            .filter(|t| t.kind == SpawnKind::GameObject)
            .map(|t| json!([t.entry, t.name, t.go_type]))
            .collect();
        let questgivers: Vec<u32> = db
            .templates
            .iter()
            .filter(|t| t.kind == SpawnKind::Creature && i64::from(t.npc_flags) & QUESTGIVER_FLAG != 0)
            .map(|t| t.entry)
            .collect();
        json!({
            "quests": quests,
            "objects": objects,
            "questgivers": questgivers,
            "rewards": {
                "xp": data::XP.iter().map(|l| l.to_vec()).collect::<Vec<_>>(),
                "max_money": data::MAX_LEVEL_MONEY.iter().map(|l| l.to_vec()).collect::<Vec<_>>(),
                "usual_money": data::USUAL_MONEY.to_vec(),
                "shapes": data::SHAPES.iter().map(|s| json!([s.0, s.1, s.2, s.3, s.4])).collect::<Vec<_>>(),
            },
        })
    }

    fn load(db: &mut Db, id: u32) {
        db.load_quest(id);
    }

    fn take_loaded(db: &mut Db) -> Option<Result<Box<QuestRecord>, String>> {
        db.quest.take()
    }

    /// `starters`: the items that start it, as edited (their `start_quest` is moved).
    fn save(db: &mut Db, before: &QuestRecord, after: Record, args: &Value, label: String, _sh: &Shared) -> Result<(), String> {
        let starters: Vec<u32> = match args.get("starters") {
            Some(Value::Array(a)) => a.iter().map(|v| v.as_u64().unwrap_or(0) as u32).collect(),
            _ => before.item_starters.clone(),
        };
        if starters.contains(&0) {
            return Err("a starter has nothing picked".into());
        }
        db.save_quest(before.clone(), after, starters, label);
        Ok(())
    }

    fn take_saved(db: &mut Db) -> Option<bool> {
        db.quest_saved.take()
    }

    fn ask_next_id(db: &mut Db) {
        db.ask_next_quest();
    }

    fn next_id(db: &Db) -> Option<u32> {
        db.next_quest
    }

    /// The wizard's quest ([`NewQuest`]; the id is picked again by the worker).
    fn add(db: &mut Db, args: &Value, _open: Option<&QuestRecord>) -> Result<(), String> {
        let title = args["title"].as_str().unwrap_or("").trim().to_string();
        if title.is_empty() {
            return Err("it needs a title".into());
        }
        let who = |v: &Value| (v["object"].as_bool().unwrap_or(false), v["id"].as_u64().unwrap_or(0) as u32);
        let giver = who(&args["giver"]);
        if giver.1 == 0 {
            return Err("it needs someone to give it".into());
        }
        let ender = who(&args["ender"]);
        if ender.1 == 0 {
            return Err("it needs someone to take it back".into());
        }
        let pairs = |v: &Value, most: usize| -> Vec<(u32, i64)> {
            v.as_array()
                .map(|a| {
                    a.iter()
                        .filter_map(|p| Some((p[0].as_u64()? as u32, p[1].as_i64().unwrap_or(1).max(1))))
                        .filter(|p| p.0 != 0)
                        .take(most)
                        .collect()
                })
                .unwrap_or_default()
        };
        let text = |k: &str| args[k].as_str().unwrap_or("").to_string();
        let int = |k: &str, d: i64| args[k].as_i64().unwrap_or(d);
        let level = int("level", 1).clamp(1, 255);
        db.add_quest(NewQuest {
            entry: 0,
            title,
            level,
            min_level: int("min_level", level).clamp(0, 255),
            races: int("races", 0),
            zone: int("zone", 0),
            giver,
            ender,
            make_giver: args["make_giver"].as_bool().unwrap_or(false),
            kills: pairs(&args["kills"], 4),
            items: pairs(&args["items"], 4),
            details: text("details"),
            objectives: text("objectives"),
            progress: text("progress"),
            completion: text("completion"),
            xp: int("xp", 0).max(0),
            max_money: int("max_money", 0).max(0),
            money: int("money", 0).max(0),
            choice: pairs(&args["choice"], 6),
            fixed: pairs(&args["fixed"], 4),
            rep: (args["rep"][0].as_u64().unwrap_or(0) as u32, args["rep"][1].as_i64().unwrap_or(0)),
        });
        Ok(())
    }

    fn take_added(db: &mut Db) -> Option<Result<u32, String>> {
        db.quest_added.take()
    }

    fn plan_delete(db: &mut Db, id: u32) -> Result<(), String> {
        db.plan_quest_delete(id);
        Ok(())
    }

    fn take_plan(db: &mut Db, _sh: &Shared) -> Option<Result<Value, String>> {
        let p = db.quest_delete_plan.take()?;
        Some(p.map(|p| plan_json(&p)))
    }

    // A quest has no lists of its own: the page asks one way only (`canDelete: "alone"`).
    fn delete(db: &mut Db, id: u32, _with_lists: bool) -> Result<(), String> {
        db.delete_quest(id);
        Ok(())
    }

    fn take_deleted(db: &mut Db) -> Option<Result<Vec<String>, String>> {
        db.quest_deleted.take().map(|r| r.map(|_| Vec::new()))
    }
}

/// `quest.drops` calls waiting for the worker (one asked at a time, in order).
#[derive(Resource, Default)]
pub struct WebQuestDrops {
    waiting: Vec<(u64, Vec<u32>)>,
    asked: bool,
}

/// `quest.drops {items}` → where those items drop.
pub fn drops(mut st: ResMut<WebQuestDrops>, mut db: ResMut<Db>, msgs: Res<WebMsgs>, mut out: ResMut<WebOut>) {
    if msgs.ready() {
        *st = WebQuestDrops::default();
    }
    for c in msgs.calls("quest.drops") {
        let items: Vec<u32> = c.args["items"]
            .as_array()
            .map(|a| a.iter().filter_map(|v| v.as_u64()).map(|v| v as u32).filter(|&v| v != 0).collect())
            .unwrap_or_default();
        st.waiting.push((c.id, items));
    }
    if st.asked {
        if let Some(d) = db.item_drops.take() {
            st.asked = false;
            let (call, _) = st.waiting.remove(0);
            out.reply(call, Ok(drops_json(&d)));
        }
    }
    if !st.asked {
        if let Some((_, items)) = st.waiting.first() {
            if items.is_empty() {
                let (call, _) = st.waiting.remove(0);
                out.reply(call, Ok(json!([])));
            } else {
                db.ask_item_drops(items.clone());
                db.item_drops = None;
                st.asked = true;
            }
        }
    }
}
