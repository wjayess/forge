//! A list's rows as the editors draw them in place ([`crate::creature_drops`]): loot (items,
//! groups, shared drop lists), weapon sets, vendor items and trainer spells, each in a list box
//! (a row per item, a header over each column). Nothing is dragged: vendor items move with ⏶ ⏷.
//! (The separate list editor window is gone: every list is edited inside its owner's editor.)

use std::collections::HashMap;

use bevy_egui::egui;

use crate::catalog::{Catalogs, Lookup};
use crate::copy::copy_icon;
use crate::fields;
use crate::history::Row;
use crate::lists::{self, ListKind, ListRecord, User};
use crate::record::{self, float, int, set_float, set_int, Record};

const BAD: egui::Color32 = egui::Color32::from_rgb(240, 120, 100);

/// The editor a list belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Owner {
    #[default]
    Creature,
    Object,
    Item,
}


/// Names the rows show.
pub(crate) struct Names<'a> {
    pub(crate) items: &'a Lookup,
    /// An item an ✏ asked to open in the item editor.
    pub(crate) open_item: &'a std::cell::Cell<Option<u32>>,
    pub(crate) cat: &'a Catalogs,
    pub(crate) refs: &'a HashMap<u32, lists::RefItems>,
    /// The names forge gives shared lists.
    pub(crate) list_names: &'a HashMap<(String, u32), String>,
    /// Blizzard's usual loot chances (Suggest), once read.
    pub(crate) loot: Option<&'a crate::loot_suggest::LootStats>,
    /// The rank of the creatures dropping this list (None: not a creature's kill loot).
    pub(crate) rank: Option<u8>,
}

/// A name for a shared drop list from who uses it: "Riverpaw Gnoll drops".
pub(crate) fn suggested_name(l: &ListRecord) -> String {
    l.users
        .iter()
        .find_map(|u| match u {
            User::Creature(_, n) | User::Object(_, n) | User::Item(_, n) => Some(format!("{n} drops")),
            _ => None,
        })
        .unwrap_or_default()
}

/// "✏ Name": a box to name (or rename) a shared drop list; returns the name to save.
pub(crate) fn name_button(
    ui: &mut egui::Ui,
    edit: &mut String,
    names: &HashMap<(String, u32), String>,
    id: u32,
    suggest: &str,
) -> Option<(u32, String)> {
    let now = names.get(&(lists::REFERENCE.key.to_string(), id)).cloned();
    let mut out = None;
    let r = ui.menu_button(if now.is_some() { "Rename…" } else { "Name…" }, |ui| {
        ui.label("A name for this shared drop list (only forge shows it):");
        let hint = if suggest.is_empty() { "Murloc drops" } else { suggest };
        let r = ui.add(egui::TextEdit::singleline(edit).hint_text(hint).desired_width(260.0));
        r.request_focus();
        ui.horizontal(|ui| {
            let typed = edit.trim().to_string();
            let name = if typed.is_empty() { suggest.to_string() } else { typed };
            if ui
                .add_enabled(!name.is_empty(), egui::Button::new("Save name"))
                .clicked()
                || (r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) && !name.is_empty())
            {
                out = Some((id, name));
                edit.clear();
                ui.close();
            }
            if now.is_some() && ui.button("No name").on_hover_text("Call it by its number again").clicked() {
                out = Some((id, String::new()));
                edit.clear();
                ui.close();
            }
        });
    });
    r.response.on_hover_text("Give it a name forge shows instead of its number");
    out
}

impl Names<'_> {
    /// ✏ beside an item: opens it in the item editor (unsaved changes here ask first).
    fn item_pencil(&self, ui: &mut egui::Ui, entry: i64) {
        if fields::open_item(ui, entry, self.items) {
            self.open_item.set(Some(entry as u32));
        }
    }
}

