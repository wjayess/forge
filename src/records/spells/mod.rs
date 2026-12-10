//! Spells for the spell editor: what an item, an enchantment, a creature or a script casts.
//!
//! A spell is kept twice, and forge saves both in one change:
//! - the server's row of `spell_template`, which is all VMaNGOS reads of a spell. It has a
//!   row per client build; the server uses the newest at or below 1.12.1's
//!   ([`record::served`]), and that is the one the editor edits, shown as the server ends
//!   up using it ([`corrections`]: its `spell_mod` and `spell_effect_mod` tables replace
//!   some columns after reading it).
//! - the client's row of `Spell.dbc` (`dbc:Spell`), which the game reads for the name, the
//!   tooltip and what it shows. Its fields have the server's column names
//!   ([`crate::client::schemas::SPELL`]); a save writes it only the columns that were
//!   edited, so where Blizzard's client and the server already differ they stay so. A spell
//!   the client lacks (24 of the server's) stays the server's alone; a new one goes to both.
//!
//! What names a spell is only read here ([`users`]).

pub mod corrections;
pub mod users;

use bevy::prelude::*;
use mysql::prelude::Queryable;
use mysql::{Conn, Value};

use crate::changes::folder::ChangesFolder;
use crate::changes::history::{q, same_cell, same_row, History, HistoryError, Item, Row};
use crate::client::catalog::Catalogs;
use crate::client::dbc_file::DbcFile;
use crate::client::schemas::{table_name, SPELL};
use crate::client::tables::Client;
use crate::records::record::{self, get, get_mut, set_int, set_text, Record};
use crate::records::sql;

use corrections::Corrections;
use users::UsedBy;

/// The record's one part: the spell's row of the server's table.
pub const SPELLS: &str = "spell_template";
/// The last id a spell can have (`spell_template.entry` holds 16 bits).
const LAST_ID: u32 = 65535;
/// The server's whole family mask, which the client keeps as two fields: this one's low half
/// under the same name, and its high half.
const FAMILY_FLAGS: &str = "spellFamilyFlags";
const FAMILY_FLAGS_HIGH: &str = "spellFamilyFlags2";
/// The client's texts, each followed by the other seven languages' (`name1` … `name7`) and
/// by a field saying which languages it has (`nameFlags`).
const TEXTS: [&str; 4] = ["name", "nameSubtext", "description", "auraDescription"];
const OTHER_LANGUAGES: std::ops::RangeInclusive<usize> = 1..=7;

fn other(e: impl std::fmt::Display) -> HistoryError {
    HistoryError::Other(e.to_string())
}

/// One spell in the editor's list.
#[derive(Clone, Debug)]
pub struct SpellSummary {
    pub id: u32,
    pub name: String,
    /// "Rank 2", or nothing.
    pub rank: String,
}

/// Every spell, by id.
#[derive(Default)]
pub struct SpellCatalog {
    pub spells: Vec<SpellSummary>,
}

/// A spell as read.
#[derive(Clone, Debug)]
pub struct SpellRecord {
    pub id: u32,
    /// Its row the server uses, as the server ends up using it (its corrections applied).
    pub record: Record,
    /// That row as the table has it.
    stored: Row,
    corrections: Corrections,
    /// Whether the client has the spell too.
    pub in_client: bool,
    /// The first of each kind of thing naming it.
    pub users: Vec<UsedBy>,
}

impl SpellRecord {
    /// The columns shown as a correction has them, not as `spell_template` does.
    pub fn corrected(&self) -> Vec<String> {
        self.corrections.held()
    }
}

/// Every spell, by the row the server uses.
pub fn list(conn: &mut Conn, world: &str) -> Result<Vec<SpellSummary>, HistoryError> {
    let rows: Vec<(u32, Option<String>, Option<String>)> = conn.exec(
        format!("SELECT `entry`, `name`, `nameSubtext` FROM {}.{} WHERE `build` <= ? ORDER BY `entry`, `build`", q(world), q(SPELLS)),
        (record::BUILD,),
    )?;
    // Ordered by build, the last row of each id is the one used.
    let mut spells: Vec<SpellSummary> = Vec::new();
    for (id, name, rank) in rows {
        let spell = SpellSummary { id, name: name.unwrap_or_default(), rank: rank.unwrap_or_default() };
        match spells.last_mut() {
            Some(last) if last.id == id => *last = spell,
            _ => spells.push(spell),
        }
    }
    Ok(spells)
}

