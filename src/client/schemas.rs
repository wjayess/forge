//! The client tables forge reads and writes, field by field: the creature display tables (the
//! display editor's), `Lock.dbc` (the lock boxes'), `Faction.dbc` and `FactionTemplate.dbc`
//! (the faction editor's), and the ones it only reads (models, sounds).
//!
//! To forge a client table it edits is rows like any other, named `dbc:<Name>` and keyed by
//! the first field ([`table_name`], [`schema_of`]); [`crate::client::tables`] reads them and
//! puts a change in the game.

use crate::client::dbc_table::{Kind, Schema};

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

/// `Faction.dbc`, 37 fields in 5875 (VMaNGOS `FactionEntry`, benilla's `faction_schema`): a
/// faction's reputation slot (`ReputationIndex`, -1 = none), who starts with what standing (4
/// race/class masks with a base value and flags each), its parent (`Team`), and its name and
/// description in the 8 client languages. Both sides read it.
pub const FACTION: Schema = Schema {
    file: "Faction.dbc",
    fields: &[
        ("ID", UInt),
        ("ReputationIndex", Int),
        ("RaceMask0", UInt),
        ("RaceMask1", UInt),
        ("RaceMask2", UInt),
        ("RaceMask3", UInt),
        ("ClassMask0", UInt),
        ("ClassMask1", UInt),
        ("ClassMask2", UInt),
        ("ClassMask3", UInt),
        ("Base0", Int),
        ("Base1", Int),
        ("Base2", Int),
        ("Base3", Int),
        ("RepFlags0", UInt),
        ("RepFlags1", UInt),
        ("RepFlags2", UInt),
        ("RepFlags3", UInt),
        ("Team", UInt),
        ("Name0", Str),
        ("Name1", Str),
        ("Name2", Str),
        ("Name3", Str),
        ("Name4", Str),
        ("Name5", Str),
        ("Name6", Str),
        ("Name7", Str),
        ("NameFlags", UInt),
        ("Desc0", Str),
        ("Desc1", Str),
        ("Desc2", Str),
        ("Desc3", Str),
        ("Desc4", Str),
        ("Desc5", Str),
        ("Desc6", Str),
        ("Desc7", Str),
        ("DescFlags", UInt),
    ],
};

/// `FactionTemplate.dbc`, 14 fields (VMaNGOS `FactionTemplateEntry`): how a creature or object
/// of a faction reacts, by groups (1 player, 2 Alliance, 4 Horde, 8 monster) and by up to 4
/// enemy and 4 friend factions. Both sides read it.
pub const FACTION_TEMPLATE: Schema = Schema {
    file: "FactionTemplate.dbc",
    fields: &[
        ("ID", UInt),
        ("Faction", UInt),
        ("Flags", UInt),
        ("FactionGroup", UInt),
        ("FriendGroup", UInt),
        ("EnemyGroup", UInt),
        ("Enemy0", UInt),
        ("Enemy1", UInt),
        ("Enemy2", UInt),
        ("Enemy3", UInt),
        ("Friend0", UInt),
        ("Friend1", UInt),
        ("Friend2", UInt),
        ("Friend3", UInt),
    ],
};

/// The tables forge writes (the rest are only read).
pub const EDITABLE: [&Schema; 5] = [&DISPLAY_INFO, &DISPLAY_EXTRA, &LOCK, &FACTION, &FACTION_TEMPLATE];

/// A client table's name in a record and in the changes folder (`dbc:Lock`).
pub fn table_name(schema: &Schema) -> String {
    format!("dbc:{}", schema.file.trim_end_matches(".dbc"))
}

/// The table forge edits under this name, if it is one.
pub fn schema_of(table: &str) -> Option<&'static Schema> {
    let name = table.strip_prefix("dbc:")?;
    EDITABLE.into_iter().find(|s| s.file.trim_end_matches(".dbc") == name)
}

/// Whether a table name is one of the creature display tables (so the world's displays follow
/// a change to it).
pub fn is_display_table(table: &str) -> bool {
    schema_of(table).is_some_and(|s| s.file == DISPLAY_INFO.file || s.file == DISPLAY_EXTRA.file)
}


/// Whether a table name is one of the faction tables (so the world's names and colours
/// follow a change to it).
pub fn is_faction_table(table: &str) -> bool {
    schema_of(table).is_some_and(|s| s.file == FACTION.file || s.file == FACTION_TEMPLATE.file)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn client_tables_have_names() {
        assert_eq!(table_name(&DISPLAY_INFO), "dbc:CreatureDisplayInfo");
        assert_eq!(schema_of("dbc:Lock").unwrap().file, LOCK.file);
        assert!(schema_of("dbc:Spell").is_none() && schema_of("creature").is_none());
        assert!(is_display_table("dbc:CreatureDisplayInfoExtra"));
        assert!(!is_display_table("dbc:Lock") && !is_display_table("creature_template"));
        assert!(is_faction_table("dbc:FactionTemplate") && !is_faction_table("dbc:Lock") && !is_faction_table("faction"));
    }
}
