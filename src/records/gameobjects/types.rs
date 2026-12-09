//! What a gameobject's `data0` … `data23` mean, per type (VMaNGOS `GameObjectInfo`, 1.12):
//! the gameobject editor's "What it does" section names them and picks a field for each.

/// What a data value is (how the editor shows it).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum K {
    Num,
    /// 0 / 1.
    Bool,
    /// `Lock.dbc` id (what opens it: a key, a skill, a spell).
    Lock,
    Spell,
    Quest,
    /// An `event_scripts` id (steps on hover).
    Event,
    /// A gameobject entry (a linked trap).
    Object,
    /// A creature entry.
    Creature,
    /// A `gameobject_loot_template` id (a list line).
    Loot,
    /// A `gossip_menu` id (a list line).
    Gossip,
    /// Seconds × 0x10000 (`autoCloseTime`), shown in seconds.
    AutoClose,
    /// Plain seconds.
    Secs,
    /// Yards.
    Yd,
    /// A `page_text` id.
    Page,
    /// A `conditions` id.
    Condition,
    /// A `Map.dbc` id.
    Map,
    /// An `AreaTable.dbc` id.
    Zone,
    /// A `SpellFocusObject.dbc` id.
    Focus,
    /// A `Languages.dbc` id.
    Language,
    /// A `PageTextMaterial.dbc` id.
    PageLook,
    /// An `AuctionHouse.dbc` id.
    AuctionHouse,
    /// A `TaxiPath.dbc` id.
    TaxiPath,
}

/// One data field: its column number, its name, its kind, its explanation (the ?), and
/// whether it's rarely used (under the section's collapsed "Other").
#[derive(Clone, Copy, Debug)]
pub struct Field {
    pub data: usize,
    pub label: &'static str,
    pub kind: K,
    pub hover: &'static str,
    pub rare: bool,
}

const fn h(data: usize, label: &'static str, kind: K, hover: &'static str) -> Field {
    Field { data, label, kind, hover, rare: false }
}

impl Field {
    /// Rarely used: under "Other".
    const fn rare(mut self) -> Self {
        self.rare = true;
        self
    }
}

/// Gameobject types: (value, name, a line on what it is).
pub const TYPES: &[(i64, &str, &str)] = &[
    (0, "Door", "Opens and closes (gates, doors, portcullises)"),
    (1, "Button", "Pressed to set something off (levers, buttons)"),
    (2, "Quest giver", "Gives and takes quests (wanted posters, books)"),
    (3, "Chest", "Looted when opened: chests, herbs, ore veins"),
    (4, "Binder", "(not used in 1.12)"),
    (5, "Generic", "Decoration; may show a tooltip"),
    (6, "Trap", "Casts a spell at whoever comes near"),
    (7, "Chair", "Players can sit on it"),
    (8, "Spell focus", "What some spells need nearby: an anvil, a forge, a fire"),
    (9, "Text", "Read when used: books, plaques"),
    (10, "Goober", "A usable object: casts a spell, starts an event, credits a quest"),
    (11, "Transport", "Moves on its own: elevators"),
    (12, "Area damage", "Damages whoever stands in it"),
    (13, "Camera", "Plays a cinematic when used"),
    (14, "Map object", "Part of the map (not used)"),
    (15, "Ship / zeppelin", "A transport on a route between maps"),
    (16, "Duel flag", "The flag of a duel"),
    (17, "Fishing bobber", "A fishing bobber"),
    (18, "Summoning ritual", "Needs several players to finish a spell (warlock summons)"),
    (19, "Mailbox", "A mailbox"),
    (20, "Auction house", "An auction house"),
    (21, "Guard post", "Summons a guard creature"),
    (22, "Spell caster", "Casts a spell on whoever uses it (portals, soulwells)"),
    (23, "Meeting stone", "A dungeon meeting stone"),
    (24, "Flag stand", "A battleground flag on its stand"),
    (25, "Fishing pool", "A school of fish: fishing in it loots its table"),
    (26, "Flag drop", "A battleground flag on the ground"),
    (27, "Mini game", "(not used in 1.12)"),
    (29, "Capture point", "A capturable point"),
    (30, "Aura generator", "Gives an aura to whoever is near"),
];


