//! The kinds of list ([`ListKind`], all of them in [`KINDS`]): which table a kind's rows are
//! in, which column holds a row's list id, which column of its owner names it, and how the
//! editor lays its rows out.

/// How a kind's rows are laid out in the editor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Layout {
    Loot,
    Equipment,
    Vendor,
    Trainer,
    /// A gossip menu: its greeting texts, its options, and the texts they show.
    Gossip,
    /// A creature spell list: one row with up to 8 spells side by side.
    Spells,
    /// A creature's AI events (EventAI): one row per event, by `creature_id`.
    AiEvents,
    /// An item's random suffixes: a suffix and its chance per row.
    Suffixes,
}

/// One kind of list.
#[derive(Debug, PartialEq, Eq)]
pub struct ListKind {
    pub key: &'static str,
    /// "Loot table".
    pub title: &'static str,
    /// What one is called in a sentence: "table", "list", "set".
    pub noun: &'static str,
    pub table: &'static str,
    /// The column holding a row's list id (`entry`; AI events: `creature_id`).
    pub id_column: &'static str,
    pub layout: Layout,
    /// The `creature_template` column naming it; `None`: the list is a creature's own, under its
    /// entry (no other creature can use it).
    pub column: Option<&'static str>,
    /// One line on what it is, for the editor's header.
    pub about: &'static str,
}

impl ListKind {

    /// The `item_template` column naming it, for an item's list (its contents are under its
    /// own entry); `None`: not an item's.
    pub fn item_column(&self) -> Option<&'static str> {
        match self.key {
            "item_loot" => Some("entry"),
            "disenchant" => Some("disenchant_id"),
            "suffixes" => Some("random_property"),
            _ => None,
        }
    }

    /// An item's list (its contents, a disenchant table, its random suffixes), not a
    /// creature's.
    pub fn for_items(&self) -> bool {
        self.item_column().is_some()
    }
}

pub static LOOT: ListKind = ListKind {
    key: "loot",
    title: "Loot table",
    noun: "table",
    table: "creature_loot_template",
    id_column: "entry",
    layout: Layout::Loot,
    column: Some("loot_id"),
    about: "What drops when a creature using it dies.",
};
pub static PICKPOCKET: ListKind = ListKind {
    key: "pickpocket",
    title: "Pickpocket table",
    noun: "table",
    table: "pickpocketing_loot_template",
    id_column: "entry",
    layout: Layout::Loot,
    column: Some("pickpocket_loot_id"),
    about: "What a rogue can pickpocket from a creature using it.",
};
pub static SKINNING: ListKind = ListKind {
    key: "skinning",
    title: "Skinning table",
    noun: "table",
    table: "skinning_loot_template",
    id_column: "entry",
    layout: Layout::Loot,
    column: Some("skinning_loot_id"),
    about: "What skinning (or herbalism, mining) a creature using it gives.",
};
pub static REFERENCE: ListKind = ListKind {
    key: "reference",
    title: "Shared drop list",
    noun: "list",
    table: "reference_loot_template",
    id_column: "entry",
    layout: Layout::Loot,
    column: None,
    about: "A list of drops that loot tables roll as one row (world drops, a boss's set …).",
};
pub static EQUIPMENT: ListKind = ListKind {
    key: "equipment",
    title: "Equipment set",
    noun: "set",
    table: "creature_equip_template",
    id_column: "entry",
    layout: Layout::Equipment,
    column: Some("equipment_id"),
    about: "What a creature using it holds; with several rows, each spawn picks one by chance.",
};
pub static VENDOR_TEMPLATE: ListKind = ListKind {
    key: "vendor_template",
    title: "Shared vendor list",
    noun: "list",
    table: "npc_vendor_template",
    id_column: "entry",
    layout: Layout::Vendor,
    column: Some("vendor_id"),
    about: "Items sold by every vendor using it, after each vendor's own items.",
};
pub static TRAINER_TEMPLATE: ListKind = ListKind {
    key: "trainer_template",
    title: "Shared trainer list",
    noun: "list",
    table: "npc_trainer_template",
    id_column: "entry",
    layout: Layout::Trainer,
    column: Some("trainer_id"),
    about: "Spells taught by every trainer using it, with each trainer's own spells.",
};
pub static VENDOR: ListKind = ListKind {
    key: "vendor",
    title: "Vendor items",
    noun: "list",
    table: "npc_vendor",
    id_column: "entry",
    layout: Layout::Vendor,
    column: None,
    about: "Items only this vendor sells (its id is the creature's).",
};
pub static TRAINER: ListKind = ListKind {
    key: "trainer",
    title: "Trainer spells",
    noun: "list",
    table: "npc_trainer",
    id_column: "entry",
    layout: Layout::Trainer,
    column: None,
    about: "Spells only this trainer teaches (its id is the creature's).",
};