fn trim(x: f64) -> String {
    let s = format!("{x:.3}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

/// The empty row, if any (one at a time).
fn has_empty(kind: &ListKind, rows: &[Row]) -> bool {
    lists::blocker(kind, rows).is_some_and(|b| b.starts_with("Pick"))
}

// ---------------------------------------------------------------------------------------------
// Loot.

#[allow(clippy::too_many_arguments)]
pub(crate) fn loot(
    ui: &mut egui::Ui,
    edit: &mut Record,
    kind: &ListKind,
    id: u32,
    n: &Names,
    refs: Option<&Vec<lists::ListSummary>>,
    ref_search: &mut String,
    open: &mut Option<u32>,
    open_refs: &[u32],
    title: &str,
    header: impl FnOnce(&mut egui::Ui),
) {
    let empty = has_empty(kind, edit.rows(kind.table));
    let template = edit.new_row(kind.table, &[]);
    let rows = edit.rows_mut(kind.table);
    let is_ref = |r: &Row| int(r, "mincountOrRef") < 0;
    let mut groups: Vec<i64> = rows.iter().filter(|r| !is_ref(r)).map(|r| int(r, "groupid")).collect();
    groups.sort();
    groups.dedup();
    let next_group = groups.iter().max().copied().unwrap_or(0) + 1;
    let mut add_to: Option<i64> = None;
    let mut add_ref = None;
    let in_use: Vec<i64> = rows.iter().map(|r| int(r, "mincountOrRef")).filter(|m| *m < 0).collect();
    let mut plus = |ui: &mut egui::Ui| {
        if ui.button("Item").on_hover_text("Drops on its own chance").clicked() {
            add_to = Some(0);
            ui.close();
        }
        for &g in groups.iter().filter(|g| **g > 0) {
            if ui
                .button(format!("Item in group {g}"))
                .on_hover_text("Exactly one item of a group drops")
                .clicked()
            {
                add_to = Some(g);
                ui.close();
            }
        }
        if next_group <= 255
            && ui
                .button("Item in a new group")
                .on_hover_text("A set of items of which exactly one drops (a boss's weapons, say)")
                .clicked()
        {
            add_to = Some(next_group);
            ui.close();
        }
        ui.menu_button("Shared drop list", |ui| {
            let r = ui.add(
                egui::TextEdit::singleline(ref_search)
                    .hint_text("Name, id or a table using it")
                    .desired_width(280.0),
            );
            r.request_focus();
            let Some(all) = refs else {
                ui.label("Reading the lists…");
                return;
            };
            let q = ref_search.trim().to_lowercase();
            let number = q.parse::<u32>().ok();
            fields::scroll().max_height(300.0).show(ui, |ui| {
                let mut shown = 0;
                for s in all.iter() {
                    let named = n
                        .list_names
                        .get(&(lists::REFERENCE.key.to_string(), s.id))
                        .is_some_and(|x| x.to_lowercase().contains(&q));
                    if !(q.is_empty() || Some(s.id) == number || s.names_lc.contains(&q) || named) {
                        continue;
                    }
                    let taken = in_use.contains(&-(s.id as i64));
                    let text = match n.list_names.get(&(lists::REFERENCE.key.to_string(), s.id)) {
                        Some(name) => format!("{name} ({}) · {} items · used by {}", s.id, s.rows, s.users),
                        None => format!("{} · {} items · used by {}", s.id, s.rows, s.users),
                    };
                    if ui
                        .add_enabled(!taken, egui::Button::new(text))
                        .on_disabled_hover_text("Already in this table")
                        .clicked()
                    {
                        add_ref = Some(s.id);
                        ui.close();
                    }
                    shown += 1;
                    if shown >= 60 {
                        break;
                    }
                }
            });
        })
        .response
        .on_hover_text("Roll a list other tables share (world drops, a set of recipes …)");
    };
    let count = rows.len();
    // The item column takes what the others leave ([`crate::table`]): a long name ends in "…".
    let out = crate::listbox::list_box(
        ui,
        ("loot", kind.key),
        title,
        loot_help(kind),
        header,
        &LOOT_COLUMNS,
        0,
        count,
        |c, i| {
            let row = &mut rows[i];
            if is_ref(row) {
                let rid = (-int(row, "mincountOrRef")) as u32;
                c.cell(|ui| {
                    let shown = open_refs.contains(&rid);
                    if ui
                        .small_button(if shown { "⏷" } else { "⏵" })
                        .on_hover_text(if shown { "Hide its items" } else { "Show and edit its items, under this box" })
                        .clicked()
                    {
                        *open = Some(rid);
                    }
                    let title = lists::list_title(n.list_names, &lists::REFERENCE, rid);
                    let w = (ui.available_width() - 90.0).max(40.0);
                    let cut = fields::cut_off(ui, &title, w);
                    let r = ui.scope(|ui| {
                        ui.set_max_width(w);
                        ui.add(egui::Label::new(title.as_str()).truncate())
                    });
                    if cut {
                        r.inner.on_hover_text(title.as_str());
                    }
                    copy_icon(ui, ("forge_list_ref", rid), rid.to_string());
                    let items = n.refs.get(&rid);
                    let count = items.map_or(0, Vec::len);
                    let lines: Vec<String> = items
                        .into_iter()
                        .flatten()
                        .take(30)
                        .map(|(item, chance)| {
                            let name = n.items.name(*item).unwrap_or("?");
                            format!("{name} ({item}): {}%", trim(chance.abs()))
                        })
                        .collect();
                    let more = if count > 30 { format!("\n… and {} more", count - 30) } else { String::new() };
                    ui.label(egui::RichText::new(format!("{count} items")).weak())
                        .on_hover_text(if count == 0 {
                            "Its items show after Save".to_string()
                        } else {
                            format!("{}{more}", lines.join("\n"))
                        });
                });
                c.cell(|ui| chance_cell(ui, row, false));
                c.skip();
                c.cell(|ui| {
                    ui.label("×");
                    fields::number(ui, row, "maxcount", (1, 255));
                });
                c.cell(|ui| group_cell(ui, row));
            } else {
                let before = int(row, "item");
                c.cell(|ui| item_cell(ui, row, n, i));
                let grouped = int(row, "groupid") > 0;
                let item = int(row, "item").max(0) as u32;
                let suggestion = n.loot.and_then(|l| l.suggest(item, n.rank, grouped));
                // A new row's item just picked: it starts at the suggested chance.
                if before == 0 && item != 0 {
                    if let Some(s) = &suggestion {
                        let quest = float(row, "ChanceOrQuestChance") < 0.0;
                        set_float(row, "ChanceOrQuestChance", if quest { -s.chance } else { s.chance });
                    }
                }
                c.cell(|ui| {
                    chance_cell(ui, row, true);
                    suggest_button(ui, row, suggestion.as_ref(), n.loot.is_some(), item);
                });
                c.cell(|ui| {
                    let ch = float(row, "ChanceOrQuestChance");
                    let mut quest = ch < 0.0;
                    if ui.checkbox(&mut quest, "").changed() {
                        set_float(row, "ChanceOrQuestChance", if quest { -ch.abs() } else { ch.abs() });
                    }
                });
                c.cell(|ui| {
                    fields::number(ui, row, "mincountOrRef", (1, 255));
                    ui.label("–");
                    fields::number(ui, row, "maxcount", (1, 255));
                });
                if int(row, "maxcount") < int(row, "mincountOrRef") {
                    let m = int(row, "mincountOrRef");
                    set_int(row, "maxcount", m);
                }
                c.cell(|ui| group_cell(ui, row));
            }
        },
        if empty {
            crate::listbox::Plus::Off("Pick the item in the empty row first")
        } else {
            crate::listbox::Plus::Menu(&mut plus)
        },
    );
    // Each group: exactly one of its items drops; past 100% the later ones never do.
    for &g in groups.iter().filter(|g| **g > 0) {
        let sum: f64 = rows
            .iter()
            .filter(|r| !is_ref(r) && int(r, "groupid") == g)
            .map(|r| float(r, "ChanceOrQuestChance").abs())
            .sum();
        if sum > 100.0 + 1e-6 {
            ui.colored_label(
                BAD,
                format!("Group {g}: chances add to {}%; past 100% the later ones never drop", trim(sum)),
            );
        } else {
            ui.label(egui::RichText::new(format!("Group {g}: chances add to {}%", trim(sum))).weak());
        }
    }
    if let Some(i) = out.remove {
        rows.remove(i);
    }
    if let Some(g) = add_to {
        let chance = if g == 0 { 100 } else { 0 };
        if let Some(mut row) = new_row(
            &template,
            &[("entry", id as i64), ("mincountOrRef", 1), ("maxcount", 1), ("groupid", g)],
        ) {
            set_float(&mut row, "ChanceOrQuestChance", chance as f64);
            rows.push(row);
        }
    }
    if let Some(r) = add_ref {
        if let Some(mut row) = new_row(
            &template,
            &[("entry", id as i64), ("item", r as i64), ("mincountOrRef", -(r as i64)), ("maxcount", 1), ("groupid", 0)],
        ) {
            set_float(&mut row, "ChanceOrQuestChance", 100.0);
            rows.push(row);
        }
    }
}

/// A loot box's columns and what each means.
const LOOT_COLUMNS: [crate::listbox::Col; 5] = [
    ("Item", "The item that drops (✏ opens it in the item editor). A shared drop list's row rolls that whole list instead (✏ opens it; its items show on hover)."),
    ("Chance", "Its chance to drop, in percent, rolled on its own for each kill or opening. In a group: its share of the group's one drop (0 = an equal share of what the others leave). Suggest puts in what Blizzard's loot usually gives an item like it (hover it for where the number comes from)."),
    ("Quest", "On: it only drops for players on a quest that needs it (and only while they still need some)."),
    ("Count", "How many drop at once: a random number in this range. For a shared drop list: how many times the list is rolled."),
    ("Group", "0 = it drops on its own chance. 1 and up: exactly one item of that group drops each time (picked by the group's chances); past 100% the later ones never drop. + makes a new group."),
];

/// What a loot list is, behind its box's ?.
pub(crate) fn loot_help(kind: &ListKind) -> &'static str {
    match kind.key {
        k if k == lists::LOOT.key => "What it drops when killed (creature_loot_template). Custom = a list only it uses; Same as … = another creature's list, shared (a change then asks whether it's for all of them or just this one). A shared list can also be opened in the list editor.",
        k if k == lists::PICKPOCKET.key => "What a rogue can pickpocket from it (pickpocketing_loot_template). Custom = its own list; Same as … = another creature's, shared.",
        k if k == lists::SKINNING.key => "What skinning (or mining, herbalism or engineering, by its type) its corpse gives (skinning_loot_template). Custom = its own list; Same as … = another creature's, shared.",
        k if k == lists::GO_LOOT.key => "What opening it gives (gameobject_loot_template): a chest's, a node's or a fishing pool's contents. Custom = its own list; Same as … = another object's, shared.",
        k if k == lists::ITEM_LOOT.key => "What a player gets when opening it (item_loot_template, kept under the item's own id): a bag of goodies, a lockbox, a clam. It needs \"Can be opened\" (General › Flags) or a lock.",
        k if k == lists::DISENCHANT.key => "What disenchanting it gives (disenchant_loot_template). Usually shared by every item of a quality and level band. Custom = its own table; Same as … = another item's, shared. 0 = it can't be disenchanted.",
        k if k == lists::REFERENCE.key => "A shared drop list (reference_loot_template): a set of items other loot lists roll as one row, so many creatures can drop the same things (the world drops of a level band, say).",
        _ => "The items in this loot list.",
    }
}

/// A new row from the table's template with these values set.
fn new_row(template: &Option<Row>, set: &[(&str, i64)]) -> Option<Row> {
    let mut row = template.clone()?;
    for (c, v) in set {
        set_int(&mut row, c, *v);
    }
    Some(row)
}

/// An item cell: the item (🔍, 📋, its name cut to the room left), then what's rarely set
/// (patches, condition).
fn item_cell(ui: &mut egui::Ui, row: &mut Row, n: &Names, i: usize) {
    ui.vertical(|ui| {
        ui.horizontal(|ui| {
            fields::id(ui, &format!("list_item{i}"), row, "item", n.items, 1);
            n.item_pencil(ui, int(row, "item"));
        });
        extras(ui, row, "patch_min", "patch_max", (0, 10));
    });
}

/// A chance in percent (a loot row keeps "quest only" as its sign).
fn chance_cell(ui: &mut egui::Ui, row: &mut Row, keep_sign: bool) {
    let c = float(row, "ChanceOrQuestChance");
    let mut a = c.abs();
    let r = ui.add(
        egui::DragValue::new(&mut a)
            .range(0.0..=100.0)
            .speed(0.1)
            .max_decimals(3)
            .suffix(" %"),
    );
    crate::tabbing::field(ui, &r);
    if r.changed() {
        set_float(row, "ChanceOrQuestChance", if keep_sign && c < 0.0 { -a } else { a });
    }
}

/// "Suggest": puts the suggested chance in (keeping "quest only"); its hover says why.
fn suggest_button(
    ui: &mut egui::Ui,
    row: &mut Row,
    s: Option<&crate::loot_suggest::Suggestion>,
    read: bool,
    item: u32,
) {
    let why_not = if item == 0 {
        "Pick the item first"
    } else if !read {
        "Reading Blizzard's loot chances…"
    } else {
        "Nothing like it drops in Blizzard's loot"
    };
    let b = ui.add_enabled(s.is_some(), egui::Button::new("Suggest").small());
    let b = match s {
        Some(s) => b.on_hover_text(format!("{}%: {}", trim(s.chance), s.why)),
        None => b.on_disabled_hover_text(why_not),
    };
    if let (true, Some(s)) = (b.clicked(), s) {
        let quest = float(row, "ChanceOrQuestChance") < 0.0;
        set_float(row, "ChanceOrQuestChance", if quest { -s.chance } else { s.chance });
    }
}

fn group_cell(ui: &mut egui::Ui, row: &mut Row) {
    fields::number(ui, row, "groupid", (0, 255));
}

/// A row's patch (or build) range when it's limited, and its condition (read only).
fn extras(ui: &mut egui::Ui, row: &mut Row, min: &str, max: &str, all: (i64, i64)) {
    let limited = record::get(row, min).is_some() && (int(row, min), int(row, max)) != all;
    let cond = int(row, "condition_id");
    if !limited && cond == 0 {
        return;
    }
    ui.horizontal(|ui| {
        if limited {
            let word = if min.starts_with("build") { "builds" } else { "patches" };
            ui.label(egui::RichText::new(word).weak());
            fields::number(ui, row, min, all);
            ui.label("–");
            fields::number(ui, row, max, all);
        }
        if cond != 0 {
            ui.label(egui::RichText::new(format!("condition {cond}")).weak());
        }
    });
}

// ---------------------------------------------------------------------------------------------
// Equipment.

// ---------------------------------------------------------------------------------------------
// Vendor.

// ---------------------------------------------------------------------------------------------
// Trainer.

// ---------------------------------------------------------------------------------------------
// Vendor and trainer boxes (the creature editor's Sells and Teaches, edited in place).


/// What a vendor or trainer box's rows can add: a blank row, unless one waits for its pick.
fn trade_plus<'a>(empty: bool, what: &'a str) -> crate::listbox::Plus<'a> {
    if empty {
        crate::listbox::Plus::Off(what)
    } else {
        crate::listbox::Plus::Button
    }
}