/// A type's name ("Chest"), for the info card and the Add spawn list.
pub fn type_name(t: i64) -> &'static str {
    TYPES.iter().find(|x| x.0 == t).map_or("Gameobject", |x| x.1)
}

const LOCK: &str = "Lock.dbc id: what opens it (a key, a skill like Herbalism, or a spell); 0 = anyone";
const TRAP: &str = "A trap object this sets off when used";
const LARGE: &str = "Seen from farther away";
const LOS: &str = "Usable without line of sight";
const MOUNTED: &str = "Usable while mounted";
const DAMAGE: &str = "Using it isn't interrupted by taking damage";
const OPEN_TEXT: &str = "A text id shown instead of the cast bar's caption";
const CLOSE_TEXT: &str = "A text id shown instead of the cast bar's caption when it's closed again";
const CLOSES: &str = "Seconds until it goes back to how it was (0 = stays)";
const CUSTOM_ANIM: &str = "Which of its model's custom animations plays when used (0 = the usual one)";
const LANGUAGE: &str = "Languages.dbc id it's written in (0 = everyone reads it)";
const PAGE_LOOK: &str = "PageTextMaterial.dbc id: the paper the text shows on (parchment, stone, bronze…)";

pub const DOOR: &[Field] = &[
    h(0, "Starts open", K::Bool, "Open when it spawns"),
    h(1, "Lock", K::Lock, LOCK),
    h(2, "Closes again after", K::AutoClose, "Seconds until it shuts by itself (0 = stays)"),
    h(3, "Not interrupted by damage", K::Bool, DAMAGE).rare(),
    h(4, "Open text", K::Num, OPEN_TEXT).rare(),
    h(5, "Close text", K::Num, CLOSE_TEXT).rare(),
];
pub const BUTTON: &[Field] = &[
    h(0, "Starts pressed", K::Bool, "Pressed when it spawns"),
    h(1, "Lock", K::Lock, LOCK),
    h(2, "Resets after", K::AutoClose, "Seconds until it can be pressed again"),
    h(3, "Linked trap", K::Object, TRAP),
    h(4, "Not interrupted by damage", K::Bool, DAMAGE).rare(),
    h(5, "Large", K::Bool, LARGE).rare(),
    h(6, "Open text", K::Num, OPEN_TEXT).rare(),
    h(7, "Close text", K::Num, CLOSE_TEXT).rare(),
    h(8, "No line of sight needed", K::Bool, LOS).rare(),
];
pub const QUESTGIVER: &[Field] = &[
    h(0, "Lock", K::Lock, LOCK),
    h(2, "Page look", K::PageLook, PAGE_LOOK).rare(),
    h(3, "Gossip menu", K::Gossip, "What it says when used"),
    h(4, "Custom animation", K::Num, CUSTOM_ANIM).rare(),
    h(5, "Not interrupted by damage", K::Bool, DAMAGE).rare(),
    h(6, "Open text", K::Num, OPEN_TEXT).rare(),
    h(7, "No line of sight needed", K::Bool, LOS).rare(),
    h(8, "Usable mounted", K::Bool, MOUNTED).rare(),
    h(9, "Large", K::Bool, LARGE).rare(),
];
pub const CHEST: &[Field] = &[
    h(0, "Lock", K::Lock, LOCK),
    h(1, "Loot table", K::Loot, "What it gives when opened"),
    h(2, "Restocks after", K::Secs, "Seconds until it fills again (0 = respawn time)"),
    h(3, "Used up", K::Bool, "Despawns once looted"),
    h(4, "Opens at least", K::Num, "Times it can be gathered (herbs, ore) before it's gone"),
    h(5, "Opens at most", K::Num, "Times it can be gathered before it's gone"),
    h(6, "Event when looted", K::Event, "event_scripts id run when looted"),
    h(7, "Linked trap", K::Object, TRAP),
    h(8, "Needs quest", K::Quest, "Only usable with this quest"),
    h(9, "Level", K::Num, "Minimum level to open"),
    h(10, "No line of sight needed", K::Bool, LOS).rare(),
    h(11, "Leaves its loot", K::Bool, "What isn't taken stays for the next player"),
    h(12, "Not in combat", K::Bool, "Can't be opened in combat"),
    h(13, "Logs loot", K::Bool, "Writes what's looted to the server log").rare(),
    h(14, "Open text", K::Num, OPEN_TEXT).rare(),
    h(15, "Group loot rules", K::Bool, "Looted by the group's rules").rare(),
];
pub const GENERIC: &[Field] = &[
    h(0, "Floating tooltip", K::Bool, "Shows its name over it"),
    h(1, "Highlight", K::Bool, "Glows under the cursor"),
    h(2, "Server only", K::Bool, "Never sent to players (an invisible marker)"),
    h(3, "Large", K::Bool, LARGE).rare(),
    h(4, "Floats on water", K::Bool, "Bobs on the water's surface instead of sitting at its spawn height").rare(),
    h(5, "Needs quest", K::Quest, "Only shown with this quest"),
];
pub const TRAP_FIELDS: &[Field] = &[
    h(0, "Lock", K::Lock, LOCK),
    h(1, "Level", K::Num, "The caster level of its spell"),
    h(2, "Sets off within", K::Yd, "How close (yards) someone must come to set it off"),
    h(3, "Casts", K::Spell, "The spell cast on whoever sets it off"),
    h(4, "Charges", K::Num, "Uses before it's gone (0 = endless; 1 = once, then respawn)"),
    h(5, "Cooldown", K::Secs, "Seconds between uses"),
    h(6, "Closes after", K::AutoClose, CLOSES),
    h(7, "Arms after", K::Secs, "Seconds after it spawns before it works"),
    h(8, "Server only", K::Bool, "Never sent to players (invisible)"),
    h(9, "Stealthed", K::Bool, "Hidden until detected"),
    h(10, "Large", K::Bool, LARGE).rare(),
    h(11, "Stealth affects it", K::Bool, "Stealthed players don't set it off").rare(),
    h(12, "Open text", K::Num, OPEN_TEXT).rare(),
    h(13, "Close text", K::Num, CLOSE_TEXT).rare(),
];
pub const CHAIR: &[Field] = &[
    h(0, "Seats", K::Num, "How many can sit on it"),
    h(1, "Height", K::Num, "0 low, 1 medium, 2 high"),
    h(2, "Only its creator", K::Bool, "Only who made it can sit"),
];
pub const SPELL_FOCUS: &[Field] = &[
    h(0, "Focus", K::Focus, "SpellFocusObject.dbc id: what spells needing it ask for (anvil 1, forge 3…)"),
    h(1, "Within", K::Yd, "Yards from it the spell works"),
    h(2, "Linked trap", K::Object, TRAP),
    h(3, "Server only", K::Bool, "Never sent to players"),
    h(4, "Needs quest", K::Quest, "Only shown with this quest"),
    h(5, "Large", K::Bool, LARGE).rare(),
];
pub const TEXT: &[Field] = &[
    h(0, "Page", K::Page, "page_text id: the first page shown"),
    h(1, "Language", K::Language, LANGUAGE),
    h(2, "Page look", K::PageLook, PAGE_LOOK),
    h(3, "Usable mounted", K::Bool, MOUNTED),
];
pub const GOOBER: &[Field] = &[
    h(0, "Lock", K::Lock, LOCK),
    h(1, "Needs quest", K::Quest, "Only usable with this quest (and it credits its objective)"),
    h(2, "Event when used", K::Event, "event_scripts id run when used"),
    h(3, "Resets after", K::AutoClose, "Seconds until it's usable again"),
    h(4, "Custom animation", K::Num, CUSTOM_ANIM).rare(),
    h(5, "Used up", K::Bool, "Despawns once used"),
    h(6, "Cooldown", K::Secs, "Seconds between uses"),
    h(7, "Page", K::Page, "page_text id shown when used"),
    h(8, "Language", K::Language, LANGUAGE).rare(),
    h(9, "Page look", K::PageLook, PAGE_LOOK).rare(),
    h(10, "Casts", K::Spell, "The spell cast on whoever uses it"),
    h(11, "Not interrupted by damage", K::Bool, DAMAGE).rare(),
    h(12, "Linked trap", K::Object, TRAP),
    h(13, "Large", K::Bool, LARGE).rare(),
    h(14, "Open text", K::Num, OPEN_TEXT).rare(),
    h(15, "Close text", K::Num, CLOSE_TEXT).rare(),
    h(16, "No line of sight needed", K::Bool, LOS).rare(),
    h(17, "Usable mounted", K::Bool, MOUNTED).rare(),
    h(18, "Floating tooltip", K::Bool, "Shows its name over it"),
    h(19, "Gossip menu", K::Gossip, "What it says when used"),
];
pub const TRANSPORT: &[Field] = &[
    h(0, "Pause", K::Num, "Milliseconds it waits at each stop"),
    h(1, "Starts open", K::Bool, "Its doors are open when it spawns"),
    h(2, "Closes after", K::AutoClose, CLOSES),
];
pub const AREA_DAMAGE: &[Field] = &[
    h(0, "Lock", K::Lock, LOCK),
    h(1, "Radius", K::Yd, "How far (yards) from it the damage reaches"),
    h(2, "Damage from", K::Num, "The least damage one hit does"),
    h(3, "Damage to", K::Num, "The most damage one hit does"),
    h(4, "School", K::Num, "0 physical, 1 holy, 2 fire, 3 nature, 4 frost, 5 shadow, 6 arcane"),
    h(5, "Closes after", K::AutoClose, CLOSES),
    h(6, "Open text", K::Num, OPEN_TEXT).rare(),
    h(7, "Close text", K::Num, CLOSE_TEXT).rare(),
];
pub const CAMERA: &[Field] = &[
    h(0, "Lock", K::Lock, LOCK),
    h(1, "Cinematic", K::Num, "CinematicSequences.dbc id"),
    h(2, "Event", K::Event, "event_scripts id run when used"),
    h(3, "Open text", K::Num, OPEN_TEXT).rare(),
];
pub const MO_TRANSPORT: &[Field] = &[
    h(0, "Route", K::TaxiPath, "TaxiPath.dbc id it travels"),
    h(1, "Speed", K::Num, "How fast it travels its route (yards per second)"),
    h(2, "Acceleration", K::Num, "How fast it speeds up leaving a stop and slows down coming in"),
    h(3, "Event at start", K::Event, "event_scripts id run when it leaves a stop"),
    h(4, "Event at stop", K::Event, "event_scripts id run when it arrives at a stop"),
    h(5, "Physics", K::Num, "A client physics setting for riding on it; usually 0"),
    h(6, "Map", K::Map, "Map.dbc id of the transport's own map (the ship itself)"),
];
pub const FISHING_NODE: &[Field] = &[h(1, "Loot table", K::Loot, "What it gives when looted")];
pub const RITUAL: &[Field] = &[
    h(0, "Players needed", K::Num, "Casters needed besides the one who started it"),
    h(1, "Casts", K::Spell, "The spell cast when it's complete"),
    h(2, "Casters' animation", K::Spell, "The spell the helpers channel"),
    h(3, "Stays", K::Bool, "Stays after it's done"),
    h(4, "Caster target spell", K::Spell, "A spell cast on the targets when the ritual is done (e.g. the summoned player)"),
    h(5, "Caster target spell targets", K::Num, "How many targets that spell takes"),
    h(6, "Casters grouped", K::Bool, "Helpers must be in the caster's group"),
    h(7, "No target check", K::Bool, "Starts without checking the caster's target"),
];
pub const AUCTION: &[Field] = &[h(0, "Auction house", K::AuctionHouse, "AuctionHouse.dbc id")];
pub const GUARDPOST: &[Field] = &[
    h(0, "Summons", K::Creature, "The creature it calls"),
    h(1, "Charges", K::Num, "Times it can be used (0 = endless)"),
];
pub const SPELLCASTER: &[Field] = &[
    h(0, "Casts", K::Spell, "The spell cast on whoever uses it"),
    h(1, "Charges", K::Num, "Uses before it's gone (0 = endless)"),
    h(2, "Party only", K::Bool, "Only the caster's party can use it"),
    h(3, "Usable mounted", K::Bool, MOUNTED).rare(),
    h(4, "Large", K::Bool, LARGE).rare(),
    h(5, "Condition", K::Condition, "conditions id: who can use it"),
];
pub const MEETING_STONE: &[Field] = &[
    h(0, "Level from", K::Num, "The lowest level that can use it"),
    h(1, "Level to", K::Num, "The highest level that can use it"),
    h(2, "Zone", K::Zone, "AreaTable.dbc id of the dungeon"),
];
pub const FLAGSTAND: &[Field] = &[
    h(0, "Lock", K::Lock, LOCK),
    h(1, "Pickup spell", K::Spell, "The spell cast on whoever picks the flag up (it carries the flag)"),
    h(2, "Radius", K::Yd, "How close (yards) a player must be to take it"),
    h(3, "Return aura", K::Spell, "The aura that marks the flag as returning"),
    h(4, "Return spell", K::Spell, "The spell cast when the flag goes back to its stand"),
    h(5, "Not interrupted by damage", K::Bool, DAMAGE).rare(),
    h(6, "Open text", K::Num, OPEN_TEXT).rare(),
    h(7, "No line of sight needed", K::Bool, LOS).rare(),
];
pub const FISHING_HOLE: &[Field] = &[
    h(0, "Bobber within", K::Yd, "How close the bobber must land"),
    h(1, "Loot table", K::Loot, "What fishing in it gives"),
    h(2, "Catches at least", K::Num, "Catches before the school is gone"),
    h(3, "Catches at most", K::Num, "The most catches before the school is gone"),
    h(4, "Lock", K::Lock, LOCK),
];
pub const FLAGDROP: &[Field] = &[
    h(0, "Lock", K::Lock, LOCK),
    h(1, "Event", K::Event, "event_scripts id run when it's picked up"),
    h(2, "Pickup spell", K::Spell, "The spell cast on whoever picks the flag up"),
    h(3, "Not interrupted by damage", K::Bool, DAMAGE).rare(),
    h(4, "Open text", K::Num, OPEN_TEXT).rare(),
];
pub const MINI_GAME: &[Field] = &[h(0, "Game type", K::Num, "Which mini game it runs (not used in 1.12)")];
pub const CAPTURE_POINT: &[Field] = &[
    h(0, "Radius", K::Yd, "How close (yards) players must be to count toward capturing it"),
    h(1, "Spell", K::Spell, "A spell cast on players in range"),
    h(2, "World state 1", K::Num, "WorldState id that shows the capture bar"),
    h(3, "World state 2", K::Num, "WorldState id of the bar's position"),
    h(4, "Event when won (1)", K::Event, "event_scripts id run when the first side takes it"),
    h(5, "Event when won (2)", K::Event, "event_scripts id run when the second side takes it"),
    h(6, "Event when contested (1)", K::Event, "event_scripts id run when the first side starts taking it"),
    h(7, "Event when contested (2)", K::Event, "event_scripts id run when the second side starts taking it"),
    h(8, "Event on progress (1)", K::Event, "event_scripts id run as the first side gains ground"),
    h(9, "Event on progress (2)", K::Event, "event_scripts id run as the second side gains ground"),
    h(10, "Event when neutral (1)", K::Event, "event_scripts id run when the first side loses it to neutral"),
    h(11, "Event when neutral (2)", K::Event, "event_scripts id run when the second side loses it to neutral"),
    h(12, "Neutral %", K::Num, "How wide the neutral middle of the bar is, in percent"),
    h(13, "World state 3", K::Num, "WorldState id of the neutral part's width"),
    h(14, "Superiority from", K::Num, "How many more players one side needs in range before the bar moves"),
    h(15, "Superiority to", K::Num, "The player lead past which the bar moves no faster"),
    h(16, "Time from", K::Secs, "Seconds a full capture takes at the biggest lead"),
    h(17, "Time to", K::Secs, "Seconds a full capture takes at the smallest lead"),
    h(18, "Large", K::Bool, LARGE).rare(),
    h(19, "Highlight", K::Bool, "Glows under the cursor"),
];
pub const AURA_GENERATOR: &[Field] = &[
    h(0, "Starts on", K::Bool, "Gives its aura from the moment it spawns"),
    h(1, "Radius", K::Yd, "How close (yards) players must be to get the aura"),
    h(2, "Aura", K::Spell, "The aura given to players in range"),
    h(3, "Only if", K::Condition, "conditions id for the aura"),
    h(4, "Second aura", K::Spell, "Another aura given to players in range"),
    h(5, "Second only if", K::Condition, "conditions id for the second aura"),
    h(6, "Server only", K::Bool, "Never sent to players"),
];

