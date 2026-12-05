//! A record's fields (Jacob's rule: every field shown, one view).
//!
//! A [`Facet`] is one thing a record can have (a max level, a skill requirement, a map point),
//! stored in one or more columns of a row. In a reworked editor ([`every`]) a section shows
//! every common facet ([`rows`]) and the rare ones under a collapsed "Other" ([`other`]).
//!
//! Sections draw their facets into a three-column grid (label, value, an empty third cell) with
//! [`rows`], and hand-drawn rows with [`label`] and [`value`], so everything lines up.

use std::collections::HashSet;

use bevy_egui::egui;
use mysql::Value;

use crate::history::Row;
use crate::record;

/// Which facets and list slots were added by hand (still at their defaults, but shown), by key.
pub type Shown = HashSet<String>;

/// The width of a section's label column.
pub const LABEL_WIDTH: f32 = 150.0;

pub struct Facet<C> {
    pub key: &'static str,
    pub label: &'static str,
    /// What it is and does, behind the ? after its name ([`crate::help`]).
    pub help: &'static str,
    /// The columns it uses: compared with the defaults, and put back by 🗑.
    pub cols: &'static [&'static str],
    /// Shown even at its defaults, without a 🗑 (a quest's title).
    pub always: bool,
    /// Whether it's set, when "differs from the defaults" isn't the rule.
    pub set: Option<fn(&Row) -> bool>,
    pub draw: fn(&mut egui::Ui, &mut Row, &C),
    /// Rarely used: in an editor that shows every field ([`every`]), it sits under the
    /// section's collapsed "Other" ([`other`]).
    pub rare: bool,
}

thread_local! {
    /// The editor being drawn shows every field ([`every`]).
    static EVERY: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Draw `body` showing every field (Jacob's rule for the reworked editors): no "+ Add", no 🗑;
/// [`rows`] draws the common facets, [`other`] the rare ones under a collapsed "Other".
pub fn every<R>(body: impl FnOnce() -> R) -> R {
    let before = EVERY.with(|s| s.replace(true));
    let out = body();
    EVERY.with(|s| s.set(before));
    out
}

/// Whether the editor being drawn shows every field.
pub fn every_field() -> bool {
    EVERY.with(|s| s.get())
}

impl<C> Facet<C> {
    pub fn new(
        key: &'static str,
        label: &'static str,
        help: &'static str,
        cols: &'static [&'static str],
        draw: fn(&mut egui::Ui, &mut Row, &C),
    ) -> Self {
        Self {
            key,
            label,
            help,
            cols,
            always: false,
            set: None,
            draw,
            rare: false,
        }
    }

    /// Rarely used: under the section's "Other" ([`other`]).
    pub fn rare(mut self) -> Self {
        self.rare = true;
        self
    }

    pub fn always(mut self) -> Self {
        self.always = true;
        self
    }

    pub fn when(mut self, set: fn(&Row) -> bool) -> Self {
        self.set = Some(set);
        self
    }

    pub fn is_set(&self, row: &Row, defaults: &Row) -> bool {
        match self.set {
            Some(f) => f(row),
            None => self.cols.iter().any(|c| differs(row, defaults, c)),
        }
    }

    fn visible(&self, row: &Row, defaults: &Row, shown: &Shown) -> bool {
        if every_field() {
            return !self.rare;
        }
        self.shows(row, defaults, shown)
    }

    fn shows(&self, row: &Row, defaults: &Row, shown: &Shown) -> bool {
        self.always || shown.contains(self.key) || self.is_set(row, defaults)
    }
}

/// Whether `column` differs from its default (an empty text counts as a NULL one).
pub fn differs(row: &Row, defaults: &Row, column: &str) -> bool {
    match record::get(defaults, column) {
        Some(Value::Bytes(_)) | Some(Value::NULL) | None => {
            record::text(row, column) != record::text(defaults, column)
        }
        Some(_) => record::float(row, column) != record::float(defaults, column),
    }
}

/// Put these columns back to their defaults.
pub fn clear(row: &mut Row, defaults: &Row, columns: &[&str]) {
    for c in columns {
        if let (Some(d), Some(v)) = (record::get(defaults, c), record::get_mut(row, c)) {
            *v = d.clone();
        }
    }
}

/// A row's label with its ? ([`crate::help`]), in the label column.
/// Exactly [`LABEL_WIDTH`] wide: a long name wraps (its ? after the last word) instead of
/// widening the column, which would push the grid, and everything after it, past the side.
pub fn label(ui: &mut egui::Ui, text: &str, help: &str) -> egui::Response {
    ui.allocate_ui_with_layout(
        egui::vec2(LABEL_WIDTH, ui.spacing().interact_size.y),
        egui::Layout::left_to_right(egui::Align::Center).with_main_wrap(true),
        |ui| {
            ui.set_width(LABEL_WIDTH);
            let r = ui.add(egui::Label::new(text).wrap());
            crate::help::mark(ui, help);
            r
        },
    )
    .inner
}

/// The 🗑; true when clicked. In a [`grid`] row whose value was drawn by [`value`], it sits
/// right after that value (Jacob's rule: next to what it removes), not in a column of its own.
pub fn trash(ui: &mut egui::Ui) -> bool {
    let here = ui.cursor().min.y;
    let after: Option<egui::Pos2> = ui.data_mut(|d| d.remove_temp(trash_at_id()));
    match after {
        Some(at) if (at.y - here).abs() < 1.0 => {
            let size = egui::vec2(TRASH_ROOM, ui.spacing().interact_size.y);
            let mut slot = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(egui::Rect::from_min_size(at, size))
                    .layout(egui::Layout::left_to_right(egui::Align::Center)),
            );
            slot.small_button("🗑").on_hover_text("Remove").clicked()
        }
        _ => ui.small_button("🗑").on_hover_text("Remove").clicked(),
    }
}

