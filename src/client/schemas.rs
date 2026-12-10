//! The client tables forge reads and writes, field by field: the creature display tables (the
//! display editor's), `Lock.dbc` (the lock boxes'), `Faction.dbc` and `FactionTemplate.dbc`
//! (the faction editor's), `ItemSet.dbc`, `ItemRandomProperties.dbc`, `SpellItemEnchantment.dbc`
//! and `Spell.dbc` (each its own editor's), and the ones it only reads (models, sounds).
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

/// `ItemSet.dbc`, 45 fields in 5875 (VMaNGOS `ItemSetEntry`): a set's name in the 8 client
/// languages, up to 17 pieces (`Item`: the client lists them in the tooltip; the server
/// counts pieces by each item's own `set_id` instead), up to 8 bonuses (`Spell` k is on while
/// `Threshold` k pieces are worn) and the skill a wearer needs for them. Both sides read it.
/// The pieces and bonuses are numbered from 1 (`Item1` … `Item17`), as the server's own slot
/// columns are, so the editors' slot boxes take them as they are.
pub const ITEM_SET: Schema = Schema {
    file: "ItemSet.dbc",
    fields: &[
        ("ID", UInt),
        ("Name0", Str),
        ("Name1", Str),
        ("Name2", Str),
        ("Name3", Str),
        ("Name4", Str),
        ("Name5", Str),
        ("Name6", Str),
        ("Name7", Str),
        ("NameFlags", UInt),
        ("Item1", UInt),
        ("Item2", UInt),
        ("Item3", UInt),
        ("Item4", UInt),
        ("Item5", UInt),
        ("Item6", UInt),
        ("Item7", UInt),
        ("Item8", UInt),
        ("Item9", UInt),
        ("Item10", UInt),
        ("Item11", UInt),
        ("Item12", UInt),
        ("Item13", UInt),
        ("Item14", UInt),
        ("Item15", UInt),
        ("Item16", UInt),
        ("Item17", UInt),
        ("Spell1", UInt),
        ("Spell2", UInt),
        ("Spell3", UInt),
        ("Spell4", UInt),
        ("Spell5", UInt),
        ("Spell6", UInt),
        ("Spell7", UInt),
        ("Spell8", UInt),
        ("Threshold1", UInt),
        ("Threshold2", UInt),
        ("Threshold3", UInt),
        ("Threshold4", UInt),
        ("Threshold5", UInt),
        ("Threshold6", UInt),
        ("Threshold7", UInt),
        ("Threshold8", UInt),
        ("RequiredSkill", UInt),
        ("RequiredSkillRank", UInt),
    ],
};

/// The tables forge writes (the rest are only read).
/// `ItemRandomProperties.dbc`, 16 fields in 5875 (VMaNGOS `ItemRandomPropertiesEntry`): a
/// random suffix ("of the Owl"). Its name for whoever edits the table (`InternalName`; no
/// program reads it, and 88 of Blizzard's rows have another one or none), the enchantments
/// an item rolling it gets (`Enchantment` 1–5,
/// `SpellItemEnchantment.dbc` ids: the client shows all five, the server applies the first
/// three, and no row of Blizzard's uses the last two) and its name in the 8 client
/// languages, which the item's name ends with. Both sides read it.
pub const ITEM_RANDOM_PROPERTIES: Schema = Schema {
    file: "ItemRandomProperties.dbc",
    fields: &[
        ("ID", UInt),
        ("InternalName", Str),
        ("Enchantment1", UInt),
        ("Enchantment2", UInt),
        ("Enchantment3", UInt),
        ("Enchantment4", UInt),
        ("Enchantment5", UInt),
        ("Name0", Str),
        ("Name1", Str),
        ("Name2", Str),
        ("Name3", Str),
        ("Name4", Str),
        ("Name5", Str),
        ("Name6", Str),
        ("Name7", Str),
        ("NameFlags", UInt),
    ],
};