pub static GOSSIP: ListKind = ListKind {
    key: "gossip",
    title: "Gossip menu",
    noun: "menu",
    table: "gossip_menu",
    id_column: "entry",
    layout: Layout::Gossip,
    column: Some("gossip_menu_id"),
    about: "What a creature says when talked to, and the options under it.",
};

pub static GO_LOOT: ListKind = ListKind {
    key: "go_loot",
    title: "Object loot table",
    noun: "table",
    table: "gameobject_loot_template",
    id_column: "entry",
    layout: Layout::Loot,
    column: None,
    about: "What a chest, herb, ore vein or fishing pool using it gives.",
};
pub static ITEM_LOOT: ListKind = ListKind {
    key: "item_loot",
    title: "Item contents",
    noun: "list",
    table: "item_loot_template",
    id_column: "entry",
    layout: Layout::Loot,
    column: None,
    about: "What an item gives when it's opened (a bag of goodies, a lockbox, a clam).",
};
pub static DISENCHANT: ListKind = ListKind {
    key: "disenchant",
    title: "Disenchant table",
    noun: "table",
    table: "disenchant_loot_template",
    id_column: "entry",
    layout: Layout::Loot,
    column: None,
    about: "What enchanters get from disenchanting an item using it (`disenchant_id`).",
};
pub static SUFFIXES: ListKind = ListKind {
    key: "suffixes",
    title: "Random suffix list",
    noun: "list",
    table: "item_enchantment_template",
    id_column: "entry",
    layout: Layout::Suffixes,
    column: None,
    about: "The suffixes an item using it can drop with (`random_property`), each with its chance.",
};
pub static SPELLS: ListKind = ListKind {
    key: "spells",
    title: "Spell list",
    noun: "list",
    table: "creature_spells",
    id_column: "entry",
    layout: Layout::Spells,
    column: Some("spell_list_id"),
    about: "The spells a creature casts in combat, in priority order, with their timers.",
};
pub static AI_EVENTS: ListKind = ListKind {
    key: "ai_events",
    title: "AI events",
    noun: "list",
    table: "creature_ai_events",
    id_column: "creature_id",
    layout: Layout::AiEvents,
    column: None,
    about: "What a creature does when something happens (EventAI): each event runs its scripts.",
};

/// A spell list's slots (`spellId_1` … `spellId_8`).
pub const SPELL_SLOTS: usize = 8;

/// What counts as one of a kind's rows, in SQL: a spell list's used slots, else its rows.
pub(super) fn count_sql(kind: &ListKind) -> String {
    match kind.layout {
        Layout::Spells => format!(
            "SUM({})",
            (1..=SPELL_SLOTS).map(|k| format!("(`spellId_{k}` <> 0)")).collect::<Vec<_>>().join(" + ")
        ),
        _ => "COUNT(*)".into(),
    }
}

/// Whose list it is: the kind of record whose editor it is edited in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Owner {
    #[default]
    Creature,
    Object,
    Item,
}

/// Every kind.
pub static KINDS: [&ListKind; 16] = [
    &LOOT,
    &PICKPOCKET,
    &SKINNING,
    &REFERENCE,
    &GO_LOOT,
    &ITEM_LOOT,
    &DISENCHANT,
    &SUFFIXES,
    &EQUIPMENT,
    &VENDOR_TEMPLATE,
    &TRAINER_TEMPLATE,
    &GOSSIP,
    &SPELLS,
    &VENDOR,
    &TRAINER,
    &AI_EVENTS,
];

/// The tables a list's rows are in, each with the column holding its id (a gossip menu has its
/// greeting texts and its options; everything else, one table by `entry`). Copy to a new list
/// copies these.
pub fn owned_parts(kind: &ListKind) -> Vec<(&'static str, &'static str)> {
    match kind.layout {
        Layout::Gossip => vec![
            (GOSSIP.table, "entry"),
            (OPTIONS, "menu_id"),
            (OPTION_LOCALES, "menu_id"),
        ],
        _ => vec![(kind.table, kind.id_column)],
    }
}

pub const OPTIONS: &str = "gossip_menu_option";
pub const OPTION_LOCALES: &str = "locales_gossip_menu_option";
pub const NPC_TEXT: &str = "npc_text";
pub const BROADCAST: &str = "broadcast_text";
pub const BROADCAST_LOCALES: &str = "locales_broadcast_text";

/// The loot kinds whose rows can point at a shared drop list.
pub static LOOT_KINDS: [&ListKind; 6] =
    [&LOOT, &PICKPOCKET, &SKINNING, &GO_LOOT, &ITEM_LOOT, &DISENCHANT];

pub fn kind(key: &str) -> Option<&'static ListKind> {
    KINDS.iter().copied().find(|k| k.key == key)
}