/// A spell's row the server uses (alone in a record, as stored) and its corrections.
fn served(conn: &mut Conn, world: &str, id: u32) -> Result<(Record, Corrections), HistoryError> {
    let mut record = record::load(conn, world, &[(SPELLS, "entry", Value::from(id))])?;
    let at = record::served(record.rows(SPELLS)).ok_or_else(|| other(format!("there is no spell {id}")))?;
    let row = record.rows_mut(SPELLS).swap_remove(at);
    *record.rows_mut(SPELLS) = vec![row];
    Ok((record, Corrections::read(conn, world, id)?))
}

/// One spell.
pub fn load(conn: &mut Conn, world: &str, client: &Client, id: u32) -> Result<SpellRecord, HistoryError> {
    let (mut record, corrections) = served(conn, world, id)?;
    let stored = record.rows(SPELLS)[0].clone();
    corrections.apply(&mut record.rows_mut(SPELLS)[0]);
    let in_client = client.file(&SPELL).map_err(other)?.find(id).is_some();
    let users = users::read(conn, world, client, id)?;
    Ok(SpellRecord { id, record, stored, corrections, in_client, users })
}

/// The next free spell id: past the server's and the client's.
pub fn next_id(conn: &mut Conn, world: &str, client: &Client) -> Result<u32, HistoryError> {
    free_id(conn, world, &client.file(&SPELL).map_err(other)?)
}

fn free_id(conn: &mut Conn, world: &str, file: &DbcFile) -> Result<u32, HistoryError> {
    let id = sql::next_id(conn, world, SPELLS, "entry")?.max(file.next_id());
    if id > LAST_ID {
        return Err(other(format!("there is no free spell id left (the last is {LAST_ID})")));
    }
    Ok(id)
}

/// Put a server column's value in the client's row: the field of the same name, as a value
/// of that field's own kind (a whole number's low 32 bits, as the table holds them).
fn carry(client: &mut Row, column: &str, value: &Value) {
    let whole = |value: &Value| match value {
        Value::Int(x) => *x as u64,
        Value::UInt(x) => *x,
        Value::Float(x) => *x as i64 as u64,
        Value::Double(x) => *x as i64 as u64,
        _ => 0,
    };
    if column == FAMILY_FLAGS {
        if let Some(high) = get_mut(client, FAMILY_FLAGS_HIGH) {
            *high = Value::UInt(whole(value) >> 32);
        }
    }
    let Some(cell) = get_mut(client, column) else { return };
    *cell = match (&*cell, value) {
        (Value::Bytes(_), Value::Bytes(text)) => Value::Bytes(text.clone()),
        (Value::Bytes(_), _) => Value::Bytes(Vec::new()),
        (Value::Float(_), Value::Float(x)) => Value::Float(*x),
        (Value::Float(_), Value::Double(x)) => Value::Float(*x as f32),
        (Value::Float(_), value) => Value::Float(whole(value) as i64 as f32),
        (Value::Int(_), value) => Value::Int(i64::from(whole(value) as i32)),
        (_, value) => Value::UInt(u64::from(whole(value) as u32)),
    };
}

/// The items that save a spell as edited (`after`: its row as the editor has it): the
/// columns that were changed, in the server's row, in the correction holding each, and in
/// the client's row.
pub fn save_items(conn: &mut Conn, h: &mut History, client: &Client, before: &SpellRecord, after: &Record) -> Result<Vec<Item>, HistoryError> {
    let (Some(shown), Some(edited)) = (before.record.rows(SPELLS).first(), after.rows(SPELLS).first()) else { return Ok(Vec::new()) };
    let changed: Vec<(String, Value)> = edited.iter().filter(|(column, value)| get(shown, column).is_some_and(|was| !same_cell(was, value))).cloned().collect();
    if changed.is_empty() {
        return Ok(Vec::new());
    }
    let mut stored = before.stored.clone();
    for (column, value) in &changed {
        if let Some(cell) = get_mut(&mut stored, column) {
            *cell = value.clone();
        }
    }
    let key = h.key_columns(conn, SPELLS)?;
    let mut items = record::diff(SPELLS, &key, std::slice::from_ref(&before.stored), std::slice::from_ref(&stored));
    items.extend(before.corrections.follow(h, conn, &changed)?);
    if let Some(theirs) = client.file(&SPELL).map_err(other)?.find(before.id) {
        let mut edited = theirs.clone();
        for (column, value) in &changed {
            carry(&mut edited, column, value);
        }
        if !same_row(&theirs, &edited) {
            items.push(Item { table: table_name(&SPELL), before: Some(theirs), after: Some(edited) });
        }
    }
    Ok(items)
}

