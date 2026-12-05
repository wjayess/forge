//! The client tables forge changes (the display editor's, and `Lock.dbc` from the lock boxes),
//! and how a change reaches the sandbox.
//!
//! A creature display lives in `CreatureDisplayInfo.dbc` (and, for a humanoid, a row of
//! `CreatureDisplayInfoExtra.dbc`). Both sides read them: the client (and benilla) only from its
//! archives, VMaNGOS from `<DataDir>/<build>/dbc/` (`CreatureDisplayInfo` for the model's scale
//! and the extra row's race and gender). So a save writes, as one history entry:
//! - the server's copy, `server/data/<build>/dbc/<file>` in the sandbox (when the server's data
//!   folder is known);
//! - the client's: forge's patch archive `client/Data/patch-F.MPQ`, rebuilt with every table it
//!   already held plus the changed ones (later in the chain than Blizzard's patches, so it wins).
//!
//! The sandbox's truth for a table is its client chain, patch included ([`read`]). Undo puts the
//! files back from the store like any other file change; Publish copies them to the real folders.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result};

use crate::dbc_table::{DbcTable, Kind, Schema};
use crate::history::Item;
use crate::sandbox::SandboxSetup;
use crate::store::{self, Store};

use Kind::{Float, Int, Str, UInt};

/// `CreatureDisplayInfo.dbc`, 12 fields in 5875 (benilla's `creature_display_info_schema`).
pub const DISPLAY_INFO: Schema = Schema {
    file: "CreatureDisplayInfo.dbc",
    fields: &[
        ("ID", UInt),
        ("ModelID", UInt),
        ("SoundID", UInt),
        ("ExtendedDisplayInfoID", UInt),
        ("CreatureModelScale", Float),
        ("CreatureModelAlpha", UInt),
        ("TextureVariation0", Str),
        ("TextureVariation1", Str),
        ("TextureVariation2", Str),
        ("SizeClass", Int),
        ("BloodLevel", UInt),
        ("NPCSoundID", UInt),
    ],
};

/// `CreatureDisplayInfoExtra.dbc`, 19 fields (a humanoid's race, look, worn items, bake).
pub const DISPLAY_EXTRA: Schema = Schema {
    file: "CreatureDisplayInfoExtra.dbc",
    fields: &[
        ("ID", UInt),
        ("Race", UInt),
        ("Sex", UInt),
        ("SkinColor", UInt),
        ("FaceType", UInt),
        ("HairStyle", UInt),
        ("HairColor", UInt),
        ("FacialHair", UInt),
        ("Equipment0", UInt),
        ("Equipment1", UInt),
        ("Equipment2", UInt),
        ("Equipment3", UInt),
        ("Equipment4", UInt),
        ("Equipment5", UInt),
        ("Equipment6", UInt),
        ("Equipment7", UInt),
        ("Equipment8", UInt),
        ("Equipment9", UInt),
        ("BakeName", Str),
    ],
};

/// `CreatureModelData.dbc` (read only): the model files displays point at.
pub const MODEL_DATA: Schema = Schema {
    file: "CreatureModelData.dbc",
    fields: &[
        ("ID", UInt),
        ("Flags", UInt),
        ("ModelName", Str),
        ("SizeClass", UInt),
        ("ModelScale", Float),
        ("BloodID", UInt),
        ("FootprintTextureID", UInt),
        ("FootprintTextureLength", Float),
        ("FootprintTextureWidth", Float),
        ("FootprintParticleScale", Float),
        ("FoleyMaterialID", UInt),
        ("FootstepShakeSize", UInt),
        ("DeathThudShakeSize", UInt),
        ("SoundID", UInt),
        ("CollisionWidth", Float),
        ("CollisionHeight", Float),
    ],
};

/// `NPCSounds.dbc` (read only): an NPC's greeting, farewell and annoyed voice (SoundEntries ids).
pub const NPC_SOUNDS: Schema = Schema {
    file: "NPCSounds.dbc",
    fields: &[
        ("ID", UInt),
        ("Hello", UInt),
        ("Goodbye", UInt),
        ("Pissed", UInt),
        ("Ack", UInt),
    ],
};

/// `SoundEntries.dbc` (read only): a sound kit's files.
pub const SOUND_ENTRIES: Schema = Schema {
    file: "SoundEntries.dbc",
    fields: &[
        ("ID", UInt),
        ("SoundType", UInt),
        ("Name", Str),
        ("File0", Str),
        ("File1", Str),
        ("File2", Str),
        ("File3", Str),
        ("File4", Str),
        ("File5", Str),
        ("File6", Str),
        ("File7", Str),
        ("File8", Str),
        ("File9", Str),
        ("Freq0", UInt),
        ("Freq1", UInt),
        ("Freq2", UInt),
        ("Freq3", UInt),
        ("Freq4", UInt),
        ("Freq5", UInt),
        ("Freq6", UInt),
        ("Freq7", UInt),
        ("Freq8", UInt),
        ("Freq9", UInt),
        ("DirectoryBase", Str),
        ("Volume", Float),
        ("Flags", UInt),
        ("MinDistance", Float),
        ("DistanceCutoff", Float),
        ("EAXDef", UInt),
    ],
};