/// `SpellItemEnchantment.dbc`, 24 fields in 5875 (VMaNGOS `SpellItemEnchantmentEntry`): an
/// enchantment ("+3 Intellect"), what a random suffix or an enchanting spell puts on an item.
/// Up to three effects, each a kind (`Effect`: 1 a spell on a hit, 2 weapon damage, 3 a spell
/// while worn, 4 armor or a resistance, 5 a stat, 6 damage by weapon speed for shamans), an
/// amount (`Amount`; `AmountMax` is the same number in all but 5 of Blizzard's rows and the
/// server never reads it) and what the kind acts on (`Arg`: the spell, the school, the stat).
/// Its tooltip line in the 8 client languages, the glow it gives a weapon (`ItemVisual`, an
/// `ItemVisuals.dbc` id) and its flags. The client reads the name, the glow and the flags;
/// `Spell.dbc`, 173 fields in 5875. The server keeps the same spells in its own table
/// (`spell_template`), so each field has the name of the server's column holding the same
/// value (`ID` is its `entry`): [`crate::records::spells`] copies a changed column across by
/// name. A text is followed by the other seven languages' (`name1` … `name7`), and
/// `spellFamilyFlags` is the low half of the server's, `spellFamilyFlags2` the high.
pub const SPELL: Schema = Schema {
    file: "Spell.dbc",
    fields: &[
         ("ID", UInt), ("school", UInt), ("category", UInt), ("castUI", UInt), ("dispel", UInt),
         ("mechanic", UInt), ("attributes", UInt), ("attributesEx", UInt), ("attributesEx2", UInt),
         ("attributesEx3", UInt), ("attributesEx4", UInt), ("stances", UInt), ("stancesNot", UInt),
         ("targets", UInt), ("targetCreatureType", UInt), ("requiresSpellFocus", UInt),
         ("casterAuraState", UInt), ("targetAuraState", UInt), ("castingTimeIndex", UInt),
         ("recoveryTime", UInt), ("categoryRecoveryTime", UInt), ("interruptFlags", UInt),
         ("auraInterruptFlags", UInt), ("channelInterruptFlags", UInt), ("procFlags", UInt),
         ("procChance", UInt), ("procCharges", UInt), ("maxLevel", UInt), ("baseLevel", UInt),
         ("spellLevel", UInt), ("durationIndex", UInt), ("powerType", UInt), ("manaCost", UInt),
         ("manCostPerLevel", UInt), ("manaPerSecond", UInt), ("manaPerSecondPerLevel", UInt),
         ("rangeIndex", UInt), ("speed", Float), ("modelNextSpell", UInt), ("stackAmount", UInt),
         ("totem1", UInt), ("totem2", UInt), ("reagent1", Int), ("reagent2", Int), ("reagent3", Int),
         ("reagent4", Int), ("reagent5", Int), ("reagent6", Int), ("reagent7", Int),
         ("reagent8", Int), ("reagentCount1", UInt), ("reagentCount2", UInt),
         ("reagentCount3", UInt), ("reagentCount4", UInt), ("reagentCount5", UInt),
         ("reagentCount6", UInt), ("reagentCount7", UInt), ("reagentCount8", UInt),
         ("equippedItemClass", Int), ("equippedItemSubClassMask", Int),
         ("equippedItemInventoryTypeMask", Int), ("effect1", UInt), ("effect2", UInt),
         ("effect3", UInt), ("effectDieSides1", Int), ("effectDieSides2", Int),
         ("effectDieSides3", Int), ("effectBaseDice1", UInt), ("effectBaseDice2", UInt),
         ("effectBaseDice3", UInt), ("effectDicePerLevel1", Float), ("effectDicePerLevel2", Float),
         ("effectDicePerLevel3", Float), ("effectRealPointsPerLevel1", Float),
         ("effectRealPointsPerLevel2", Float), ("effectRealPointsPerLevel3", Float),
         ("effectBasePoints1", Int), ("effectBasePoints2", Int), ("effectBasePoints3", Int),
         ("effectMechanic1", UInt), ("effectMechanic2", UInt), ("effectMechanic3", UInt),
         ("effectImplicitTargetA1", UInt), ("effectImplicitTargetA2", UInt),
         ("effectImplicitTargetA3", UInt), ("effectImplicitTargetB1", UInt),
         ("effectImplicitTargetB2", UInt), ("effectImplicitTargetB3", UInt),
         ("effectRadiusIndex1", UInt), ("effectRadiusIndex2", UInt), ("effectRadiusIndex3", UInt),
         ("effectApplyAuraName1", UInt), ("effectApplyAuraName2", UInt),
         ("effectApplyAuraName3", UInt), ("effectAmplitude1", UInt), ("effectAmplitude2", UInt),
         ("effectAmplitude3", UInt), ("effectMultipleValue1", Float),
         ("effectMultipleValue2", Float), ("effectMultipleValue3", Float),
         ("effectChainTarget1", UInt), ("effectChainTarget2", UInt), ("effectChainTarget3", UInt),
         ("effectItemType1", UInt), ("effectItemType2", UInt), ("effectItemType3", UInt),
         ("effectMiscValue1", Int), ("effectMiscValue2", Int), ("effectMiscValue3", Int),
         ("effectTriggerSpell1", UInt), ("effectTriggerSpell2", UInt), ("effectTriggerSpell3", UInt),
         ("effectPointsPerComboPoint1", Float), ("effectPointsPerComboPoint2", Float),
         ("effectPointsPerComboPoint3", Float), ("spellVisual1", UInt), ("spellVisual2", UInt),
         ("spellIconId", UInt), ("activeIconId", UInt), ("spellPriority", UInt), ("name", Str),
         ("name1", Str), ("name2", Str), ("name3", Str), ("name4", Str), ("name5", Str),
         ("name6", Str), ("name7", Str), ("nameFlags", UInt), ("nameSubtext", Str),
         ("nameSubtext1", Str), ("nameSubtext2", Str), ("nameSubtext3", Str), ("nameSubtext4", Str),
         ("nameSubtext5", Str), ("nameSubtext6", Str), ("nameSubtext7", Str),
         ("nameSubtextFlags", UInt), ("description", Str), ("description1", Str),
         ("description2", Str), ("description3", Str), ("description4", Str), ("description5", Str),
         ("description6", Str), ("description7", Str), ("descriptionFlags", UInt),
         ("auraDescription", Str), ("auraDescription1", Str), ("auraDescription2", Str),
         ("auraDescription3", Str), ("auraDescription4", Str), ("auraDescription5", Str),
         ("auraDescription6", Str), ("auraDescription7", Str), ("auraDescriptionFlags", UInt),
         ("manaCostPercentage", UInt), ("startRecoveryCategory", UInt), ("startRecoveryTime", UInt),
         ("maxTargetLevel", UInt), ("spellFamilyName", UInt), ("spellFamilyFlags", UInt),
         ("spellFamilyFlags2", UInt), ("maxAffectedTargets", UInt), ("dmgClass", UInt),
         ("preventionType", UInt), ("stanceBarOrder", Int), ("dmgMultiplier1", Float),
         ("dmgMultiplier2", Float), ("dmgMultiplier3", Float), ("minFactionId", UInt),
         ("minReputation", UInt), ("requiredAuraVision", UInt),
    ],
};

