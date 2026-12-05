//! The list box (Jacob's rule, after Unity's list container): anything that holds several
//! things (loot, displays, services …) is one framed box. The header holds its name (and, for
//! a list others can share, Custom / Same as …); the rows sit inside as a striped table, one
//! cell per column under its heading; clicking anywhere on a row that isn't a control picks it
//! (buttons, boxes and menus keep their own clicks); `+` and `-` in the footer add a row and
//! remove the picked one. Nothing is dragged.

use bevy_egui::egui;

/// What the footer asked for this frame.
#[derive(Default)]
pub struct BoxOut {
    /// `+` was clicked (with no `plus` menu).
    pub add: bool,
    /// `-` was clicked: the picked row.
    pub remove: Option<usize>,
}

/// How a box's `+` behaves.
pub enum Plus<'a> {
    /// A plain button (`BoxOut::add`).
    Button,
    /// A menu of what to add (the closure adds it itself).
    Menu(&'a mut dyn FnMut(&mut egui::Ui)),
    /// No `+` (fixed slots all used, say), with why on hover.
    Off(&'a str),
}

/// A column heading and what the column means (behind its ?, [`crate::help`]).
pub use crate::table::Col;
pub use crate::table::Cells;

/// A list box: its title with `help` behind a ?, `header` after it, then the rows as a
/// [`crate::table`] (`columns` after the # column, `fill` the one taking what's left; each
/// row's cells drawn by `row` with [`Cells::cell`]), then the footer.
#[allow(clippy::too_many_arguments)]
pub fn list_box(
    ui: &mut egui::Ui,
    salt: impl std::hash::Hash,
    title: &str,
    help: &str,
    header: impl FnOnce(&mut egui::Ui),
    columns: &[Col],
    fill: usize,
    rows: usize,
    row: impl FnMut(&mut Cells, usize),
    plus: Plus,
) -> BoxOut {
    let id = ui.make_persistent_id(("forge_list_box", salt));
    let mut picked: Option<usize> = ui.data(|d| d.get_temp(id)).flatten();
    if picked.is_some_and(|p| p >= rows) {
        picked = None;
    }
    let mut out = BoxOut::default();
    ui.add_space(6.0);
    egui::Frame::group(ui.style())
        .inner_margin(egui::Margin::same(6))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                ui.label(egui::RichText::new(title).strong());
                crate::help::mark(ui, help);
                header(ui);
            });
            ui.separator();
            if rows == 0 {
                ui.label(egui::RichText::new("Empty").weak());
            } else {
                let t = crate::table::table(ui, id.with("rows"), columns, fill, rows, picked, row);
                if let Some(i) = t.clicked {
                    picked = if picked == Some(i) { None } else { Some(i) };
                }
            }
            ui.separator();
            ui.horizontal(|ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .add_enabled(picked.is_some(), egui::Button::new(" - ").small())
                        .on_hover_text("Remove the picked row")
                        .on_disabled_hover_text("Click a row first")
                        .clicked()
                    {
                        out.remove = picked.take();
                    }
                    match plus {
                        Plus::Button => {
                            if ui.small_button(" + ").on_hover_text("Add a row").clicked() {
                                out.add = true;
                            }
                        }
                        Plus::Menu(menu) => {
                            ui.menu_button(" + ", |ui| {
                                ui.set_min_width(220.0);
                                menu(ui);
                            })
                            .response
                            .on_hover_text("Add …");
                        }
                        Plus::Off(why) => {
                            ui.add_enabled(false, egui::Button::new(" + ").small())
                                .on_disabled_hover_text(why);
                        }
                    }
                });
            });
        });
    ui.data_mut(|d| d.insert_temp(id, picked));
    out
}