/// A vendor list as a list box: Item │ Stock │ Restock │ Order. `id` = the list's id (the
/// creature's entry for its own items).
#[allow(clippy::too_many_arguments)]
pub(crate) fn vendor_box(
    ui: &mut egui::Ui,
    edit: &mut Record,
    kind: &ListKind,
    id: u32,
    n: &Names,
    title: &str,
    help: &str,
    header: impl FnOnce(&mut egui::Ui),
) {
    let empty = has_empty(kind, edit.rows(kind.table));
    let template = edit.new_row(kind.table, &[]);
    let rows = edit.rows_mut(kind.table);
    let count = rows.len();
    let mut swap = None;
    const COLUMNS: [crate::listbox::Col; 4] = [
        ("Item", "The item sold (✏ opens it in the item editor). \"patches a–b\" under it: sold only on those content patches; \"condition N\": only while that condition holds."),
        ("Stock", "How many it has; 0 = unlimited."),
        ("Restock", "Seconds until a sold-out limited item comes back."),
        ("Order", "Move it up or down the vendor's window."),
    ];
    let out = crate::listbox::list_box(
        ui,
        ("vendor", kind.key),
        title,
        help,
        header,
        &COLUMNS,
        0,
        count,
        |c, i| {
            let row = &mut rows[i];
            c.cell(|ui| ui.vertical(|ui| {
                ui.horizontal(|ui| {
                    fields::id(ui, &format!("vendor{}{i}", kind.key), row, "item", n.items, 1);
                    n.item_pencil(ui, int(row, "item"));
                });
                extras(ui, row, "patch_min", "patch_max", (0, 10));
            }));
            c.cell(|ui| fields::number(ui, row, "maxcount", (0, 255)));
            c.cell(|ui| {
                if int(row, "maxcount") > 0 {
                    fields::number(ui, row, "incrtime", (0, i64::from(u32::MAX)));
                    ui.label("s");
                } else {
                    ui.label(egui::RichText::new("—").weak());
                }
            });
            c.cell(|ui| {
                if ui.add_enabled(i > 0, egui::Button::new("⏶").small()).on_hover_text("Move up").clicked() {
                    swap = Some((i - 1, i));
                }
                if ui
                    .add_enabled(i + 1 < count, egui::Button::new("⏷").small())
                    .on_hover_text("Move down")
                    .clicked()
                {
                    swap = Some((i, i + 1));
                }
            });
        },
        trade_plus(empty, "Pick the item in the empty row first"),
    );
    if let Some((a, b)) = swap {
        rows.swap(a, b);
    }
    if let Some(i) = out.remove {
        rows.remove(i);
    }
    if swap.is_some() || out.remove.is_some() {
        // Slots follow the order shown.
        for (i, row) in rows.iter_mut().enumerate() {
            if int(row, "slot") != i as i64 {
                set_int(row, "slot", i as i64);
            }
        }
    }
    if out.add {
        if let Some(mut row) = new_row(&template, &[("entry", id as i64)]) {
            let slot = rows.iter().map(|r| int(r, "slot")).max().map_or(0, |m| m + 1);
            set_int(&mut row, "slot", slot);
            rows.push(row);
        }
    }
}