/// The fields a type uses (none for types without data).
pub fn fields(t: i64) -> &'static [Field] {
    match t {
        0 => DOOR,
        1 => BUTTON,
        2 => QUESTGIVER,
        3 => CHEST,
        5 => GENERIC,
        6 => TRAP_FIELDS,
        7 => CHAIR,
        8 => SPELL_FOCUS,
        9 => TEXT,
        10 => GOOBER,
        11 => TRANSPORT,
        12 => AREA_DAMAGE,
        13 => CAMERA,
        15 => MO_TRANSPORT,
        17 => FISHING_NODE,
        18 => RITUAL,
        20 => AUCTION,
        21 => GUARDPOST,
        22 => SPELLCASTER,
        23 => MEETING_STONE,
        24 => FLAGSTAND,
        25 => FISHING_HOLE,
        26 => FLAGDROP,
        27 => MINI_GAME,
        29 => CAPTURE_POINT,
        30 => AURA_GENERATOR,
        _ => &[],
    }
}

/// The data column a type keeps its loot table in, if any.
pub fn loot_column(t: i64) -> Option<&'static str> {
    match t {
        3 | 17 | 25 => Some("data1"),
        _ => None,
    }
}

/// The data column a type keeps its gossip menu in, if any.
pub fn gossip_column(t: i64) -> Option<&'static str> {
    match t {
        2 => Some("data3"),
        10 => Some("data19"),
        _ => None,
    }
}

