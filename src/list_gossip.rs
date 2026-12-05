//! The list editor's gossip menu layout ([`crate::lists::GOSSIP`]): the greeting texts (each
//! with its condition and its variants), the options (icon, text, what it does, when it shows),
//! and their translations.
//!
//! The words are `broadcast_text` rows (male text, optional female text), shown through
//! `npc_text` (up to 8 variants with a chance each) for greetings, or named by an option's
//! `option_broadcast_text`. They're edited in place (Jacob's choice A), so a text used elsewhere
//! says so in amber and offers "Make its own copy" (a new id, pointed at from here only). New
//! options get plain text (`option_text`).

use bevy_egui::egui;

use crate::copy::copy_icon;
use crate::fields;
use crate::lists::{
    self, GossipInfo, BROADCAST, BROADCAST_LOCALES, NPC_TEXT, OPTIONS, OPTION_LOCALES,
};
use crate::record::{float, int, set_float, set_int, set_text, text, Record};

const MENU: &str = "gossip_menu";
const WARN: egui::Color32 = egui::Color32::from_rgb(240, 200, 90);
const BAD: egui::Color32 = egui::Color32::from_rgb(240, 120, 100);

/// The ids new texts take before Save: the next `npc_text` and `broadcast_text`.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Alloc {
    pub text: u32,
    pub broadcast: u32,
}

impl Alloc {
    pub(crate) fn from(info: &GossipInfo) -> Self {
        Self {
            text: info.next_text,
            broadcast: info.next_broadcast,
        }
    }
}

