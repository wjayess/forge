//! Creature displays for the display editor: what a display is made of, read and saved on the
//! database worker.
//!
//! A display (`CreatureDisplayInfo.dbc`) names a model (`CreatureModelData.dbc`), its skins,
//! size and opacity, its combat sounds (`CreatureSoundData`) and its click voice (`NPCSounds`:
//! greeting, farewell, annoyed). A humanoid's points at a `CreatureDisplayInfoExtra.dbc` row
//! (race, gender, face, hair, worn items, baked skin). The server adds
//! `creature_display_info_addon` (by display and client build): its reach, size for combat,
//! walking and running speed, gender and the other gender's display.
//!
//! The editor's [`Record`] holds the display's row ([`INFO`]), its humanoid row ([`EXTRA`], none
//! for a creature model) and its addon rows ([`ADDON`]); the client rows are DBC rows typed as
//! `Row`s ([`crate::dbc_table`]). Save writes the changed tables as files
//! ([`crate::display_dbc::file_items`]) and the addon rows, one history entry.

use std::collections::HashMap;

use mysql::prelude::Queryable;
use mysql::{Conn, Value};

use crate::dbc_table::{id_of, DbcTable, Kind};
use crate::display_dbc::{self, DISPLAY_EXTRA, DISPLAY_INFO, MODEL_DATA, NPC_SOUNDS, SOUND_ENTRIES};
use crate::history::{q, History, HistoryError, Item, Row};
use crate::record::{self, float, int, text, Record};
use crate::sandbox::SandboxSetup;

/// The record's parts.
pub const INFO: &str = "dbc:CreatureDisplayInfo";
pub const EXTRA: &str = "dbc:CreatureDisplayInfoExtra";
pub const ADDON: &str = "creature_display_info_addon";

/// The client build VMaNGOS serves (1.12.1): the addon row it uses is the newest at or below it.
pub const BUILD: i64 = 5875;

/// One display in the list.
#[derive(Clone, Debug)]
pub struct DisplaySummary {
    pub id: u32,
    /// The model's short name ("Gnoll").
    pub model: String,
    /// The first creature wearing it, if any.
    pub user: String,
    pub users: u32,
    pub humanoid: bool,
}

/// A model display can use.
#[derive(Clone, Debug)]
pub struct ModelInfo {
    pub id: u32,
    pub path: String,
    pub name: String,
    pub scale: f32,
    /// Its own combat sounds (`CreatureModelData.SoundID`), used when the display names none.
    pub sound: u32,
    /// `BloodID` and `CollisionHeight`, for the preview.
    pub blood: i32,
    pub collision_height: f32,
}

/// A click voice (`NPCSounds` row): what a player hears when clicking the creature.
#[derive(Clone, Debug)]
pub struct Voice {
    pub id: u32,
    /// From its greeting kit's name ("Human Male Standard").
    pub name: String,
    pub hello: u32,
    pub goodbye: u32,
    pub pissed: u32,
}

/// Everything the display editor names things with, from the sandbox's client tables.
#[derive(Clone, Debug, Default)]
pub struct DisplayCatalog {
    pub displays: Vec<DisplaySummary>,
    pub models: Vec<ModelInfo>,
    pub voices: Vec<Voice>,
    /// Combat sound sets (`CreatureSoundData` ids), named by a model that uses them.
    pub sound_sets: Vec<(u32, String)>,
    /// Sound kit → its files in the archives (every kit a voice uses), for ▶.
    pub kits: HashMap<u32, Vec<String>>,
    /// Model → the skin sets its displays use, most used first.
    pub skins: HashMap<u32, Vec<[String; 3]>>,
    /// `ItemDisplayInfo` ids → model or icon names, for the worn items.
    pub item_displays: Vec<(u32, String)>,
    /// (race, sex) → how many of each humanoid look option the client's tables have.
    pub looks: HashMap<(u8, u8), LookRanges>,
}