/// Where the 🗑 of the row [`value`] just drew goes (its top left), for [`trash`].
fn trash_at_id() -> egui::Id {
    egui::Id::new("forge_facets_trash_at")
}

/// Room kept for the 🗑 at the end of a value cell (the button and the gap before it).
const TRASH_ROOM: f32 = 34.0;
const GRID_GAP: f32 = 10.0;

fn value_width_id() -> egui::Id {
    egui::Id::new("forge_facets_value_width")
}

/// The grid a section's rows go in: label │ value │ 🗑. The value column is one fixed width,
/// the room left once the label and the 🗑 have theirs, so nothing in it can push the 🗑 off
/// the edge, and wrapped content (tags, button lists) doesn't shrink to a sliver.
///
/// The grid is drawn in an area of its own, exactly the room there is: something in it that's
/// still too wide is clipped there and marked with a red edge (and logged once), and never
/// widens the editor's column, which made every list box after it run past the side (the quest
/// editor's Rewards).
pub fn grid(ui: &mut egui::Ui, salt: &str, body: impl FnOnce(&mut egui::Ui)) {
    let room = ui.available_rect_before_wrap();
    let mut inner = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(egui::Rect::from_min_size(room.min, egui::vec2(room.width(), f32::INFINITY)))
            .layout(egui::Layout::top_down(egui::Align::Min)),
    );
    let clip = ui.clip_rect();
    inner.set_clip_rect(egui::Rect::from_x_y_ranges(room.x_range(), clip.y_range()).intersect(clip));
    grid_in(&mut inner, salt, body);
    let used = inner.min_rect();
    if used.width() > room.width() + 1.0 {
        ui.painter().vline(
            room.right() - 2.0,
            used.y_range(),
            egui::Stroke::new(3.0_f32, egui::Color32::from_rgb(230, 60, 60)),
        );
        let key = egui::Id::new(("forge_grid_overflow_logged", salt));
        if !ui.data(|d| d.get_temp::<bool>(key).unwrap_or(false)) {
            ui.data_mut(|d| d.insert_temp(key, true));
            bevy::log::warn!(
                "forge layout: grid {salt} wants {:.0} px past its side",
                used.width() - room.width()
            );
        }
    }
    ui.advance_cursor_after_rect(egui::Rect::from_min_size(room.min, egui::vec2(room.width(), used.height())));
}