/// Option icons (`GossipOptionIcon`).
const ICONS: &[(i64, &str)] = &[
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
const ACTIONS: &[(i64, &str, i64, i64)] = &[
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

/// Why the menu can't be saved yet.
pub(crate) fn blocker(edit: &Record) -> Option<String> {
    for r in edit.rows(OPTIONS) {
        if int(r, "option_broadcast_text") == 0 && text(r, "option_text").trim().is_empty() {
            return Some("Give every option a text".into());
        }
    }
    None
}

/// A new menu's start: one greeting and a "Goodbye." that closes the window.
pub(crate) fn seed(edit: &mut Record, id: u32, alloc: &mut Alloc) {
    add_greeting(edit, id, alloc, "Greetings, $N.");
    add_option(edit, id, "Goodbye.");
}

/// The layout. `open`: a menu an option's ⏵ asked to step into.
pub(crate) fn gossip(
    ui: &mut egui::Ui,
    edit: &mut Record,
    id: u32,
    info: &GossipInfo,
    alloc: &mut Alloc,
    locale: &mut usize,
    open: &mut Option<u32>,
) {
    greetings(ui, edit, id, info, alloc);
    options(ui, edit, id, info, alloc, open);
    translations(ui, edit, locale);
}

// ---------------------------------------------------------------------------------------------
// Texts.

fn bt_row(edit: &Record, b: u32) -> Option<usize> {
    edit.rows(BROADCAST).iter().position(|r| int(r, "entry") == b as i64)
}

fn text_row(edit: &Record, t: u32) -> Option<usize> {
    edit.rows(NPC_TEXT).iter().position(|r| int(r, "ID") == t as i64)
}

/// How many places in this menu's rows show broadcast text `b`.
fn refs_here(edit: &Record, b: u32) -> u32 {
    let b = b as i64;
    let mut n = 0;
    for r in edit.rows(NPC_TEXT) {
        n += (0..8).filter(|k| int(r, &format!("BroadcastTextID{k}")) == b).count() as u32;
    }
    for r in edit.rows(OPTIONS) {
        n += (int(r, "option_broadcast_text") == b) as u32 + (int(r, "box_broadcast_text") == b) as u32;
    }
    n
}

/// How many other places show broadcast text `b` (elsewhere in the world, or twice here).
fn others(edit: &Record, info: &GossipInfo, b: u32) -> u32 {
    info.broadcast_others.get(&b).copied().unwrap_or(0) + refs_here(edit, b).saturating_sub(1)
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

/// A copy of broadcast text `b` (and its translations) under a new id; its id.
fn copy_broadcast(edit: &mut Record, alloc: &mut Alloc, b: u32) -> Option<u32> {
    let j = bt_row(edit, b)?;
    let new = alloc.broadcast;
    alloc.broadcast += 1;
    let mut row = edit.rows(BROADCAST)[j].clone();
    set_int(&mut row, "entry", new as i64);
    edit.rows_mut(BROADCAST).push(row);
    if let Some(l) = edit.rows(BROADCAST_LOCALES).iter().find(|r| int(r, "entry") == b as i64) {
        let mut l = l.clone();
        set_int(&mut l, "entry", new as i64);
        edit.rows_mut(BROADCAST_LOCALES).push(l);
    }
    Some(new)
}

/// Broadcast text `b`'s rows go when nothing shows it any more (here or elsewhere).
fn drop_if_unused(edit: &mut Record, info: &GossipInfo, b: u32) {
    if b == 0 || refs_here(edit, b) > 0 || info.broadcast_others.get(&b).copied().unwrap_or(0) > 0 {
        return;
    }
    edit.rows_mut(BROADCAST).retain(|r| int(r, "entry") != b as i64);
    edit.rows_mut(BROADCAST_LOCALES).retain(|r| int(r, "entry") != b as i64);
}

/// A greeting: a new `npc_text` with one new broadcast text, shown by this menu.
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

/// A broadcast text's words: the text (as many lines as it needs), the female players' text
/// when it differs, and a note when it's used elsewhere. Returns a new id when "Make its own
/// copy" made one (the caller points at it).
fn words(
    ui: &mut egui::Ui,
    edit: &mut Record,
    info: &GossipInfo,
    alloc: &mut Alloc,
    b: u32,
) -> Option<u32> {
    let Some(j) = bt_row(edit, b) else {
        ui.colored_label(BAD, format!("Text {b} is missing from broadcast_text"));
        return None;
    };
    let shared = others(edit, info, b);
    let mut copy = false;
    ui.horizontal(|ui| {
        ui.label(egui::RichText::new(format!("text {b}")).weak().small());
        copy_icon(ui, ("broadcast", b), b.to_string());
        if shared > 0 {
            ui.colored_label(
                WARN,
                if shared == 1 {
                    "also used in 1 other place".to_string()
                } else {
                    format!("also used in {shared} other places")
                },
            );
            crate::help::mark(
                ui,
                "These words are also used elsewhere (other menus, scripts' lines): an edit changes \
                 them there too. Make its own copy gives this place the same words under a new id.",
            );
            if ui
                .small_button("Make its own copy")
                .on_hover_text("The same words under a new id, used only here")
                .clicked()
            {
                copy = true;
            }
        }
    });
    let row = &mut edit.rows_mut(BROADCAST)[j];
    let male = text(row, "male_text");
    let female = text(row, "female_text");
    // Female text the same as the male (or none): it follows the male text.
    let same = female.is_empty() || female == male;
    if fields::area(ui, row, "male_text", 1) && same && !female.is_empty() {
        let m = text(row, "male_text");
        set_text(row, "female_text", &m);
    }
    let key = egui::Id::new(("forge_gossip_female", b));
    let asked = ui.data(|d| d.get_temp::<bool>(key)).unwrap_or(false);
    if !same || asked {
        ui.label(egui::RichText::new("For female players:").weak());
        fields::area(ui, row, "female_text", 1);
    } else if ui
        .small_button("+ Add words for female players")
        .on_hover_text("Some lines change with the player's gender (\"sir\" / \"madam\")")
        .clicked()
    {
        set_text(row, "female_text", &male);
        ui.data_mut(|d| d.insert_temp(key, true));
    }
    if copy {
        copy_broadcast(edit, alloc, b)
    } else {
        None
    }
}

fn section(ui: &mut egui::Ui, title: &str, help: &str) {
    crate::help::title(ui, title, help);
}

/// The options table's column headings and what each means.
const OPTION_HEADER: &[crate::listbox::Col] = &[
    ("Icon", "The small picture before the line (a speech bubble, a bag, a book …)."),
    (
        "Text",
        "The line the player clicks. \"text N\" under it: its words are broadcast text N, edited \
         in place.",
    ),
    (
        "Does",
        "What clicking it does: talk (then opens another menu, closes the window, or stays), or \
         one of the creature's services (vendor, trainer, flight master …). Picking one sets the \
         service it needs and its usual icon. \"marks map point\": puts a flag on the player's map \
         (points_of_interest); \"runs script N\": a gossip_scripts id (steps on hover).",
    ),
    (
        "Shown only if",
        "\"it's a …\": the creature needs that service (Interactions › NPC flags) for the line to show. \
         Condition: a conditions id that must hold too; 0 = none (conditions are edited elsewhere).",
    ),
];

fn condition_label(ui: &mut egui::Ui, info: &GossipInfo, c: i64) {
    if c == 0 {
        return;
    }
    match info.conditions.get(&(c as u32)) {
        Some(d) => {
            ui.label(egui::RichText::new(d).weak());
        }
        None => {
            ui.label(egui::RichText::new("(described after Save)").weak());
        }
    }
}

fn script_label(ui: &mut egui::Ui, info: &GossipInfo, s: i64, what: &str) {
    if s == 0 {
        return;
    }
    let steps = info.scripts.get(&(s as u32));
    let hover = match steps {
        Some(v) => v.join("\n"),
        None => "No steps found".into(),
    };
    ui.label(egui::RichText::new(format!("{what} script {s}")).weak())
        .on_hover_text(format!("gossip_scripts (read only):\n{hover}"));
}

// ---------------------------------------------------------------------------------------------
// Greeting.

fn greetings(ui: &mut egui::Ui, edit: &mut Record, id: u32, info: &GossipInfo, alloc: &mut Alloc) {
    section(
        ui,
        "Greeting",
        "What it says first when a player talks to it. With several greeting texts, the one whose \
         condition holds is shown (the highest condition id wins), else the default one (condition \
         0). A greeting with several variants shows one of them, picked by their chances.",
    );
    let mut remove = None;
    let n = edit.rows(MENU).len();
    for i in 0..n {
        let (t, cond, script) = {
            let r = &edit.rows(MENU)[i];
            (int(r, "text_id").max(0) as u32, int(r, "condition_id"), int(r, "script_id"))
        };
        egui::Frame::group(ui.style()).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.push_id(("greeting", i), |ui| {
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new(format!("Greeting {t}")).strong());
                    copy_icon(ui, ("npc_text", t), t.to_string());
                    ui.label(if cond == 0 { "· shown by default; condition" } else { "· shown when condition" });
                    let row = &mut edit.rows_mut(MENU)[i];
                    fields::number(ui, row, "condition_id", (0, 16_777_215));
                    condition_label(ui, info, cond);
                    script_label(ui, info, script, "· starts");
                    crate::help::mark(
                        ui,
                        "Condition: a conditions id that must hold for this greeting to show; 0 = the \
                         default one. Conditions are edited elsewhere. \"starts script N\": a \
                         gossip_scripts id run when it shows (steps on hover, read only).",
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.small_button("🗑").on_hover_text("Remove this greeting").clicked() {
                            remove = Some(i);
                        }
                    });
                });
                // Shown by other menus too.
                if let Some(menus) = info.text_others.get(&t).filter(|m| !m.is_empty()) {
                    let still = edit.rows(MENU).get(i).is_some_and(|r| int(r, "text_id") == t as i64);
                    ui.horizontal_wrapped(|ui| {
                        let list: Vec<String> = menus.iter().take(8).map(u32::to_string).collect();
                        ui.colored_label(WARN, format!("also shown by menu {}", list.join(", ")));
                        crate::help::mark(
                            ui,
                            "Other menus show this greeting too: an edit to its words changes them \
                             there as well. Make its own copy gives this menu the same greeting under \
                             a new id.",
                        );
                        if still
                            && ui
                                .small_button("Make its own copy")
                                .on_hover_text("This greeting under a new id, shown only here")
                                .clicked()
                        {
                            if let Some(k) = text_row(edit, t) {
                                let mut copy = edit.rows(NPC_TEXT)[k].clone();
                                let new = alloc.text;
                                alloc.text += 1;
                                set_int(&mut copy, "ID", new as i64);
                                edit.rows_mut(NPC_TEXT).push(copy);
                                set_int(&mut edit.rows_mut(MENU)[i], "text_id", new as i64);
                            }
                        }
                    });
                }
                variants(ui, edit, info, alloc, t);
            });
        });
        ui.add_space(4.0);
    }
    if let Some(i) = remove {
        let t = int(&edit.rows(MENU)[i], "text_id");
        edit.rows_mut(MENU).remove(i);
        let shown_elsewhere = info.text_others.get(&(t as u32)).is_some_and(|m| !m.is_empty())
            || edit.rows(MENU).iter().any(|r| int(r, "text_id") == t);
        if !shown_elsewhere {
            if let Some(k) = text_row(edit, t as u32) {
                let nt = edit.rows_mut(NPC_TEXT).remove(k);
                for s in 0..8 {
                    drop_if_unused(edit, info, int(&nt, &format!("BroadcastTextID{s}")).max(0) as u32);
                }
            }
        }
    }
    if ui
        .small_button("+ Add greeting text")
        .on_hover_text("Another text, shown when its condition holds (set it after adding)")
        .clicked()
    {
        add_greeting(edit, id, alloc, "");
    }
}