/// How many skin colours, faces, hair styles and colours and facial hairs a race and sex have
/// in the client's tables (`CharSections.dbc`, NPC-only rows included: NPCs use more skin
/// colours and faces than character creation offers; `CharHairGeosets.dbc`,
/// `CharacterFacialHairStyles.dbc`). Each counts options 0…N−1.
#[derive(Clone, Debug, Default)]
pub struct LookRanges {
    pub skins: u32,
    /// Faces for each skin colour.
    pub faces: HashMap<u32, u32>,
    pub hair_styles: u32,
    /// Hair colours for each hair style.
    pub hair_colors: HashMap<u32, u32>,
    pub facial_hair: u32,
}

/// Every race and sex's [`LookRanges`] from the chain's tables (missing tables count nothing).
pub fn look_ranges(chain: &mut benilla_formats::Chain) -> HashMap<(u8, u8), LookRanges> {
    let mut out: HashMap<(u8, u8), LookRanges> = HashMap::new();
    let up = |n: &mut u32, i: u32| *n = (*n).max(i + 1);
    if let Ok(d) = crate::dbc::Dbc::open(chain, "DBFilesClient\\CharSections.dbc") {
        for i in 0..d.len() {
            let (race, sex, kind, var, color) = (d.u32(i, 1), d.u32(i, 2), d.u32(i, 3), d.u32(i, 4), d.u32(i, 5));
            let r = out.entry((race as u8, sex as u8)).or_default();
            match kind {
                0 => up(&mut r.skins, color),
                1 => up(r.faces.entry(color).or_default(), var),
                2 => up(&mut r.facial_hair, var),
                3 => {
                    up(&mut r.hair_styles, var);
                    up(r.hair_colors.entry(var).or_default(), color);
                }
                _ => {}
            }
        }
    }
    if let Ok(d) = crate::dbc::Dbc::open(chain, "DBFilesClient\\CharHairGeosets.dbc") {
        for i in 0..d.len() {
            let r = out.entry((d.u32(i, 1) as u8, d.u32(i, 2) as u8)).or_default();
            up(&mut r.hair_styles, d.u32(i, 3));
        }
    }
    if let Ok(d) = crate::dbc::Dbc::open(chain, "DBFilesClient\\CharacterFacialHairStyles.dbc") {
        for i in 0..d.len() {
            let r = out.entry((d.u32(i, 0) as u8, d.u32(i, 1) as u8)).or_default();
            up(&mut r.facial_hair, d.u32(i, 2));
        }
    }
    out
}

/// One display, loaded.
#[derive(Clone, Debug)]
pub struct DisplayRecord {
    pub id: u32,
    pub record: Record,
    /// Creatures wearing it (entry, name), in any display slot.
    pub users: Vec<(u32, String)>,
    /// Other displays sharing its humanoid row.
    pub extra_shared: Vec<u32>,
    /// The id a new humanoid row (or a copy of a shared one) gets.
    pub next_extra: u32,
}

impl DisplayRecord {
    /// The addon row the server uses (newest build ≤ 1.12.1's).
    pub fn addon_row(rec: &Record) -> Option<usize> {
        rec.rows(ADDON)
            .iter()
            .enumerate()
            .filter(|(_, r)| int(r, "build") <= BUILD)
            .max_by_key(|(_, r)| int(r, "build"))
            .map(|(i, _)| i)
    }
}

/// `Creature\Gnoll\Gnoll.mdx` → `Gnoll`.
pub fn model_name(path: &str) -> String {
    let file = path.rsplit(['\\', '/']).next().unwrap_or(path);
    file.split('.').next().unwrap_or(file).to_string()
}

