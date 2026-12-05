//! The editors' field widgets, editing a row's values in place ([`crate::record`]): numbers
//! (kept in their column's range), text, flag checkboxes, choice lists, and id fields that show
//! the name next to the id, search by name or id (🔍), and copy (📋). Each returns whether it
//! changed the row.

use bevy_egui::egui;

use crate::catalog::Lookup;
use crate::copy::copy_icon;
use crate::history::Row;
use crate::record::{self, float, int, set_float, set_int, set_text, text};

/// A whole number, within `range`.
pub fn number(ui: &mut egui::Ui, row: &mut Row, column: &str, range: (i64, i64)) -> bool {
    let mut v = int(row, column);
    let r = ui.add(egui::DragValue::new(&mut v).range(range.0..=range.1).speed(0.2));
    crate::tabbing::field(ui, &r);
    if r.changed() {
        set_int(row, column, v);
        return true;
    }
    false
}

/// A decimal number.
pub fn decimal(ui: &mut egui::Ui, row: &mut Row, column: &str) -> bool {
    let mut v = float(row, column);
    let r = ui.add(egui::DragValue::new(&mut v).speed(0.1).max_decimals(4));
    crate::tabbing::field(ui, &r);
    if r.changed() {
        set_float(row, column, v);
        return true;
    }
    false
}

/// One line of text.
pub fn line(ui: &mut egui::Ui, row: &mut Row, column: &str, width: f32) -> bool {
    let mut s = text(row, column);
    // Sized, not just "desired": in a grid, a text box shrinks to its column's width from the
    // last frame, which then never grows. Taking the space makes the column follow.
    let h = ui.spacing().interact_size.y;
    let r = ui.add_sized(
        [width, h],
        egui::TextEdit::singleline(&mut s).desired_width(width),
    );
    crate::tabbing::field(ui, &r);
    if r.changed() {
        set_text(row, column, &s);
        return true;
    }
    false
}

/// Several lines of text, as wide as the area it's in. Never put it in a grid's middle
/// column: egui sizes those from the last frame, so the box would stay thin.
pub fn area(ui: &mut egui::Ui, row: &mut Row, column: &str, rows: usize) -> bool {
    let mut s = text(row, column);
    let r = ui.add(
        egui::TextEdit::multiline(&mut s)
            .desired_rows(rows)
            .desired_width(f32::INFINITY),
    );
    crate::tabbing::field(ui, &r);
    if r.changed() {
        set_text(row, column, &s);
        return true;
    }
    false
}

/// The bits that are on, as small tags (click × to take one off), and a ✚ menu of the rest and
/// of `presets` (label, column, whole value). `bits` are (column, bit, name).
pub fn tags(
    ui: &mut egui::Ui,
    salt: &str,
    row: &mut Row,
    bits: &[(&str, i64, &str)],
    presets: &[(&str, &str, i64)],
) -> bool {
    let mut changed = false;
    ui.horizontal_wrapped(|ui| {
        for &(col, bit, name) in bits {
            let v = int(row, col);
            if v & bit != 0
                && ui
                    .add(egui::Button::new(format!("{name} ×")).small())
                    .on_hover_text("Take it off")
                    .clicked()
            {
                set_int(row, col, v & !bit);
                changed = true;
            }
        }
        let off: Vec<(&str, i64, &str)> = bits
            .iter()
            .copied()
            .filter(|(c, b, _)| int(row, c) & b == 0)
            .collect();
        if off.is_empty() && presets.is_empty() {
            return;
        }
        ui.push_id(salt, |ui| {
            ui.menu_button("+", |ui| {
                for &(label, col, value) in presets {
                    if ui.button(label).clicked() {
                        set_int(row, col, value);
                        changed = true;
                        ui.close();
                    }
                }
                if !presets.is_empty() && !off.is_empty() {
                    ui.separator();
                }
                for (col, bit, name) in off {
                    if ui.button(name).clicked() {
                        set_int(row, col, int(row, col) | bit);
                        changed = true;
                        ui.close();
                    }
                }
            });
        });
    });
    changed
}

/// A list of named values (an unlisted value shows as its number).
pub fn choice(
    ui: &mut egui::Ui,
    salt: &str,
    row: &mut Row,
    column: &str,
    options: &[(i64, String)],
) -> bool {
    let mut v = int(row, column);
    let shown = options
        .iter()
        .find(|(o, _)| *o == v)
        .map_or_else(|| v.to_string(), |(_, n)| n.clone());
    let mut changed = false;
    egui::ComboBox::from_id_salt(salt)
        .selected_text(shown)
        .height(320.0)
        .show_ui(ui, |ui| {
            for (o, n) in options {
                if ui.selectable_value(&mut v, *o, n.as_str()).changed() {
                    changed = true;
                }
            }
        });
    if changed {
        set_int(row, column, v);
    }
    changed
}