/// A greeting's variants (up to 8; the game picks one by chance).
fn variants(ui: &mut egui::Ui, edit: &mut Record, info: &GossipInfo, alloc: &mut Alloc, t: u32) {
    let Some(k) = text_row(edit, t) else {
        ui.colored_label(BAD, format!("Greeting {t} is missing from npc_text"));
        return;
    };
    let slots: Vec<usize> = (0..8)
        .filter(|s| int(&edit.rows(NPC_TEXT)[k], &format!("BroadcastTextID{s}")) != 0)
        .collect();
    let many = slots.len() > 1;
    let mut remove = None;
    for (n, &s) in slots.iter().enumerate() {
        let id_col = format!("BroadcastTextID{s}");
        let p_col = format!("Probability{s}");
        let b = int(&edit.rows(NPC_TEXT)[k], &id_col).max(0) as u32;
        ui.push_id(("variant", s), |ui| {
            if many {
                if n > 0 {
                    ui.separator();
                }
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new(format!("Variant {}", n + 1)).strong());
                    ui.label("chance");
                    crate::help::mark(
                        ui,
                        "How likely this variant is to be the one shown, against the others' \
                         chances.",
                    );
                    let row = &mut edit.rows_mut(NPC_TEXT)[k];
                    let mut p = float(row, &p_col);
                    let r = ui.add(egui::DragValue::new(&mut p).range(0.0..=100.0).speed(0.1));
                    crate::tabbing::field(ui, &r);
                    if r.changed() {
                        set_float(row, &p_col, p);
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.small_button("🗑").on_hover_text("Remove this variant").clicked() {
                            remove = Some((s, b));
                        }
                    });
                });
            }
            if let Some(new) = words(ui, edit, info, alloc, b) {
                set_int(&mut edit.rows_mut(NPC_TEXT)[k], &id_col, new as i64);
            }
        });
    }
    if let Some((s, b)) = remove {
        let row = &mut edit.rows_mut(NPC_TEXT)[k];
        set_int(row, &format!("BroadcastTextID{s}"), 0);
        set_float(row, &format!("Probability{s}"), 0.0);
        drop_if_unused(edit, info, b);
    }
    let free = (0..8).find(|s| int(&edit.rows(NPC_TEXT)[k], &format!("BroadcastTextID{s}")) == 0);
    if let Some(s) = free {
        if ui
            .small_button("+ Add variant")
            .on_hover_text("Other words for the same greeting; the game picks one by chance")
            .clicked()
        {
            if let Some(b) = new_broadcast(edit, alloc, "") {
                let row = &mut edit.rows_mut(NPC_TEXT)[k];
                set_int(row, &format!("BroadcastTextID{s}"), b as i64);
                set_float(row, &format!("Probability{s}"), 1.0);
            }
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Options.

fn options(
    ui: &mut egui::Ui,
    edit: &mut Record,
    id: u32,
    info: &GossipInfo,
    alloc: &mut Alloc,
    open: &mut Option<u32>,
) {
    let n = edit.rows(OPTIONS).len();
    let mut remove = None;
    let mut add = false;
    let out = crate::listbox::list_box(
        ui,
        ("gossip_options", id),
        "Options",
        "The lines a player can click, in this order. Each shows only when the creature has the \
         service it needs (and its condition holds). + adds one that closes the window; - removes \
         the picked one.",
        |_| {},
        OPTION_HEADER,
        1,
        n,
        |c, i| option_row(c, edit, i, info, alloc, open),
        crate::listbox::Plus::Button,
    );
    remove = remove.or(out.remove);
    add |= out.add;
    if let Some(i) = remove {
        let row = edit.rows_mut(OPTIONS).remove(i);
        let oid = int(&row, "id");
        edit.rows_mut(OPTION_LOCALES).retain(|r| int(r, "id") != oid);
        drop_if_unused(edit, info, int(&row, "option_broadcast_text").max(0) as u32);
        drop_if_unused(edit, info, int(&row, "box_broadcast_text").max(0) as u32);
    }
    if add {
        add_option(edit, id, "");
    }
}

fn option_row(
    c: &mut crate::table::Cells,
    edit: &mut Record,
    i: usize,
    info: &GossipInfo,
    alloc: &mut Alloc,
    open: &mut Option<u32>,
) {
    let b = int(&edit.rows(OPTIONS)[i], "option_broadcast_text").max(0) as u32;
    // Icon.
    c.cell(|ui| {
        let row = &mut edit.rows_mut(OPTIONS)[i];
        let opts: Vec<(i64, String)> = ICONS.iter().map(|(v, n)| (*v, n.to_string())).collect();
        fields::choice(ui, &format!("gossip_icon{i}"), row, "option_icon", &opts);
    });
    // Text: its broadcast text (edited in place), or its own words.
    c.cell(|ui| ui.vertical(|ui| {
        let text_w = ui.available_width();
        if b != 0 {
            match bt_row(edit, b) {
                Some(j) => {
                    let row = &mut edit.rows_mut(BROADCAST)[j];
                    let (male, female) = (text(row, "male_text"), text(row, "female_text"));
                    if fields::line(ui, row, "male_text", text_w) && female == male {
                        let m = text(row, "male_text");
                        set_text(row, "female_text", &m);
                    }
                    let shared = others(edit, info, b);
                    ui.horizontal(|ui| {
                        ui.label(egui::RichText::new(format!("text {b}")).weak().small());
                        if shared > 0 {
                            ui.colored_label(WARN, format!("used in {shared} other places"));
                            crate::help::mark(
                                ui,
                                "These words are also used elsewhere: an edit changes them there \
                                 too. Make its own copy gives this option the same words under a \
                                 new id.",
                            );
                            if ui.small_button("Make its own copy").clicked() {
                                if let Some(new) = copy_broadcast(edit, alloc, b) {
                                    set_int(
                                        &mut edit.rows_mut(OPTIONS)[i],
                                        "option_broadcast_text",
                                        new as i64,
                                    );
                                }
                            }
                        }
                    });
                }
                None => {
                    ui.colored_label(BAD, format!("text {b} is missing"));
                }
            }
        } else {
            fields::line(ui, &mut edit.rows_mut(OPTIONS)[i], "option_text", text_w);
        }
    }));
    // Does.
    c.cell(|ui| ui.vertical(|ui| {
        let row = &mut edit.rows_mut(OPTIONS)[i];
        let kind = int(row, "option_id");
        let shown = ACTIONS
            .iter()
            .find(|a| a.0 == kind)
            .map_or_else(|| format!("type {kind}"), |a| a.1.to_string());
        let mut pick = None;
        egui::ComboBox::from_id_salt(("gossip_does", i))
            .selected_text(shown)
            .height(360.0)
            .show_ui(ui, |ui| {
                for a in ACTIONS {
                    if ui.selectable_label(a.0 == kind, a.1).clicked() && a.0 != kind {
                        pick = Some(*a);
                    }
                }
            });
        if let Some((k, _, flag, icon)) = pick {
            set_int(row, "option_id", k);
            set_int(row, "npc_option_npcflag", flag);
            set_int(row, "option_icon", icon);
            if k != 1 && int(row, "action_menu_id") < 0 {
                set_int(row, "action_menu_id", 0);
            }
        }
        if int(row, "option_id") == 1 {
            let m = int(row, "action_menu_id");
            let then = if m > 0 { 0 } else if m < 0 { 1 } else { 2 };
            let names = ["then opens menu", "then closes the window", "then stays on this menu"];
            let mut next = then;
            egui::ComboBox::from_id_salt(("gossip_then", i))
                .selected_text(names[then])
                .show_ui(ui, |ui| {
                    for (k, n) in names.iter().enumerate() {
                        ui.selectable_value(&mut next, k, *n);
                    }
                });
            if next != then {
                set_int(row, "action_menu_id", [1, -1, 0][next]);
            }
            if int(row, "action_menu_id") > 0 {
                ui.horizontal(|ui| {
                    fields::number(ui, row, "action_menu_id", (1, 8_388_607));
                    let m = int(row, "action_menu_id") as u32;
                    if ui
                        .small_button("⏵")
                        .on_hover_text(format!("Step into menu {m} (⏴ Back returns here)"))
                        .clicked()
                    {
                        *open = Some(m);
                    }
                });
            }
        }
        let poi = int(row, "action_poi_id");
        if poi != 0 {
            let name = info.poi.get(&(poi as u32)).cloned().unwrap_or_default();
            ui.label(egui::RichText::new(format!("marks map point {poi} {name}")).weak());
        }
        script_label(ui, info, int(row, "action_script_id"), "runs");
    }));
    // Shown only if.
    c.cell(|ui| ui.vertical(|ui| {
        let row = &mut edit.rows_mut(OPTIONS)[i];
        let flag = int(row, "npc_option_npcflag");
        let names: Vec<&str> = crate::creature_editor::NPC_FLAGS
            .iter()
            .filter(|(_, bit, _)| flag & bit != 0)
            .map(|(_, _, n)| *n)
            .collect();
        if !names.is_empty() {
            ui.label(egui::RichText::new(format!("it's a {}", names.join(" or "))).weak());
        }
        ui.horizontal(|ui| {
            ui.label("condition");
            fields::number(ui, row, "condition_id", (0, 16_777_215));
        });
        condition_label(ui, info, int(row, "condition_id"));
    }));
}

// ---------------------------------------------------------------------------------------------
// Translations.

fn translations(ui: &mut egui::Ui, edit: &mut Record, locale: &mut usize) {
    ui.add_space(10.0);
    egui::CollapsingHeader::new(egui::RichText::new("Translations").strong().size(15.0))
        .id_salt("forge_gossip_translations")
        .default_open(false)
        .show(ui, |ui| {
            let locales = crate::quest_editor::LOCALES;
            *locale = (*locale).min(locales.len() - 1);
            let (n, name) = locales[*locale];
            ui.horizontal(|ui| {
                egui::ComboBox::from_id_salt("forge_gossip_locale")
                    .selected_text(name)
                    .show_ui(ui, |ui| {
                        for (i, (_, l)) in locales.iter().enumerate() {
                            ui.selectable_value(locale, i, *l);
                        }
                    });
                crate::help::mark(
                    ui,
                    "Each English text (greetings and options) with a box for its words in this \
                     language; empty = players of it see the English.",
                );
            });
            // Broadcast texts (greetings, most options).
            for b in lists::broadcast_ids(edit) {
                let english = bt_row(edit, b)
                    .map(|j| text(&edit.rows(BROADCAST)[j], "male_text"))
                    .unwrap_or_default();
                translation(
                    ui,
                    edit,
                    BROADCAST_LOCALES,
                    &[("entry", b as i64)],
                    &format!("male_text_loc{n}"),
                    &english,
                    ("bt", b),
                );
            }
            // Options with their own words.
            let plain: Vec<(i64, i64, String)> = edit
                .rows(OPTIONS)
                .iter()
                .filter(|r| int(r, "option_broadcast_text") == 0)
                .map(|r| (int(r, "menu_id"), int(r, "id"), text(r, "option_text")))
                .collect();
            for (menu, oid, english) in plain {
                translation(
                    ui,
                    edit,
                    OPTION_LOCALES,
                    &[("menu_id", menu), ("id", oid)],
                    &format!("option_text_loc{n}"),
                    &english,
                    ("opt", oid as u32),
                );
            }
        });
}

/// One text's translation: the English weak above, the box below (its locales row is made when
/// typed in).
fn translation(
    ui: &mut egui::Ui,
    edit: &mut Record,
    table: &str,
    key: &[(&str, i64)],
    column: &str,
    english: &str,
    salt: (&str, u32),
) {
    if !edit.defaults.contains_key(table) {
        return;
    }
    ui.add_space(6.0);
    ui.label(egui::RichText::new(english).weak());
    let found = edit
        .rows(table)
        .iter()
        .position(|r| key.iter().all(|(c, v)| int(r, c) == *v));
    ui.push_id(salt, |ui| match found {
        Some(j) => {
            fields::area(ui, &mut edit.rows_mut(table)[j], column, 1);
        }
        None => {
            let Some(mut row) = edit.new_row(table, key) else { return };
            if fields::area(ui, &mut row, column, 1) {
                edit.rows_mut(table).push(row);
            }
        }
    });
}