/// `Lock.dbc`, 33 fields: 8 ways to open a lock, each `Type` (1 = a key item, 2 = a
/// `LockType` such as Lockpicking or Herbalism), `Index` (the item or the lock type), `Skill`
/// (the skill value a lock type needs) and `Action` (kept as read). Both sides read it.
pub const LOCK: Schema = Schema {
    file: "Lock.dbc",
    fields: &[
        ("ID", UInt),
        ("Type0", UInt),
        ("Type1", UInt),
        ("Type2", UInt),
        ("Type3", UInt),
        ("Type4", UInt),
        ("Type5", UInt),
        ("Type6", UInt),
        ("Type7", UInt),
        ("Index0", UInt),
        ("Index1", UInt),
        ("Index2", UInt),
        ("Index3", UInt),
        ("Index4", UInt),
        ("Index5", UInt),
        ("Index6", UInt),
        ("Index7", UInt),
        ("Skill0", UInt),
        ("Skill1", UInt),
        ("Skill2", UInt),
        ("Skill3", UInt),
        ("Skill4", UInt),
        ("Skill5", UInt),
        ("Skill6", UInt),
        ("Skill7", UInt),
        ("Action0", UInt),
        ("Action1", UInt),
        ("Action2", UInt),
        ("Action3", UInt),
        ("Action4", UInt),
        ("Action5", UInt),
        ("Action6", UInt),
        ("Action7", UInt),
    ],
};

/// The tables forge writes (the rest are only read).
pub const EDITABLE: [&Schema; 3] = [&DISPLAY_INFO, &DISPLAY_EXTRA, &LOCK];

/// The patch archive's path in the sandbox (history item paths are relative to its root).
pub fn patch_rel() -> String {
    format!("client/Data/{}", crate::mpq_write::PATCH_NAME)
}

/// The server's dbc folder under the sandbox (`server/data/<build>/dbc`), when the server's
/// data folder is known and has one: `5875` (1.12.1) first, else the first build folder.
pub fn server_dbc_rel(setup: &SandboxSetup) -> Option<String> {
    setup.server_data.as_ref()?;
    let base = setup.server_mirror();
    let has = |b: &str| base.join(b).join("dbc").is_dir();
    if has("5875") {
        return Some("server/data/5875/dbc".into());
    }
    let mut builds: Vec<String> = std::fs::read_dir(&base)
        .ok()?
        .flatten()
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|n| n.chars().all(|c| c.is_ascii_digit()) && has(n))
        .collect();
    builds.sort();
    builds.first().map(|b| format!("server/data/{b}/dbc"))
}

/// A sandbox-relative path as a file path.
pub fn rel_path(root: &Path, rel: &str) -> PathBuf {
    rel.split('/').fold(root.to_path_buf(), |p, part| p.join(part))
}

/// The client chain the sandbox sees: its mirror with forge's patch, else the real client.
pub fn chain(setup: &SandboxSetup) -> Result<benilla_formats::Chain> {
    let dir = if crate::sandbox::folder_ready(setup) {
        setup.client_mirror()
    } else {
        setup.client_data.clone()
    };
    benilla_formats::Chain::open(&dir).with_context(|| format!("opening {}", dir.display()))
}

/// A table as the sandbox has it.
pub fn read(chain: &mut benilla_formats::Chain, schema: &Schema) -> Result<DbcTable> {
    let bytes = chain
        .read_file(&schema.archive_path())
        .with_context(|| format!("reading {}", schema.file))?;
    DbcTable::parse(schema, &bytes)
}

/// The history items that put these tables in the sandbox: each one's server copy, and the patch
/// archive rebuilt with them (and whatever it already held). The bytes go in the store first.
pub fn file_items(
    setup: &SandboxSetup,
    store: &Store,
    changed: &[(&Schema, &DbcTable)],
) -> Result<Vec<Item>> {
    let mut items = Vec::new();
    if changed.is_empty() {
        return Ok(items);
    }
    let root = &setup.root;
    let server = server_dbc_rel(setup);
    let mut files: Vec<(String, Vec<u8>)> = Vec::new();
    // What the patch holds now, kept (a table changed before stays changed).
    let patch = rel_path(root, &patch_rel());
    if patch.is_file() {
        let mut old = benilla_formats::Chain::open(&patch)
            .with_context(|| format!("reading {}", patch.display()))?;
        if let Ok(list) = old.read_file("(listfile)") {
            for name in String::from_utf8_lossy(&list).lines() {
                let name = name.trim();
                if name.is_empty() {
                    continue;
                }
                if let Ok(bytes) = old.read_file(name) {
                    files.push((name.to_string(), bytes));
                }
            }
        }
    }
    for (schema, table) in changed {
        let bytes = table.to_bytes();
        let name = schema.archive_path();
        files.retain(|(n, _)| !n.eq_ignore_ascii_case(&name));
        files.push((name, bytes.clone()));
        if let Some(dir) = &server {
            let rel = format!("{dir}/{}", schema.file);
            let path = rel_path(root, &rel);
            let before = store.put_file(&path)?;
            let after = store.put(&bytes)?;
            if before.as_deref() != Some(after.as_str()) {
                items.push(Item::File {
                    path: rel,
                    before,
                    after: Some(after),
                });
            }
        }
    }
    let archive = crate::mpq_write::archive(&files);
    let before = store.put_file(&patch)?;
    let after = store.put(&archive)?;
    if before.as_deref() != Some(after.as_str()) {
        items.push(Item::File {
            path: patch_rel(),
            before,
            after: Some(after),
        });
    }
    Ok(items)
}

