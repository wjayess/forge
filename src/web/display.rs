//! The display editor's back end for the page: a [`Kind`] (everything else about a web
//! editor is [`super::editor`]'s), and `sound.kit` for its ▶ buttons.

use bevy::prelude::*;
use serde_json::{json, Value};

use crate::db::{Db, Display, NewDisplay};
use crate::records::displays::{DisplayCatalog, DisplayRecord, SaveAs, EXTRA, INFO};
use crate::records::record::Record;

use super::editor::{Kind, Shared};
use super::{WebMsgs, WebOut};

impl Kind for Display {
    fn extra(rec: &DisplayRecord) -> Value {
        json!({
            "users": rec.users.iter().map(|(e, n)| json!([e, n])).collect::<Vec<_>>(),
            "extra_shared": rec.extra_shared,
            "next_extra": rec.next_extra,
        })
    }

    fn catalog_json(db: &Db) -> Value {
        catalog_json(&db.catalog::<Display>())
    }

    /// `how`: a display several creatures wear is changed for all of them, saved as a new
    /// display, or copied just for one creature.
    fn to_save(_: &DisplayRecord, _: &Record, args: &Value, _: &Shared) -> Result<SaveAs, String> {
        Ok(match args["how"]["kind"].as_str() {
            Some("all") | None => SaveAs::All,
            Some("new") => SaveAs::NewDisplay,
            Some("just_for") => SaveAs::JustFor {
                entry: args["how"]["entry"].as_u64().ok_or("no creature to copy it for")? as u32,
                column: args["how"]["column"].as_str().ok_or("no display slot to copy it for")?.to_string(),
            },
            Some(other) => return Err(format!("no way to save called {other}")),
        })
    }

    /// `base`: the display to copy; `model`: the model it shows; `label`: what the change
    /// calls that model.
    fn to_new(args: &Value, _: Option<&DisplayRecord>) -> Result<NewDisplay, String> {
        let n = |k: &str| args[k].as_u64().unwrap_or(0) as u32;
        Ok(NewDisplay { base: n("base"), model: n("model"), model_label: args["label"].as_str().unwrap_or("copy").to_string() })
    }

    fn preview(db: &Db, rec: &Record, _look: &Value, sig: u64, _sh: &Shared) -> Option<Option<(benilla_formats::CreatureModel, f32)>> {
        let cat = db.catalog::<Display>();
        Some(rec.rows(INFO).first().and_then(|info| {
            let w = crate::records::displays::want(&cat, info, rec.rows(EXTRA).first(), sig)?;
            Some((w.model, w.display_scale))
        }))
    }
}

/// ▶: play one of a sound kit's files.
pub fn sounds(db: Res<Db>, mut sounds: ResMut<crate::world::sound::Sounds>, msgs: Res<WebMsgs>, mut out: ResMut<WebOut>) {
    for c in msgs.calls("sound.kit") {
        let kit = c.args["kit"].as_u64().unwrap_or(0) as u32;
        sounds.play(db.catalog::<Display>().kits.get(&kit).map(Vec::as_slice).unwrap_or(&[]));
        out.reply(c.id, Ok(Value::Null));
    }
}

fn catalog_json(cat: &DisplayCatalog) -> Value {
    let displays: Vec<Value> = cat
        .displays
        .iter()
        .map(|d| json!([d.id, crate::records::displays::display_text(d), d.users, d.humanoid]))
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