/// the server the effects and the flags.
pub const SPELL_ITEM_ENCHANTMENT: Schema = Schema {
    file: "SpellItemEnchantment.dbc",
    fields: &[
        ("ID", UInt),
        ("Effect1", UInt),
        ("Effect2", UInt),
        ("Effect3", UInt),
        ("Amount1", UInt),
        ("Amount2", UInt),
        ("Amount3", UInt),
        ("AmountMax1", UInt),
        ("AmountMax2", UInt),
        ("AmountMax3", UInt),
        ("Arg1", UInt),
        ("Arg2", UInt),
        ("Arg3", UInt),
        ("Name0", Str),
        ("Name1", Str),
        ("Name2", Str),
        ("Name3", Str),
        ("Name4", Str),
        ("Name5", Str),
        ("Name6", Str),
        ("Name7", Str),
        ("NameFlags", UInt),
        ("ItemVisual", UInt),
        ("Flags", UInt),
    ],
};

pub const EDITABLE: [&Schema; 9] = [
    &DISPLAY_INFO,
    &DISPLAY_EXTRA,
    &LOCK,
    &FACTION,
    &FACTION_TEMPLATE,
    &ITEM_SET,
    &ITEM_RANDOM_PROPERTIES,
    &SPELL_ITEM_ENCHANTMENT,
    &SPELL,
];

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

/// Whether a table name is the item set table (so the set names and the item tooltip follow a
/// change to it).
pub fn is_item_set_table(table: &str) -> bool {
    schema_of(table).is_some_and(|s| s.file == ITEM_SET.file)
}

/// Whether a table name is the random suffix table (so the suffixes' names follow a change
/// to it).
pub fn is_suffix_table(table: &str) -> bool {
    schema_of(table).is_some_and(|s| s.file == ITEM_RANDOM_PROPERTIES.file)
}

/// Whether a table name is the enchantment table (so the enchantments' names, and the
/// suffixes' names made of them, follow a change to it).
pub fn is_enchant_table(table: &str) -> bool {
    schema_of(table).is_some_and(|s| s.file == SPELL_ITEM_ENCHANTMENT.file)
}

/// Whether a table name is the spell table (so spell names and descriptions follow a change).
pub fn is_spell_table(table: &str) -> bool {
    schema_of(table).is_some_and(|s| s.file == SPELL.file)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn client_tables_have_names() {
        assert_eq!(table_name(&DISPLAY_INFO), "dbc:CreatureDisplayInfo");
        assert_eq!(schema_of("dbc:Lock").unwrap().file, LOCK.file);
        assert!(schema_of("dbc:Map").is_none() && schema_of("creature").is_none());
        assert!(is_spell_table("dbc:Spell") && !is_spell_table("spell_template"));
        assert!(is_display_table("dbc:CreatureDisplayInfoExtra"));
        assert!(!is_display_table("dbc:Lock") && !is_display_table("creature_template"));
        assert!(is_faction_table("dbc:FactionTemplate") && !is_faction_table("dbc:Lock") && !is_faction_table("faction"));
    }
}