/// "HumanMaleStandardNPCGreetings" → "Human Male Standard".
pub fn voice_name(kit: &str) -> String {
    let mut out = String::new();
    let chars: Vec<char> = kit.chars().collect();
    for (i, &c) in chars.iter().enumerate() {
        if c == '_' {
            out.push(' ');
            continue;
        }
        let prev = i.checked_sub(1).map(|p| chars[p]);
        let next = chars.get(i + 1).copied();
        // A word starts at a capital after a small letter ("ManStandard"), or at the last
        // capital of a run that a small letter follows ("NPCGreetings").
        let starts = c.is_ascii_uppercase()
            && prev.is_some_and(|p| {
                p.is_ascii_lowercase()
                    || p.is_ascii_digit()
                    || (p.is_ascii_uppercase() && next.is_some_and(|n| n.is_ascii_lowercase()))
            });
        if starts {
            out.push(' ');
        }
        out.push(c);
    }
    let mut words: Vec<&str> = out.split_whitespace().collect();
    // The kit's kind, the same on every voice.
    while words
        .last()
        .is_some_and(|w| matches!(w.to_ascii_lowercase().as_str(), "npc" | "greeting" | "greetings" | "hello"))
    {
        words.pop();
    }
    if let Some(i) = words.iter().position(|w| w.eq_ignore_ascii_case("npc")) {
        words.remove(i);
    }
    words.join(" ")
}

fn str_of(row: &Row, col: &str) -> String {
    record::text(row, col)
}

/// Each creature's effective display slots: entry → (name, [display_id1..4]).
fn wearers(conn: &mut Conn, world: &str, patch: u32) -> Result<Vec<(u32, String, [u32; 4])>, HistoryError> {
    type R = (u32, Option<String>, u32, u32, u32, u32);
    let rows: Vec<R> = conn.exec(
        format!(
            "SELECT `entry`, `name`, `display_id1`, `display_id2`, `display_id3`, `display_id4` \
             FROM {}.`creature_template` WHERE `patch` <= ? ORDER BY `entry`, `patch`",
            q(world)
        ),
        (patch,),
    )?;
    let mut out: Vec<(u32, String, [u32; 4])> = Vec::new();
    for (entry, name, a, b, c, d) in rows {
        let s = (entry, name.unwrap_or_default(), [a, b, c, d]);
        match out.last_mut() {
            Some(last) if last.0 == entry => *last = s,
            _ => out.push(s),
        }
    }
    Ok(out)
}

fn other(e: impl std::fmt::Display) -> HistoryError {
    HistoryError::Other(e.to_string())
}