/// An id field: the number, its name, a 🔍 search and a 📋 copy. `sign` −1 stores the id negated
/// (a gameobject in `ReqCreatureOrGOId`, a quest category in `ZoneOrSort`).
/// The 🔍 menu of an id field: a search box over `lookup` (the exact id first, then names
/// containing the text); returns the id picked this frame.
pub fn id_search(
    ui: &mut egui::Ui,
    salt: &str,
    lookup: &Lookup,
    hint: &str,
    hover: &str,
) -> Option<u32> {
    let mut picked = None;
    let search_id = egui::Id::new(("forge_id_search", salt));
    ui.menu_button("🔍", |ui| {
        let mut q: String = ui.data(|d| d.get_temp(search_id)).unwrap_or_default();
        let r = ui.add(egui::TextEdit::singleline(&mut q).hint_text(hint).desired_width(260.0));
        r.request_focus();
        if lookup.is_empty() {
            ui.label("No names available.");
        }
        scroll().max_height(300.0).show(ui, |ui| {
            for (i, n) in lookup.search(&q, 60) {
                if ui.button(format!("{n}  ·  {i}")).clicked() {
                    picked = Some(i);
                    ui.close();
                }
            }
        });
        ui.data_mut(|d| d.insert_temp(search_id, q));
    })
    .response
    .on_hover_text(hover);
    picked
}

pub fn id(
    ui: &mut egui::Ui,
    salt: &str,
    row: &mut Row,
    column: &str,
    lookup: &Lookup,
    sign: i64,
) -> bool {
    id_in(ui, salt, row, column, lookup, sign, None)
}

/// Room kept after an id's name for what usually follows it (✏, 🎯).
const NAME_RESERVE: f32 = 52.0;

/// [`id`] with its name cut with "…" to `name_w` (in full on hover when cut): a table's column
/// that must fit its box.
pub fn id_in(
    ui: &mut egui::Ui,
    salt: &str,
    row: &mut Row,
    column: &str,
    lookup: &Lookup,
    sign: i64,
    name_w: Option<f32>,
) -> bool {
    // 0 = none (Jacob's rule): shown as stored, with "none" beside it.
    let mut v = int(row, column) * sign;
    let mut changed = false;
    ui.horizontal(|ui| {
        let r = ui.add(
            egui::DragValue::new(&mut v)
                .range(0..=i64::from(i32::MAX))
                .speed(0.0),
        );
        crate::tabbing::field(ui, &r);
        changed |= r.changed();
        if let Some(i) = id_search(ui, salt, lookup, "Name or id", "Search by name or id") {
            v = i as i64;
            changed = true;
        }
        if v <= 0 {
            ui.label(egui::RichText::new("none").weak());
        } else {
            copy_icon(ui, ("id", salt), v.to_string());
            match lookup.name(v as u32) {
                Some(n) => {
                    // Cut with "…" to the room left (keeping some for a ✏ after it), so a long
                    // name never pushes past its cell or row.
                    let w = name_w.unwrap_or_else(|| (ui.available_width() - NAME_RESERVE).max(40.0));
                    let cut = cut_off(ui, n, w);
                    ui.scope(|ui| {
                        ui.set_max_width(w);
                        let r = ui.add(egui::Label::new(egui::RichText::new(n).weak()).truncate());
                        if cut {
                            r.on_hover_text(n);
                        }
                    });
                }
                None if !lookup.is_empty() => {
                    ui.colored_label(egui::Color32::from_rgb(240, 160, 80), "unknown id");
                }
                None => {}
            }
        }
    });
    if changed {
        set_int(row, column, v.max(0) * sign);
    }
    changed
}

/// The editors' header picker for a record with a row per patch: "Patch N ▾", the row the
/// server uses marked. Nothing when there's only one row.
pub fn patch_picker(
    ui: &mut egui::Ui,
    salt: &str,
    rows: &[Row],
    row: &mut usize,
    effective: Option<usize>,
) {
    if rows.len() < 2 {
        return;
    }
    let name = |i: usize| {
        let p = int(&rows[i], "patch");
        if Some(i) == effective {
            format!("Patch {p} (used)")
        } else {
            format!("Patch {p}")
        }
    };
    let short = |i: usize| format!("Patch {}", int(&rows[i], "patch"));
    egui::ComboBox::from_id_salt(salt)
        .selected_text(short(*row))
        .show_ui(ui, |ui| {
            for i in 0..rows.len() {
                ui.selectable_value(row, i, name(i));
            }
        });
    crate::help::mark(
        ui,
        "One row per patch; the server uses the newest at or below its WowPatch (marked \
         \"used\"). Pick the row to edit.",
    );
}

