//! The display editor's back end for the page: a [`Kind`] (everything else about a web
//! editor is [`super::editor`]'s), and `sound.kit` for its ▶ buttons.

use std::sync::Arc;

use bevy::prelude::*;
use serde_json::{json, Value};

use crate::db::Db;
use crate::displays::{DisplayCatalog, DisplayRecord, SaveAs, EXTRA, INFO};
use crate::record::Record;

use super::editor::{Kind, Shared};
use super::{WebMsgs, WebOut};

pub struct Display;

impl Kind for Display {
    const KEY: &'static str = "display";
    type Loaded = DisplayRecord;

    fn id(loaded: &DisplayRecord) -> u32 {
        loaded.id
    }

    fn record(loaded: &DisplayRecord) -> &Record {
        &loaded.record
    }

    fn extra(rec: &DisplayRecord) -> Value {
        json!({
            "users": rec.users.iter().map(|(e, n)| json!([e, n])).collect::<Vec<_>>(),
            "extra_shared": rec.extra_shared,
            "next_extra": rec.next_extra,
        })
    }

    fn ask_catalog(db: &mut Db) {
        db.load_display_catalog();
    }

    fn catalog_stamp(db: &Db) -> usize {
        Arc::as_ptr(&db.display_catalog) as usize
    }

    fn catalog(db: &Db) -> Value {
        catalog_json(&db.display_catalog)
    }

    fn load(db: &mut Db, id: u32) {
        db.load_display(id);
    }

    fn take_loaded(db: &mut Db) -> Option<Result<Box<DisplayRecord>, String>> {
        db.display.take()
    }

    /// `how`: a display several creatures wear is changed for all of them, saved as a new
    /// display, or copied just for one creature.
    fn save(db: &mut Db, before: &DisplayRecord, after: Record, args: &Value, label: String, _: &Shared) -> Result<(), String> {
        let how = match args["how"]["kind"].as_str() {
            Some("all") | None => SaveAs::All,
            Some("new") => SaveAs::NewDisplay,
            Some("just_for") => SaveAs::JustFor {
                entry: args["how"]["entry"].as_u64().ok_or("no creature to copy it for")? as u32,
                column: args["how"]["column"].as_str().ok_or("no display slot to copy it for")?.to_string(),
            },
            Some(other) => return Err(format!("no way to save called {other}")),
        };
        db.save_display(before.clone(), after, how, label);
        Ok(())
    }

    fn take_saved(db: &mut Db) -> Option<bool> {
        db.display_saved.take()
    }

    fn ask_next_id(db: &mut Db) {
        db.ask_next_display();
    }

    fn next_id(db: &Db) -> Option<u32> {
        db.next_display
    }

    fn add(db: &mut Db, args: &Value, _: Option<&DisplayRecord>) -> Result<(), String> {
        let n = |k: &str| args[k].as_u64().unwrap_or(0) as u32;
        db.add_display(n("base"), n("model"), args["label"].as_str().unwrap_or("copy").to_string());
        Ok(())
    }

    fn take_added(db: &mut Db) -> Option<Result<u32, String>> {
        db.display_added.take()
    }

    fn preview(db: &Db, rec: &Record, _look: &Value, sig: u64, _sh: &Shared) -> Option<Option<(benilla_formats::CreatureModel, f32)>> {
        let cat = &db.display_catalog;
        Some(rec.rows(INFO).first().and_then(|info| {
            let w = crate::displays::want(cat, info, rec.rows(EXTRA).first(), sig)?;
            Some((w.model, w.display_scale))
        }))
    }
}

/// ▶: play one of a sound kit's files.
pub fn sounds(db: Res<Db>, mut sounds: ResMut<crate::sound::Sounds>, msgs: Res<WebMsgs>, mut out: ResMut<WebOut>) {
    for c in msgs.calls("sound.kit") {
        let kit = c.args["kit"].as_u64().unwrap_or(0) as u32;
        sounds.play(db.display_catalog.kits.get(&kit).map(Vec::as_slice).unwrap_or(&[]));
        out.reply(c.id, Ok(Value::Null));
    }
}

fn catalog_json(cat: &DisplayCatalog) -> Value {
    let displays: Vec<Value> = cat
        .displays
        .iter()
        .map(|d| json!([d.id, crate::displays::display_text(d), d.users, d.humanoid]))
        .collect();
    let models: Vec<Value> = cat.models.iter().map(|m| json!([m.id, m.name, m.path, m.scale])).collect();
    let voices: Vec<Value> =
        cat.voices.iter().map(|v| json!([v.id, v.name, v.hello, v.goodbye, v.pissed])).collect();
    let mut kits: Vec<u32> = cat.kits.iter().filter(|(_, f)| !f.is_empty()).map(|(k, _)| *k).collect();
    kits.sort_unstable();
    let mut skins: Vec<(&u32, &Vec<[String; 3]>)> = cat.skins.iter().collect();
    skins.sort_by_key(|(m, _)| **m);
    let mut looks: Vec<Value> = cat
        .looks
        .iter()
        .map(|((race, sex), l)| {
            let pairs = |m: &std::collections::HashMap<u32, u32>| {
                let mut v: Vec<(u32, u32)> = m.iter().map(|(k, n)| (*k, *n)).collect();
                v.sort_unstable();
                v
            };
            json!({
                "race": race,
                "sex": sex,
                "skins": l.skins,
                "faces": pairs(&l.faces),
                "hair_styles": l.hair_styles,
                "hair_colors": pairs(&l.hair_colors),
                "facial_hair": l.facial_hair,
            })
        })
        .collect();
    looks.sort_by_key(|l| (l["race"].as_u64(), l["sex"].as_u64()));
    json!({
        "displays": displays,
        "models": models,
        "voices": voices,
        "sound_sets": cat.sound_sets,
        "kits": kits,
        "skins": skins,
        "item_looks": cat.item_displays,
        "looks": looks,
    })
}