/// The catalog, from the sandbox's client tables and the creatures wearing each display.
pub fn catalog(
    conn: &mut Conn,
    world: &str,
    patch: u32,
    setup: &SandboxSetup,
) -> Result<DisplayCatalog, HistoryError> {
    let mut chain = display_dbc::chain(setup).map_err(other)?;
    let info = display_dbc::read(&mut chain, &DISPLAY_INFO).map_err(other)?;
    let models_t = display_dbc::read(&mut chain, &MODEL_DATA).map_err(other)?;
    let extra_ids: std::collections::HashSet<u32> = display_dbc::read(&mut chain, &DISPLAY_EXTRA)
        .map(|t| t.rows.iter().map(id_of).collect())
        .unwrap_or_default();
    let models: Vec<ModelInfo> = models_t
        .rows
        .iter()
        .map(|r| {
            let path = str_of(r, "ModelName");
            ModelInfo {
                id: id_of(r),
                name: model_name(&path),
                path,
                scale: record::float(r, "ModelScale") as f32,
                sound: int(r, "SoundID") as u32,
                blood: int(r, "BloodID") as u32 as i32,
                collision_height: record::float(r, "CollisionHeight") as f32,
            }
        })
        .collect();
    let model_of: HashMap<u32, &ModelInfo> = models.iter().map(|m| (m.id, m)).collect();

    let mut users: HashMap<u32, (u32, String)> = HashMap::new();
    for (_, name, slots) in wearers(conn, world, patch)? {
        for d in slots.into_iter().filter(|&d| d != 0) {
            let e = users.entry(d).or_insert((0, name.clone()));
            e.0 += 1;
        }
    }
    let mut skins: HashMap<u32, HashMap<[String; 3], u32>> = HashMap::new();
    let mut sound_sets: HashMap<u32, String> = HashMap::new();
    let mut displays = Vec::with_capacity(info.rows.len());
    for r in &info.rows {
        let id = id_of(r);
        let model_id = int(r, "ModelID") as u32;
        let model = model_of.get(&model_id).map(|m| m.name.clone()).unwrap_or_default();
        let tex = [
            str_of(r, "TextureVariation0"),
            str_of(r, "TextureVariation1"),
            str_of(r, "TextureVariation2"),
        ];
        if tex.iter().any(|t| !t.is_empty()) {
            *skins.entry(model_id).or_default().entry(tex).or_insert(0) += 1;
        }
        let sound = int(r, "SoundID") as u32;
        if sound != 0 {
            sound_sets.entry(sound).or_insert_with(|| model.clone());
        }
        let (n, user) = users.get(&id).cloned().unwrap_or_default();
        let ext = int(r, "ExtendedDisplayInfoID") as u32;
        displays.push(DisplaySummary {
            id,
            model,
            user,
            users: n,
            humanoid: ext != 0 && extra_ids.contains(&ext),
        });
    }
    for m in &models {
        if m.sound != 0 {
            sound_sets.entry(m.sound).or_insert_with(|| m.name.clone());
        }
    }
    let skins = skins
        .into_iter()
        .map(|(m, sets)| {
            let mut v: Vec<([String; 3], u32)> = sets.into_iter().collect();
            v.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
            (m, v.into_iter().map(|(t, _)| t).collect())
        })
        .collect();

    // Voices, named by their greeting kit; the kits' files for ▶.
    let kits_t = display_dbc::read(&mut chain, &SOUND_ENTRIES).map_err(other)?;
    let kit_rows: HashMap<u32, &Row> = kits_t.rows.iter().map(|r| (id_of(r), r)).collect();
    let mut voices = Vec::new();
    let mut kits: HashMap<u32, Vec<String>> = HashMap::new();
    if let Ok(t) = display_dbc::read(&mut chain, &NPC_SOUNDS) {
        for r in &t.rows {
            let (hello, goodbye, pissed) = (
                int(r, "Hello") as u32,
                int(r, "Goodbye") as u32,
                int(r, "Pissed") as u32,
            );
            let name = kit_rows
                .get(&hello)
                .map(|k| voice_name(&str_of(k, "Name")))
                .filter(|n| !n.is_empty())
                .unwrap_or_else(|| format!("Voice {}", id_of(r)));
            for kit in [hello, goodbye, pissed] {
                if let Some(k) = kit_rows.get(&kit) {
                    let dir = str_of(k, "DirectoryBase");
                    let files: Vec<String> = (0..10)
                        .map(|i| str_of(k, &format!("File{i}")))
                        .filter(|f| !f.is_empty())
                        .map(|f| {
                            if dir.is_empty() || dir.ends_with('\\') {
                                format!("{dir}{f}")
                            } else {
                                format!("{dir}\\{f}")
                            }
                        })
                        .collect();
                    kits.insert(kit, files);
                }
            }
            voices.push(Voice {
                id: id_of(r),
                name,
                hello,
                goodbye,
                pissed,
            });
        }
    }
    voices.sort_by(|a, b| a.name.cmp(&b.name).then(a.id.cmp(&b.id)));
    let mut sound_sets: Vec<(u32, String)> = sound_sets.into_iter().collect();
    sound_sets.sort();

    // Worn items: an ItemDisplayInfo look, named by the first item using it, else its icon.
    let item_names: Vec<(u32, Option<String>)> = conn.exec(
        format!(
            "SELECT `display_id`, `name` FROM {}.`item_template` WHERE `patch` <= ? \
             ORDER BY `entry`",
            q(world)
        ),
        (patch,),
    )?;
    let mut by_display: HashMap<u32, String> = HashMap::new();
    for (d, n) in item_names {
        if let Some(n) = n.filter(|n| !n.is_empty()) {
            by_display.entry(d).or_insert(n);
        }
    }
    let item_displays = crate::dbc::Dbc::open(&mut chain, "DBFilesClient\\ItemDisplayInfo.dbc")
        .map(|d| {
            (0..d.len())
                .map(|i| {
                    let id = d.u32(i, 0);
                    let name = by_display
                        .get(&id)
                        .cloned()
                        .unwrap_or_else(|| model_name(d.str(i, 5)));
                    (id, name)
                })
                .collect()
        })
        .unwrap_or_default();
    let looks = look_ranges(&mut chain);
    Ok(DisplayCatalog {
        displays,
        models,
        voices,
        sound_sets,
        kits,
        skins,
        item_displays,
        looks,
    })
}