/// An editor header's name, cut with "…" only past the room what follows needs (`after`), in a colour of its own (an item's quality).
pub fn header_name_in(ui: &mut egui::Ui, name: &str, after: f32, color: Option<egui::Color32>) {
    let room = (ui.available_width() - after).max(60.0);
    ui.scope(|ui| {
        ui.set_max_width(room);
        let mut text = egui::RichText::new(name).heading();
        if let Some(c) = color {
            text = text.color(c);
        }
        let r = ui.add(egui::Label::new(text).truncate());
        if r.rect.width() >= room - 1.0 {
            r.on_hover_text(name);
        }
    });
}

/// What an editor header needs after the name: #id 📋, the patch picker (with several patch
/// rows), "• unsaved" (while dirty).
pub fn header_after(patch_rows: usize, dirty: bool) -> f32 {
    70.0 + if patch_rows > 1 { 95.0 } else { 0.0 } + if dirty { 75.0 } else { 0.0 }
}

/// Every scroll area in forge: vertical only (never sideways: content fits the width), moved by
/// the mouse wheel or the scroll bar, never by dragging the content (Jacob's rule).
pub fn scroll() -> egui::ScrollArea {
    egui::ScrollArea::vertical().scroll_source(egui::scroll_area::ScrollSource {
        drag: false,
        ..egui::scroll_area::ScrollSource::ALL
    })
}

/// An editor's list and details: `rect` split by a fixed divider, the list `left` wide (less when
/// the window is too narrow for the details' minimum). Returns the two areas' Uis, each clipped
/// to its side.
pub fn split(ui: &mut egui::Ui, rect: egui::Rect, left: f32) -> (egui::Ui, egui::Ui) {
    const GAP: f32 = 10.0;
    const MIN_LEFT: f32 = 160.0;
    const MIN_RIGHT: f32 = 300.0;
    // Room for hover/focus outlines, which egui draws just outside a widget: without it, anything
    // touching an area's edge loses that side of its outline. Under half the gap, so the two
    // sides never draw over each other.
    const OUTLINE_ROOM: f32 = 3.0;
    let width = left.min(rect.width() - GAP - MIN_RIGHT).max(MIN_LEFT);
    let x = rect.min.x + width;
    let left_rect = egui::Rect::from_min_max(rect.min, egui::pos2(x, rect.max.y));
    let right_rect = egui::Rect::from_min_max(egui::pos2(x + GAP, rect.min.y), rect.max);
    ui.painter().vline(
        x + GAP / 2.0,
        rect.y_range(),
        ui.visuals().widgets.noninteractive.bg_stroke,
    );
    let mut area = |r: egui::Rect| {
        let mut child = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(r)
                .layout(egui::Layout::top_down(egui::Align::Min)),
        );
        child.set_clip_rect(r.expand(OUTLINE_ROOM).intersect(ui.clip_rect()));
        child
    };
    (area(left_rect), area(right_rect))
}

/// Whether a button's `text` would be cut short ("…") in `width`.
/// A wizard's id: the next free one, shown, never typed (Jacob's rule). The DB worker picks the
/// next free id again on Create, so one taken meanwhile moves the new record to the next.
pub fn next_free_id(ui: &mut egui::Ui, salt: &str, id: i64) {
    ui.horizontal(|ui| {
        if id > 0 {
            ui.label(id.to_string());
            crate::copy::copy_icon(ui, salt, id.to_string());
            ui.label(egui::RichText::new("the next free one").weak());
        } else {
            ui.label(egui::RichText::new("Finding the next free id…").weak());
        }
    });
}

pub fn cut_off(ui: &egui::Ui, text: &str, width: f32) -> bool {
    let font = egui::TextStyle::Button.resolve(ui.style());
    let w = ui.fonts_mut(|f| {
        f.layout_no_wrap(text.to_string(), font, egui::Color32::WHITE)
            .size()
            .x
    });
    w + 2.0 * ui.spacing().button_padding.x > width
}

/// ✏: forge's one sign for "open this in its editor" (Jacob's rule), right after the name of
/// what it opens; `hover` says which editor ("Open Hogger in the creature editor").
pub fn edit_button(ui: &mut egui::Ui, hover: &str) -> bool {
    ui.small_button("✏").on_hover_text(hover).clicked()
}