fn grid_in(ui: &mut egui::Ui, salt: &str, body: impl FnOnce(&mut egui::Ui)) {
    // The 🗑 sits inside the value cell (after the value), so the last column stays empty.
    let w = (ui.available_width() - LABEL_WIDTH - 2.0 * GRID_GAP - 4.0).max(160.0);
    let before: Option<f32> = ui.data(|d| d.get_temp(value_width_id()));
    ui.data_mut(|d| d.insert_temp(value_width_id(), w));
    egui::Grid::new(("forge_facets", salt))
        .num_columns(3)
        .min_col_width(0.0)
        .spacing([GRID_GAP, 6.0])
        .show(ui, |ui| {
            // An empty first row holding the columns at their widths: a grid hands a middle
            // cell its column's width from the last frame, so without it wrapped content
            // (tags, buttons) starts thin and stays thin.
            ui.allocate_space(egui::vec2(LABEL_WIDTH, 0.0));
            ui.allocate_space(egui::vec2(w, 0.0));
            ui.allocate_space(egui::vec2(0.0, 0.0));
            ui.end_row();
            body(ui)
        });
    ui.data_mut(|d| d.remove::<egui::Pos2>(trash_at_id()));
    ui.data_mut(|d| match before {
        Some(b) => d.insert_temp(value_width_id(), b),
        None => d.remove::<f32>(value_width_id()),
    });
}

/// A grid row's value cell (inside [`grid`]): always exactly the value column's width, so the
/// 🗑 after it never moves. Text in it wraps (even in a row of boxes, where egui would let it
/// run on); anything that still can't fit is clipped at the cell's edge, never drawn over the 🗑.
pub fn value<R>(ui: &mut egui::Ui, body: impl FnOnce(&mut egui::Ui) -> R) -> R {
    let w: f32 = ui.data(|d| d.get_temp(value_width_id())).unwrap_or(300.0);
    let min = ui.cursor().min;
    let room = egui::Rect::from_min_size(min, egui::vec2(w - TRASH_ROOM, f32::INFINITY));
    let mut cell = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(room)
            .layout(egui::Layout::top_down(egui::Align::Min)),
    );
    cell.style_mut().wrap_mode = Some(egui::TextWrapMode::Wrap);
    let clip = ui.clip_rect();
    cell.set_clip_rect(
        egui::Rect::from_x_y_ranges(min.x - 3.0..=min.x + w - TRASH_ROOM, clip.y_range()).intersect(clip),
    );
    let out = body(&mut cell);
    let content = cell.min_rect();
    let at = egui::pos2(content.right().min(min.x + w - TRASH_ROOM) + 6.0, min.y);
    ui.data_mut(|d| d.insert_temp(trash_at_id(), at));
    // Takes the space without a widget of its own, so nothing in the cell loses its clicks.
    ui.advance_cursor_after_rect(egui::Rect::from_min_size(min, egui::vec2(w, content.height())));
    out
}

/// The facets that show, as grid rows (inside [`grid`]).
pub fn rows<C>(
    ui: &mut egui::Ui,
    row: &mut Row,
    defaults: &Row,
    list: &[Facet<C>],
    shown: &mut Shown,
    ctx: &C,
) {
    for f in list {
        if !f.visible(row, defaults, shown) {
            continue;
        }
        label(ui, f.label, f.help);
        value(ui, |ui| ui.push_id(f.key, |ui| (f.draw)(ui, row, ctx)));
        if f.always || every_field() {
            ui.label("");
        } else if trash(ui) {
            clear(row, defaults, f.cols);
            shown.remove(f.key);
        }
        ui.end_row();
    }
}