/// A table's typed blank row (the editor's new-row template) and the integer ranges.
fn dbc_defaults(rec: &mut Record, table: &str, t: &DbcTable) {
    rec.defaults.insert(table.to_string(), t.blank(0));
    for (c, k) in &t.columns {
        let range = match k {
            Kind::UInt => (0, i64::from(u32::MAX)),
            Kind::Int => (i64::from(i32::MIN), i64::from(i32::MAX)),
            _ => continue,
        };
        let range = if c == "CreatureModelAlpha" { (0, 255) } else { range };
        rec.limits.insert((table.to_string(), c.clone()), range);
    }
}

/// One display with its humanoid row, its addon rows and who wears it.
pub fn load(
    conn: &mut Conn,
    world: &str,
    patch: u32,
    setup: &SandboxSetup,
    id: u32,
) -> Result<DisplayRecord, HistoryError> {
    let mut chain = display_dbc::chain(setup).map_err(other)?;
    let info = display_dbc::read(&mut chain, &DISPLAY_INFO).map_err(other)?;
    let extra = display_dbc::read(&mut chain, &DISPLAY_EXTRA).map_err(other)?;
    let row = info
        .find(id)
        .cloned()
        .ok_or_else(|| other(format!("there is no display {id}")))?;
    let mut rec = record::load(conn, world, &[(ADDON, "display_id", Value::from(id))])?;
    dbc_defaults(&mut rec, INFO, &info);
    dbc_defaults(&mut rec, EXTRA, &extra);
    let ext = int(&row, "ExtendedDisplayInfoID") as u32;
    rec.rows_mut(INFO).push(row);
    let ext_row = (ext != 0).then(|| extra.find(ext).cloned()).flatten();
    rec.rows_mut(EXTRA).extend(ext_row.clone());
    let extra_shared = if ext_row.is_some() {
        info.rows
            .iter()
            .filter(|r| int(r, "ExtendedDisplayInfoID") as u32 == ext && id_of(r) != id)
            .map(id_of)
            .collect()
    } else {
        Vec::new()
    };
    let users = wearers(conn, world, patch)?
        .into_iter()
        .filter(|(_, _, slots)| slots.contains(&id))
        .map(|(e, n, _)| (e, n))
        .collect();
    let real_next = benilla_formats::Chain::open(&setup.client_data)
        .ok()
        .and_then(|mut c| display_dbc::read(&mut c, &DISPLAY_EXTRA).ok())
        .map_or(0, |t| t.next_id());
    Ok(DisplayRecord {
        id,
        record: rec,
        users,
        extra_shared,
        next_extra: extra.next_id().max(real_next),
    })
}

/// The next free display id (past the sandbox's and the real client's).
pub fn next_id(setup: &SandboxSetup) -> Result<u32, HistoryError> {
    let mut chain = display_dbc::chain(setup).map_err(other)?;
    let sandbox = display_dbc::read(&mut chain, &DISPLAY_INFO).map_err(other)?.next_id();
    let real = benilla_formats::Chain::open(&setup.client_data)
        .ok()
        .and_then(|mut c| display_dbc::read(&mut c, &DISPLAY_INFO).ok())
        .map_or(0, |t| t.next_id());
    Ok(sandbox.max(real))
}