/// A trainer list as a list box: Spell │ Cost │ Level │ Needs skill.
#[allow(clippy::too_many_arguments)]
pub(crate) fn trainer_box(
    ui: &mut egui::Ui,
    edit: &mut Record,
    kind: &ListKind,
    id: u32,
    n: &Names,
    title: &str,
    help: &str,
    header: impl FnOnce(&mut egui::Ui),
) {
    let empty = has_empty(kind, edit.rows(kind.table));
    let template = edit.new_row(kind.table, &[]);
    let rows = edit.rows_mut(kind.table);
    const COLUMNS: [crate::listbox::Col; 4] = [
        ("Spell", "The spell taught. \"builds a–b\" under it: taught only on those client builds; \"condition N\": only while that condition holds."),
        ("Cost", "What the player pays to learn it."),
        ("Level", "The level needed to learn it."),
        ("Needs skill", "A profession or other skill, and how high, needed to learn it; + Add skill adds one."),
    ];
    let out = crate::listbox::list_box(
        ui,
        ("trainer", kind.key),
        title,
        help,
        header,
        &COLUMNS,
        0,
        rows.len(),
        |c, i| {
            let row = &mut rows[i];
            c.cell(|ui| ui.vertical(|ui| {
                fields::id(ui, &format!("spell{}{i}", kind.key), row, "spell", &n.cat.spells, 1);
                extras(ui, row, "build_min", "build_max", (0, 5875));
            }));
            c.cell(|ui| fields::money(ui, row, "spellcost", (0, i64::from(u32::MAX))));
            c.cell(|ui| fields::number(ui, row, "reqlevel", (0, 255)));
            c.cell(|ui| ui.push_id(("trainer_skill", kind.key, i), |ui| {
                let key = egui::Id::new(("forge_trade_skill", kind.key, i));
                let asked = ui.data(|m| m.get_temp::<bool>(key)).unwrap_or(false);
                if int(row, "reqskill") != 0 || asked {
                    ui.vertical(|ui| {
                        fields::id_in(ui, &format!("skill{}{i}", kind.key), row, "reqskill", &n.cat.skills, 1, Some(140.0));
                        ui.horizontal(|ui| {
                            ui.label("at");
                            fields::number(ui, row, "reqskillvalue", (0, 65535));
                        });
                    });
                } else if ui.small_button("+ Add skill").clicked() {
                    ui.data_mut(|m| m.insert_temp(key, true));
                }
            }));
        },
        trade_plus(empty, "Pick the spell in the empty row first"),
    );
    if let Some(i) = out.remove {
        rows.remove(i);
    }
    if out.add {
        if let Some(row) = new_row(&template, &[("entry", id as i64)]) {
            rows.push(row);
        }
    }
}