/// What the ✚ New spell wizard asks for.
#[derive(Clone, Debug)]
pub struct NewSpell {
    pub name: String,
    /// The spell it starts as a copy of (0: none, a spell that does nothing yet).
    pub like: u32,
}

/// A new spell as one change's items: its server row and its client row. Returns its id.
pub fn new_spell(conn: &mut Conn, world: &str, client: &Client, new: &NewSpell) -> Result<(u32, Vec<Item>), HistoryError> {
    let file = client.file(&SPELL).map_err(other)?;
    let id = free_id(conn, world, &file)?;
    // The server's row: the copied spell as the server ends up using it, so the copy does
    // the same with no corrections of its own.
    let mut row = match new.like {
        0 => sql::default_row(conn, world, SPELLS)?,
        like => {
            let (mut record, corrections) = served(conn, world, like)?;
            let mut row = record.rows_mut(SPELLS).remove(0);
            corrections.apply(&mut row);
            row
        }
    };
    set_int(&mut row, "entry", i64::from(id));
    set_int(&mut row, "build", record::BUILD);
    set_text(&mut row, "name", new.name.trim());
    Ok((id, vec![Item { table: SPELLS.into(), before: None, after: Some(row.clone()) }, Item { table: table_name(&SPELL), before: None, after: Some(client_row(&file, id, new.like, &row)) }]))
}

/// A new spell's client row: the copied spell's (its other languages' texts and what the
/// server doesn't keep come along; a spell copying none takes the first spell's language
/// marks), with every value the server's row has, and its name in the first language alone.
fn client_row(file: &DbcFile, id: u32, like: u32, server: &Row) -> Row {
    let mut row = file.find(like).unwrap_or_else(|| {
        let mut blank = file.blank(id);
        if let Some(first) = file.rows().next() {
            for text in TEXTS {
                let marks = format!("{text}Flags");
                if let (Some(cell), Some(value)) = (get_mut(&mut blank, &marks), get(&first, &marks)) {
                    *cell = value.clone();
                }
            }
        }
        blank
    });
    for (column, value) in server {
        carry(&mut row, column, value);
    }
    set_int(&mut row, "ID", i64::from(id));
    for language in OTHER_LANGUAGES {
        set_text(&mut row, &format!("name{language}"), "");
    }
    row
}