/// The history items that turn `before` into `after`: the client tables as files, the addon
/// rows as rows. `after`'s info row may carry a new humanoid row id (a copy or a new look).
pub fn save_items(
    conn: &mut Conn,
    h: &mut History,
    setup: &SandboxSetup,
    before: &Record,
    after: &Record,
) -> Result<Vec<Item>, HistoryError> {
    let mut chain = display_dbc::chain(setup).map_err(other)?;
    let mut changed: Vec<(&crate::dbc_table::Schema, DbcTable)> = Vec::new();
    if before.rows(INFO) != after.rows(INFO) {
        let mut t = display_dbc::read(&mut chain, &DISPLAY_INFO).map_err(other)?;
        for r in after.rows(INFO) {
            t.put(r.clone());
        }
        changed.push((&DISPLAY_INFO, t));
    }
    if before.rows(EXTRA) != after.rows(EXTRA) {
        let mut t = display_dbc::read(&mut chain, &DISPLAY_EXTRA).map_err(other)?;
        // A humanoid row no display points at any more stays: others may (and it's harmless).
        for r in after.rows(EXTRA) {
            t.put(r.clone());
        }
        changed.push((&DISPLAY_EXTRA, t));
    }
    let refs: Vec<(&crate::dbc_table::Schema, &DbcTable)> =
        changed.iter().map(|(s, t)| (*s, t)).collect();
    let mut items = display_dbc::file_items(setup, h.store(), &refs).map_err(other)?;
    let pk = h.key_columns(conn, ADDON)?;
    items.extend(record::diff(ADDON, &pk, before.rows(ADDON), after.rows(ADDON)));
    Ok(items)
}

/// A new display: a copy of `base` (its skins, size, voice, humanoid look as a row of its own,
/// server values), or a plain one on `model` when `base` is 0. Returns its id and the entry's
/// items (not yet recorded), so a caller can add its own (a creature repointed to it).
pub fn new_display_items(
    conn: &mut Conn,
    h: &mut History,
    setup: &SandboxSetup,
    base: u32,
    model: u32,
    patch: u32,
    tweak: &dyn Fn(&mut Row),
) -> Result<(u32, Vec<Item>), HistoryError> {
    let world = h.world().to_string();
    let id = next_id(setup)?;
    let mut before = Record::default();
    let mut after = Record::default();
    if base != 0 {
        let b = load(conn, &world, patch, setup, base)?;
        let mut info = b.record.rows(INFO).first().cloned().unwrap_or_default();
        record::set_int(&mut info, "ID", i64::from(id));
        if model != 0 {
            record::set_int(&mut info, "ModelID", i64::from(model));
        }
        tweak(&mut info);
        if let Some(extra) = b.record.rows(EXTRA).first() {
            // Its own humanoid row, so changing its look never changes the original's.
            let mut extra = extra.clone();
            record::set_int(&mut extra, "ID", i64::from(b.next_extra));
            record::set_int(&mut info, "ExtendedDisplayInfoID", i64::from(b.next_extra));
            after.rows_mut(EXTRA).push(extra);
        }
        after.rows_mut(INFO).push(info);
        if let Some(i) = DisplayRecord::addon_row(&b.record) {
            let mut a = b.record.rows(ADDON)[i].clone();
            record::set_int(&mut a, "display_id", i64::from(id));
            record::set_int(&mut a, "build", 0);
            after.rows_mut(ADDON).push(a);
        }
    } else {
        let mut chain = display_dbc::chain(setup).map_err(other)?;
        let t = display_dbc::read(&mut chain, &DISPLAY_INFO).map_err(other)?;
        let mut info = t.blank(id);
        record::set_int(&mut info, "ModelID", i64::from(model));
        record::set_float(&mut info, "CreatureModelScale", 1.0);
        record::set_int(&mut info, "CreatureModelAlpha", 255);
        record::set_int(&mut info, "SizeClass", -1);
        tweak(&mut info);
        after.rows_mut(INFO).push(info);
        let mut a = crate::edits::default_row(conn, &world, ADDON)?;
        record::set_int(&mut a, "display_id", i64::from(id));
        after.rows_mut(ADDON).push(a);
    }
    before.rows_mut(INFO);
    let items = save_items(conn, h, setup, &before, &after)?;
    Ok((id, items))
}