/// A name with its ✏ after it (for names in read-only lines): true when the ✏ is clicked.
pub fn name_edit(ui: &mut egui::Ui, name: &str, hover: &str) -> bool {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 3.0;
        ui.label(name);
        edit_button(ui, hover)
    })
    .inner
}

/// ✏ beside an item: true when clicked (the window then opens it in the item editor, asking
/// first about unsaved changes). Nothing for no item.
pub fn open_item(ui: &mut egui::Ui, entry: i64, lookup: &Lookup) -> bool {
    if entry <= 0 {
        return false;
    }
    let name = lookup.name(entry as u32).unwrap_or("it");
    edit_button(ui, &format!("Open {name} in the item editor"))
}

/// Items named in a read-only line (a lock's keys, a chest's quest drops), each its name and a
/// ✏; the one clicked this frame.
pub fn item_buttons(ui: &mut egui::Ui, items: &[u32], lookup: &Lookup) -> Option<u32> {
    let mut picked = None;
    if items.is_empty() {
        return None;
    }
    ui.horizontal_wrapped(|ui| {
        for &i in items {
            let name = lookup.name(i).unwrap_or("item");
            if name_edit(ui, name, &format!("Open {name} ({i}) in the item editor")) {
                picked = Some(i);
            }
        }
    });
    picked
}

/// The coins' colours, as the client's money frames draw them.
pub const GOLD: egui::Color32 = egui::Color32::from_rgb(255, 210, 60);
pub const SILVER: egui::Color32 = egui::Color32::from_rgb(200, 205, 215);
pub const COPPER: egui::Color32 = egui::Color32::from_rgb(220, 130, 70);

/// Money as three boxes, gold, silver and copper (silver and copper 0–99); `copper` is the
/// whole amount, kept in 0..=`max`. True when it changed.
pub fn money_value(ui: &mut egui::Ui, copper: &mut i64, max: i64) -> bool {
    let max = max.max(0);
    let c = (*copper).clamp(0, max);
    let (mut g, mut s, mut cu) = (c / 10000, (c / 100) % 100, c % 100);
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 3.0;
        let mut coin = |ui: &mut egui::Ui, v: &mut i64, top: i64, letter: &str, colour| {
            let r = ui.add(egui::DragValue::new(v).range(0..=top).speed(0.2));
            crate::tabbing::field(ui, &r);
            changed |= r.changed();
            ui.label(egui::RichText::new(letter).color(colour).strong());
            ui.add_space(4.0);
        };
        coin(ui, &mut g, max / 10000, "g", GOLD);
        coin(ui, &mut s, 99, "s", SILVER);
        coin(ui, &mut cu, 99, "c", COPPER);
    });
    if changed {
        *copper = (g * 10000 + s * 100 + cu).clamp(0, max);
    }
    changed
}

/// A money column as gold, silver and copper boxes, within the column's `range` (a negative
/// lower end is ignored: money is never below 0 here).
pub fn money(ui: &mut egui::Ui, row: &mut Row, column: &str, range: (i64, i64)) -> bool {
    let mut v = int(row, column);
    if money_value(ui, &mut v, range.1) {
        set_int(row, column, v);
        return true;
    }
    false
}

/// Money columns, shown as gold, silver and copper wherever a table's every column is listed.
pub const MONEY_COLUMNS: &[&str] = &[
    "buy_price",
    "sell_price",
    "min_money_loot",
    "max_money_loot",
    "RewOrReqMoney",
    "RewMoneyMaxLevel",
    "RewMailMoney",
    "box_money",
    "gold_min",
    "gold_max",
    "mingold",
    "maxgold",
    "spellcost",
];

/// Copper as gold, silver and copper.
pub fn money_text(copper: i64) -> String {
    let c = copper.abs();
    let (g, s, cu) = (c / 10000, (c / 100) % 100, c % 100);
    let mut parts = Vec::new();
    if g > 0 {
        parts.push(format!("{g}g"));
    }
    if s > 0 {
        parts.push(format!("{s}s"));
    }
    if cu > 0 || parts.is_empty() {
        parts.push(format!("{cu}c"));
    }
    let sign = if copper < 0 { "−" } else { "" };
    format!("{sign}{}", parts.join(" "))
}

/// A row's value for display in a read-only table.
pub fn cell(row: &Row, column: &str) -> String {
    match record::get(row, column) {
        Some(mysql::Value::Float(f)) => format!("{f}"),
        Some(mysql::Value::Double(d)) => format!("{d}"),
        _ => text(row, column),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn money_reads_like_the_game() {
        assert_eq!(money_text(0), "0c");
        assert_eq!(money_text(12345), "1g 23s 45c");
        assert_eq!(money_text(-500), "−5s");
        assert_eq!(money_text(10000), "1g");
    }
}