/// The spells' names follow the game's table: when it changes (a spell editor save, an undo,
/// the changes folder read again), they are read again from the client, forge's patch
/// included.
pub fn follow_table(db: Res<crate::db::Db>, folder: Option<Res<ChangesFolder>>, mut catalogs: ResMut<Catalogs>, mut seen: Local<u64>) {
    let Some(folder) = folder else { return };
    if *seen == db.spells_gen {
        return;
    }
    *seen = db.spells_gen;
    match folder.client().chain() {
        Ok(mut chain) => catalogs.read_spells(&mut chain),
        Err(e) => warn!("forge: reading the spell table: {e:#}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::client::dbc_table::{Kind, Schema};

    const TEST: Schema = Schema {
        file: "Spell.dbc",
        fields: &[
            ("ID", Kind::UInt),
            ("school", Kind::UInt),
            ("equippedItemClass", Kind::Int),
            ("speed", Kind::Float),
            ("name", Kind::Str),
            ("name1", Kind::Str),
            ("nameFlags", Kind::UInt),
            (FAMILY_FLAGS, Kind::UInt),
            (FAMILY_FLAGS_HIGH, Kind::UInt),
        ],
    };

    fn server() -> Row {
        vec![
            ("entry".into(), Value::Int(133)),
            ("build".into(), Value::Int(4222)),
            ("school".into(), Value::Int(2)),
            ("equippedItemClass".into(), Value::Int(-1)),
            ("speed".into(), Value::Float(24.0)),
            ("name".into(), Value::Bytes(b"Fireball".to_vec())),
            (FAMILY_FLAGS.into(), Value::UInt(0x0000_0002_0000_0001)),
            ("script_name".into(), Value::Bytes(b"spell_fireball".to_vec())),
        ]
    }

    #[test]
    fn a_server_value_goes_into_the_clients_field_of_the_same_name() {
        let mut row = DbcFile::empty(&TEST).blank(133);
        for (column, value) in &server() {
            carry(&mut row, column, value);
        }
        assert_eq!(get(&row, "ID"), Some(&Value::UInt(133)), "the id has another name: left alone");
        assert_eq!(get(&row, "school"), Some(&Value::UInt(2)));
        assert_eq!(get(&row, "equippedItemClass"), Some(&Value::Int(-1)));
        assert_eq!(get(&row, "speed"), Some(&Value::Float(24.0)));
        assert_eq!(get(&row, "name"), Some(&Value::Bytes(b"Fireball".to_vec())));
        assert_eq!((get(&row, FAMILY_FLAGS), get(&row, FAMILY_FLAGS_HIGH)), (Some(&Value::UInt(1)), Some(&Value::UInt(2))), "the mask's two halves");
        assert_eq!(row.len(), TEST.fields.len(), "what only the server keeps stays there");
    }

    /// The client's spell table reads with its schema, a row at a time (`FORGE_TEST_DATA`).
    #[test]
    fn the_real_spell_table_reads_a_row() {
        let Some(mut chain) = crate::client::dbc::tests::chain() else { return };
        let started = std::time::Instant::now();
        let file = crate::client::tables::file(&mut chain, &SPELL).unwrap();
        let fireball = file.find(133).expect("Fireball");
        println!("one spell of {} read in {:?}", file.len(), started.elapsed());
        assert_eq!(get(&fireball, "name"), Some(&Value::Bytes(b"Fireball".to_vec())));
        assert_eq!(get(&fireball, "nameSubtext"), Some(&Value::Bytes(b"Rank 1".to_vec())));
        assert_eq!((get(&fireball, "effect1"), get(&fireball, "school")), (Some(&Value::UInt(2)), Some(&Value::UInt(2))), "school damage, fire");
        assert_eq!(get(&fireball, "effectBasePoints1"), Some(&Value::Int(13)), "14 to 22");
        assert_eq!(get(&fireball, "speed"), Some(&Value::Float(24.0)));
    }

    /// Read only, against the real world database and client:
    /// `FORGE_REAL_DB=<user>:<password>@<host>:<port>/<world> FORGE_TEST_DATA=<client>/Data
    /// cargo test real_spells -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn real_spells_read_with_their_corrections_and_users() {
        let Some((mut conn, world)) = crate::testing::real_db() else { return };
        let Ok(data) = std::env::var("FORGE_TEST_DATA") else { return };
        let client = Client::new(std::path::Path::new(&data), None);
        let all = list(&mut conn, &world).unwrap();
        assert!(all.len() > 20_000, "{} spells", all.len());
        let started = std::time::Instant::now();
        let fireball = load(&mut conn, &world, &client, 133).unwrap();
        println!("a spell read in {:?}: {} users", started.elapsed(), fireball.users.len());
        let row = &fireball.record.rows(SPELLS)[0];
        assert_eq!(get(row, "name"), Some(&Value::Bytes(b"Fireball".to_vec())));
        assert!(fireball.in_client);
        // Some spell the server corrects reads with the correction in it.
        let corrected: Vec<u32> = conn.query(format!("SELECT `Id` FROM {}.`spell_mod` WHERE `Id` IN (SELECT `entry` FROM {}.{}) LIMIT 40", q(&world), q(&world), q(SPELLS))).unwrap();
        let held = corrected.iter().map(|id| load(&mut conn, &world, &client, *id).unwrap()).filter(|spell| !spell.corrected().is_empty()).count();
        println!("{held} of {} spells with a spell_mod row have a correction in force", corrected.len());
        assert!(held > 0);
        assert!(next_id(&mut conn, &world, &client).unwrap() > 33_000);
    }

    #[test]
    fn a_new_spells_client_row_copies_the_other_and_takes_the_servers_values() {
        let mut file = DbcFile::empty(&TEST);
        let mut model = file.blank(133);
        set_text(&mut model, "name", "Fireball");
        set_text(&mut model, "name1", "Feuerball");
        set_int(&mut model, "nameFlags", 0x3F);
        file.put(&model);
        let mut row = server();
        set_text(&mut row, "name", "Frostfire");
        let copy = client_row(&file, 40000, 133, &row);
        assert_eq!(get(&copy, "ID"), Some(&Value::UInt(40000)));
        assert_eq!(get(&copy, "name"), Some(&Value::Bytes(b"Frostfire".to_vec())));
        assert_eq!(get(&copy, "name1"), Some(&Value::Bytes(Vec::new())), "the other languages' names would be the old spell's");
        assert_eq!(get(&copy, "school"), Some(&Value::UInt(2)));
        let alone = client_row(&file, 40001, 0, &row);
        assert_eq!(get(&alone, "nameFlags"), Some(&Value::UInt(0x3F)), "the first spell's language marks");
    }
}