/// How a display editor Save goes when creatures wear the display.
#[derive(Clone, Debug)]
pub enum SaveAs {
    /// The display itself changes (for every creature wearing it).
    All,
    /// A new display with the edits; the original stays and nothing wears the copy yet.
    NewDisplay,
    /// A new display with the edits, worn by this creature in `column` (`display_id1`…4 or
    /// `mount_display_id`) instead of the original, in every patch row naming it there.
    JustFor { entry: u32, column: String },
}

/// The items for a copy of an edited display (`after`, from `before`): its own id, its own
/// humanoid row, its server row. Returns the copy's id.
pub fn copy_items(
    conn: &mut Conn,
    h: &mut History,
    setup: &SandboxSetup,
    before: &DisplayRecord,
    after: &Record,
) -> Result<(u32, Vec<Item>), HistoryError> {
    let id = next_id(setup)?;
    let mut copy = Record::default();
    let mut info = after.rows(INFO).first().cloned().ok_or_else(|| other("the display has no row"))?;
    record::set_int(&mut info, "ID", i64::from(id));
    if let Some(extra) = after.rows(EXTRA).first() {
        // Its own humanoid row, so the original's look stays as it was.
        let mut extra = extra.clone();
        record::set_int(&mut extra, "ID", i64::from(before.next_extra));
        record::set_int(&mut info, "ExtendedDisplayInfoID", i64::from(before.next_extra));
        copy.rows_mut(EXTRA).push(extra);
    }
    copy.rows_mut(INFO).push(info);
    if let Some(i) = DisplayRecord::addon_row(after) {
        let mut a = after.rows(ADDON)[i].clone();
        record::set_int(&mut a, "display_id", i64::from(id));
        record::set_int(&mut a, "build", 0);
        copy.rows_mut(ADDON).push(a);
    }
    let mut empty = Record::default();
    empty.rows_mut(INFO);
    let items = save_items(conn, h, setup, &empty, &copy)?;
    Ok((id, items))
}

/// The items pointing a creature's `column` (every patch row naming `from` there) at `to`.
pub fn repoint_items(
    conn: &mut Conn,
    h: &mut History,
    entry: u32,
    column: &str,
    from: u32,
    to: u32,
) -> Result<Vec<Item>, HistoryError> {
    const COLUMNS: [&str; 5] = ["display_id1", "display_id2", "display_id3", "display_id4", "mount_display_id"];
    if !COLUMNS.contains(&column) {
        return Err(other(format!("not a display column: {column}")));
    }
    let table = crate::creatures::TEMPLATE;
    let world = h.world().to_string();
    let rows = crate::history::read_rows(
        conn,
        &format!("SELECT * FROM {}.{} WHERE `entry` = ?", q(&world), q(table)),
        vec![Value::from(entry)],
    )?;
    let mut after = rows.clone();
    for r in &mut after {
        if int(r, column) == i64::from(from) {
            record::set_int(r, column, i64::from(to));
        }
    }
    let pk = h.key_columns(conn, table)?;
    Ok(record::diff(table, &pk, &rows, &after))
}