/// `flags` (`GO_FLAG_*`).
pub const FLAGS: &[(&str, i64, &str)] = &[
    ("flags", 0x1, "In use"),
    ("flags", 0x2, "Locked"),
    ("flags", 0x4, "Quest only"),
    ("flags", 0x8, "Transport"),
    ("flags", 0x10, "Can't be used"),
    ("flags", 0x20, "Never despawns"),
    ("flags", 0x40, "Triggered (summoned)"),
];

/// What each flag does, for the Flags row's hover.
pub const FLAG_HELP: &str = "In use: can't be used while it animates (the server sets it).\n\
Locked: needs its lock (a key, a skill, a spell) to open; \"Locked\" in its tooltip.\n\
Quest only: players can use it only while a quest needs it (a quest drop in its loot, its \
\"Needs quest\", a \"use object\" objective, or its own quests for a quest giver).\n\
Transport: carries players (elevators, boats).\n\
Can't be used: nobody can use it until a script takes the flag off.\n\
Never despawns: stays after use (doors just open and close).\n\
Triggered (summoned): made by a spell or an event.";

#[cfg(test)]
mod tests {
    use super::*;

    /// Every type's fields name real columns (data0 … data23), each once, in order, and the
    /// loot and gossip columns agree with them.
    #[test]
    fn fields_name_real_data_columns() {
        for (t, _, _) in TYPES {
            let fs = fields(*t);
            for w in fs.windows(2) {
                assert!(w[0].data < w[1].data, "type {t}: {} then {}", w[0].data, w[1].data);
            }
            assert!(fs.iter().all(|f| f.data < 24), "type {t}");
            // "Find a field" names a field by its label: once per type.
            let mut seen = std::collections::HashSet::new();
            assert!(fs.iter().all(|f| seen.insert(f.label)), "type {t}: a label twice");
            if !fs.is_empty() {
                assert!(fs.iter().any(|f| !f.rare), "type {t}: everything under Other");
            }
            for (col, kind) in [(loot_column(*t), K::Loot), (gossip_column(*t), K::Gossip)] {
                let named: Vec<String> =
                    fs.iter().filter(|f| f.kind == kind).map(|f| format!("data{}", f.data)).collect();
                assert_eq!(col.map(|c| vec![c.to_string()]).unwrap_or_default(), named, "type {t}");
            }
        }
    }
}
