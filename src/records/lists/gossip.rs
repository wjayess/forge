//! What a gossip menu's numbers mean ([`crate::records::lists::GOSSIP`]), sent to the page with a menu
//! (`web/lists.rs`): the option icons and what an option does. The layout is the page's
//! (`ui/src/lists/gossip/`).

/// Option icons (`GossipOptionIcon`).
pub(crate) const ICONS: &[(i64, &str)] = &[
    (0, "Chat"),
    (1, "Bag"),
    (2, "Flight"),
    (3, "Book"),
    (4, "Wheel"),
    (5, "Wheel 2"),
    (6, "Money bag"),
    (7, "Talk"),
    (8, "Tabard"),
    (9, "Swords"),
    (10, "Dot"),
];

/// What an option does (`Gossip_Option`): (option_id, name, the npc_flags it needs, its usual
/// icon).
pub(crate) const ACTIONS: &[(i64, &str, i64, i64)] = &[
    (1, "Talk", 0x1, 0),
    (2, "Show quests", 0x2, 0),
    (3, "Vendor", 0x4, 1),
    (4, "Flight master", 0x8, 2),
    (5, "Trainer", 0x10, 3),
    (6, "Spirit healer", 0x20, 0),
    (7, "Spirit guide", 0x40, 0),
    (8, "Innkeeper (set home)", 0x80, 5),
    (9, "Bank", 0x100, 6),
    (10, "Guild charter", 0x200, 0),
    (11, "Tabard designer", 0x400, 8),
    (12, "Battlemaster", 0x800, 9),
    (13, "Auction house", 0x1000, 0),
    (14, "Stable master", 0x2000, 0),
    (15, "Repairs", 0x4000, 1),
    (16, "Unlearn talents", 0x10, 0),
    (17, "Unlearn pet skills", 0x10, 0),
];

/// A new menu as the page's "+ Add a greeting and a Goodbye" makes it, for the save tests.
#[cfg(test)]
pub(crate) mod seed {
    use crate::records::lists::{GossipInfo, BROADCAST, NPC_TEXT, OPTIONS};
    use crate::records::record::{int, set_float, set_int, set_text, Record};

    const MENU: &str = "gossip_menu";

    /// The ids new texts take before Save: the next `npc_text` and `broadcast_text`.
    pub(crate) struct Alloc {
        pub text: u32,
        pub broadcast: u32,
    }

    impl Alloc {
        pub(crate) fn from(info: &GossipInfo) -> Self {
            Self { text: info.next_text, broadcast: info.next_broadcast }
        }
    }

    /// One greeting and a "Goodbye." that closes the window.
    pub(crate) fn seed(edit: &mut Record, id: u32, alloc: &mut Alloc) {
        add_greeting(edit, id, alloc, "Greetings, $N.");
        add_option(edit, id, "Goodbye.");
    }

    /// A new broadcast text; its id.
    fn new_broadcast(edit: &mut Record, alloc: &mut Alloc, male: &str) -> Option<u32> {
        let b = alloc.broadcast;
        let mut row = edit.new_row(BROADCAST, &[("entry", b as i64)])?;
        set_text(&mut row, "male_text", male);
        alloc.broadcast += 1;
        edit.rows_mut(BROADCAST).push(row);
        Some(b)
    }

    fn add_greeting(edit: &mut Record, id: u32, alloc: &mut Alloc, words: &str) {
        let t = alloc.text;
        let Some(mut nt) = edit.new_row(NPC_TEXT, &[("ID", t as i64)]) else { return };
        let Some(mut menu) = edit.new_row(MENU, &[("entry", id as i64), ("text_id", t as i64)]) else {
            return;
        };
        let Some(b) = new_broadcast(edit, alloc, words) else { return };
        alloc.text += 1;
        set_int(&mut nt, "BroadcastTextID0", b as i64);
        set_float(&mut nt, "Probability0", 1.0);
        set_int(&mut menu, "condition_id", 0);
        edit.rows_mut(NPC_TEXT).push(nt);
        edit.rows_mut(MENU).push(menu);
    }

    /// An option with plain text that closes the window.
    fn add_option(edit: &mut Record, id: u32, words: &str) {
        let next = edit.rows(OPTIONS).iter().map(|r| int(r, "id") + 1).max().unwrap_or(0);
        if let Some(mut row) = edit.new_row(
            OPTIONS,
            &[
                ("menu_id", id as i64),
                ("id", next),
                ("option_icon", 0),
                ("option_id", 1),
                ("npc_option_npcflag", 1),
                ("action_menu_id", -1),
            ],
        ) {
            set_text(&mut row, "option_text", words);
            edit.rows_mut(OPTIONS).push(row);
        }
    }

}