/// Save the display editor's edits as `how` says: one entry. Returns how many things changed
/// and the display to open afterwards (the copy, when one was made).
pub fn save_as(
    conn: &mut Conn,
    h: &mut History,
    setup: &SandboxSetup,
    before: &DisplayRecord,
    after: &Record,
    how: &SaveAs,
    label: &str,
) -> Result<(usize, u32), HistoryError> {
    let (open, items) = match how {
        SaveAs::All => (before.id, save_items(conn, h, setup, &before.record, after)?),
        SaveAs::NewDisplay => copy_items(conn, h, setup, before, after)?,
        SaveAs::JustFor { entry, column } => {
            let (id, mut items) = copy_items(conn, h, setup, before, after)?;
            items.extend(repoint_items(conn, h, *entry, column, before.id, id)?);
            (id, items)
        }
    };
    if items.is_empty() {
        return Ok((0, open));
    }
    h.record(conn, label, None, &items)?;
    Ok((items.len(), open))
}

/// Make a new display (the ✚ New display wizard): one entry "Add display N (<model>)".
pub fn new_display(
    conn: &mut Conn,
    h: &mut History,
    setup: &SandboxSetup,
    base: u32,
    model: u32,
    patch: u32,
    model_label: &str,
) -> Result<u32, HistoryError> {
    let (id, items) = new_display_items(conn, h, setup, base, model, patch, &|_| {})?;
    h.record(conn, &format!("Add display {id} ({model_label})"), None, &items)?;
    Ok(id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn voices_read_as_words() {
        assert_eq!(voice_name("HumanMaleStandardNPCGreetings"), "Human Male Standard");
        assert_eq!(voice_name("OrcFemaleNPCGreeting"), "Orc Female");
        assert_eq!(voice_name("GoblinMaleGruffNPCGreetings"), "Goblin Male Gruff");
        assert_eq!(voice_name("Dwarf_Male_Gruff"), "Dwarf Male Gruff");
    }

    #[test]
    fn model_names_are_the_file_stem() {
        assert_eq!(model_name("Creature\\Gnoll\\Gnoll.mdx"), "Gnoll");
        assert_eq!(model_name("Character\\Human\\Male\\HumanMale.mdx"), "HumanMale");
    }
}

/// A display's list line: "Gnoll · Hogger", "Gnoll", or its id when it names no model.
pub fn display_text(s: &DisplaySummary) -> String {
    match (s.model.is_empty(), s.user.is_empty()) {
        (true, _) => format!("Display {}", s.id),
        (false, true) => s.model.clone(),
        (false, false) => format!("{} · {}", s.model, s.user),
    }
}

/// The edited display as the engine resolves one (`CreatureCatalog::model`).
pub(crate) fn want(cat: &DisplayCatalog, info: &Row, extra: Option<&Row>, sig: u64) -> Option<crate::models::PreviewWant> {
    let m = cat.models.iter().find(|m| m.id == int(info, "ModelID") as u32)?;
    let scale = match float(info, "CreatureModelScale") as f32 {
        s if s > 0.0 => s,
        _ => 1.0,
    };
    let some = |s: String| (!s.is_empty()).then_some(s);
    let textures = [0, 1, 2].map(|i| some(text(info, &format!("TextureVariation{i}"))));
    let humanoid = (int(info, "ExtendedDisplayInfoID") != 0)
        .then(|| extra.map(|e| benilla_formats::NpcAppearance {
            race: int(e, "Race") as u8,
            sex: int(e, "Sex") as u8,
            skin: int(e, "SkinColor") as u8,
            face: int(e, "FaceType") as u8,
            hair_style: int(e, "HairStyle") as u8,
            hair_color: int(e, "HairColor") as u8,
            facial_hair: int(e, "FacialHair") as u8,
            equipment: std::array::from_fn(|i| int(e, &format!("Equipment{i}")) as u32),
            bake_name: some(text(e, "BakeName")),
        }))
        .flatten();
    Some(crate::models::PreviewWant {
        sig,
        model: benilla_formats::CreatureModel {
            model_path: m.path.clone(),
            scale: m.scale * scale,
            textures,
            npc_appearance: humanoid,
            blood_display: int(info, "BloodLevel") as i32,
            blood_model: m.blood,
            collision_height: m.collision_height,
        },
        display_scale: scale,
    })
}