/// Whether a history file path is one of the client tables (so the world's displays follow).
pub fn is_display_file(path: &str) -> bool {
    path == patch_rel()
        || EDITABLE
            .iter()
            .any(|s| path.starts_with("server/data/") && path.ends_with(&format!("/{}", s.file)))
}

/// Whether the sandbox's client has forge's patch (the world view then reads its displays).
pub fn has_patch(setup: &SandboxSetup) -> bool {
    rel_path(&setup.root, &patch_rel()).is_file()
}

/// Read a sandbox file's hash (for tests and checks).
#[allow(dead_code)]
pub fn hash_of(setup: &SandboxSetup, rel: &str) -> Option<String> {
    store::hash_file(&rel_path(&setup.root, rel)).ok().flatten()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn display_files_are_known() {
        assert!(is_display_file("client/Data/patch-F.MPQ"));
        assert!(is_display_file("server/data/5875/dbc/CreatureDisplayInfo.dbc"));
        assert!(is_display_file("server/data/5875/dbc/CreatureDisplayInfoExtra.dbc"));
        assert!(!is_display_file("server/data/5875/dbc/Spell.dbc"));
        assert!(!is_display_file("creature/1-hogger.sql"));
    }

    /// A change becomes a server copy and a patch holding it; a second change keeps the first.
    #[test]
    fn a_change_writes_the_server_copy_and_the_patch() {
        let root = crate::store::tests::temp_dir("display-dbc");
        let real_server = root.join("real-server");
        std::fs::create_dir_all(real_server.join("5875").join("dbc")).unwrap();
        let setup = SandboxSetup {
            root: root.join("sandbox"),
            client_data: root.join("real-client"),
            server_data: Some(real_server),
            world_db: "forge_world".into(),
            meta_db: "forge_meta".into(),
            mangosd: root.join("mangosd"),
            server_conf: root.join("mangosd.conf"),
            characters_source: "characters".into(),
            logs_source: "logs".into(),
            characters_db: "forge_characters".into(),
            logs_db: "forge_logs".into(),
            test_realm: "Forge Test".into(),
            sql_folder: root.join("custom-sql"),
        };
        std::fs::create_dir_all(setup.server_mirror().join("5875").join("dbc")).unwrap();
        std::fs::create_dir_all(setup.client_mirror()).unwrap();
        assert_eq!(server_dbc_rel(&setup).as_deref(), Some("server/data/5875/dbc"));
        let store = Store::new(root.join("store"));
        let mut info = DbcTable {
            columns: DISPLAY_INFO
                .fields
                .iter()
                .map(|(n, k)| (n.to_string(), *k))
                .collect(),
            rows: Vec::new(),
            strings: Vec::new(),
        };
        info.put(info.blank(1));
        let items = file_items(&setup, &store, &[(&DISPLAY_INFO, &info)]).unwrap();
        assert_eq!(items.len(), 2, "{items:?}");
        // Apply them as the history would.
        for it in &items {
            if let Item::File { path, after, .. } = it {
                let bytes = store.get(after.as_ref().unwrap()).unwrap();
                store::replace_file(&rel_path(&setup.root, path), &bytes).unwrap();
            }
        }
        let mut extra = DbcTable {
            columns: DISPLAY_EXTRA
                .fields
                .iter()
                .map(|(n, k)| (n.to_string(), *k))
                .collect(),
            rows: Vec::new(),
            strings: Vec::new(),
        };
        extra.put(extra.blank(7));
        let items = file_items(&setup, &store, &[(&DISPLAY_EXTRA, &extra)]).unwrap();
        let patch = items
            .iter()
            .find_map(|it| match it {
                Item::File { path, after, .. } if *path == patch_rel() => after.clone(),
                _ => None,
            })
            .unwrap();
        let file = root.join("patch-check.MPQ");
        std::fs::write(&file, store.get(&patch).unwrap()).unwrap();
        let mut chain = benilla_formats::Chain::open(&file).unwrap();
        assert_eq!(read(&mut chain, &DISPLAY_INFO).unwrap().rows, info.rows, "the first change is kept");
        assert_eq!(read(&mut chain, &DISPLAY_EXTRA).unwrap().rows, extra.rows);
        std::fs::remove_dir_all(&root).ok();
    }
}