/// The facets that show, each as a block: its name and 🗑 on one line, its value below at the
/// full width (for multi-line text, which a grid would squeeze).
pub fn blocks<C>(
    ui: &mut egui::Ui,
    row: &mut Row,
    defaults: &Row,
    list: &[Facet<C>],
    shown: &mut Shown,
    ctx: &C,
) {
    for f in list {
        if !f.visible(row, defaults, shown) {
            continue;
        }
        ui.horizontal(|ui| {
            ui.label(f.label);
            crate::help::mark(ui, f.help);
            if !f.always && !every_field() && trash(ui) {
                clear(row, defaults, f.cols);
                shown.remove(f.key);
            }
        });
        ui.push_id(f.key, |ui| (f.draw)(ui, row, ctx));
        ui.add_space(4.0);
    }
}

/// A section's rarely used facets ([`Facet::rare`]) under "Other", collapsed until opened
/// (`open` opens it, for "Find a field"); its title counts the ones set.
#[allow(clippy::too_many_arguments)]
pub fn other<C>(
    ui: &mut egui::Ui,
    salt: &str,
    open: bool,
    row: &mut Row,
    defaults: &Row,
    list: &[Facet<C>],
    ctx: &C,
) {
    let rare: Vec<&Facet<C>> = list.iter().filter(|f| f.rare).collect();
    if rare.is_empty() {
        return;
    }
    let set = rare.iter().filter(|f| f.is_set(row, defaults)).count();
    let title = match set {
        0 => "Other".to_string(),
        n => format!("Other ({n} set)"),
    };
    let id = ui.make_persistent_id(("forge_other", salt));
    let mut state =
        egui::collapsing_header::CollapsingState::load_with_default_open(ui.ctx(), id, false);
    if open {
        state.set_open(true);
    }
    state
        .show_header(ui, |ui| {
            ui.label(egui::RichText::new(title).strong());
        })
        .body(|ui| {
            grid(ui, &format!("other_{salt}"), |ui| {
                for f in &rare {
                    label(ui, f.label, f.help);
                    value(ui, |ui| ui.push_id(f.key, |ui| (f.draw)(ui, row, ctx)));
                    ui.label("");
                    ui.end_row();
                }
            });
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(level: i64, title: Value) -> Row {
        vec![
            ("MaxLevel".into(), Value::Int(level)),
            ("Title".into(), title),
        ]
    }

    #[test]
    fn a_facet_shows_when_set_added_or_always() {
        let defaults = row(0, Value::NULL);
        let max: Facet<()> = Facet::new("max", "Max level", "", &["MaxLevel"], |_, _, _| {});
        let mut shown = Shown::new();
        let mut r = row(0, Value::Bytes(Vec::new()));
        // An empty text equals a NULL default.
        assert!(!differs(&r, &defaults, "Title"));
        assert!(!max.visible(&r, &defaults, &shown));
        shown.insert("max".into());
        assert!(max.visible(&r, &defaults, &shown));
        shown.clear();
        record::set_int(&mut r, "MaxLevel", 20);
        assert!(max.visible(&r, &defaults, &shown));
        clear(&mut r, &defaults, max.cols);
        assert_eq!(record::int(&r, "MaxLevel"), 0);
        assert!(Facet::<()>::new("t", "Title", "", &["Title"], |_, _, _| {})
            .always()
            .visible(&r, &defaults, &shown));
    }

    /// A grid with a very long field name and a wide value never widens the column it's in,
    /// so a box drawn after it stays inside (the quest editor's Rewards ran past the side).
    #[test]
    fn a_long_name_never_widens_the_column() {
        let ctx = egui::Context::default();
        let mut seen = (0.0, 0.0, 0.0);
        for _ in 0..4 {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(500.0, 600.0))),
                ..Default::default()
            };
            let _ = ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let room = ui.max_rect().right();
                    grid(ui, "t", |ui| {
                        label(ui, "A very long field name that is much wider than the label column", "?");
                        value(ui, |ui| ui.add_sized([900.0, 18.0], egui::Label::new("x")));
                        ui.label("");
                        ui.end_row();
                    });
                    let after = ui.available_width();
                    seen = (room, ui.min_rect().right(), after);
                });
            });
        }
        let (room, right, after) = seen;
        assert!(right <= room + 0.5, "the column grew to {right} past {room}");
        assert!(after <= room, "what comes after has {after}");
    }
}
