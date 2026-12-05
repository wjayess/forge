//! forge's one way to draw columns (Jacob's rule: nothing in an editor ever runs off its side).
//!
//! A table never sizes itself from its content the way an `egui::Grid` does. Each frame it
//! decides every column's width from the room it has:
//! - every column but one is as wide as its heading or its widest cell (measured last frame);
//! - the **fill** column (the name-like one: an item, a spell, a text) takes what's left, so a
//!   long name ends in "…" (the id fields cut their names to the room their cell has);
//! - when even the fill column's minimum doesn't fit, the rows are **stacked**: each cell on a
//!   line of its own under its heading, as wide as the table.
//!
//! Every cell is drawn in its own area and clipped to it, so nothing paints past its column. A
//! cell that grew past its width (a longer value picked) re-runs the frame with the new widths
//! (egui's discard), so a wrong frame is never shown.
//!
//! [`guard`] marks anything that still runs off an editor's side with a red edge and a log line,
//! so a new layout that does is seen at once instead of quietly cut off.

use bevy_egui::egui;

/// A column: its heading and what it means (behind its ?, [`crate::help`]).
pub type Col<'a> = (&'a str, &'a str);

/// Gap between columns.
const GAP: f32 = 8.0;
/// The row number's column.
const NUM_W: f32 = 22.0;
/// The narrowest the fill column gets before the rows stack.
const MIN_FILL: f32 = 110.0;
/// A stacked cell's heading width.
const STACK_LABEL: f32 = 110.0;

/// What a table remembers between frames.
#[derive(Clone, Default)]
struct State {
    /// Each column's widest cell, measured while laid out as a table.
    want: Vec<f32>,
    /// Each row's rect last frame (a click on its free part picks it).
    rects: Vec<egui::Rect>,
}

/// A row's cells, drawn one after another with [`Cells::cell`], one per column.
pub struct Cells<'a> {
    ui: &'a mut egui::Ui,
    columns: &'a [Col<'a>],
    /// Table mode: each column's left edge and width. `None`: stacked.
    layout: Option<(&'a [f32], &'a [f32])>,
    /// Stacked mode: where the cells' headings start and the width they have together.
    left: f32,
    width: f32,
    row: usize,
    col: usize,
    top: f32,
    bottom: f32,
    line_h: f32,
    /// Each column's widest cell this frame.
    seen: &'a mut [f32],
    /// A stacked cell was wider than the whole table (cut at its side).
    cut: &'a mut bool,
}

impl Cells<'_> {
    /// The next column's cell: `add` draws into an area exactly the column's width (clipped
    /// there), laid out left to right.
    pub fn cell<R>(&mut self, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
        let c = self.col;
        self.col += 1;
        let (rect, stacked) = match self.layout {
            Some((xs, widths)) => {
                let x = xs.get(c).copied().unwrap_or(self.left);
                let w = widths.get(c).copied().unwrap_or(0.0);
                (egui::Rect::from_min_size(egui::pos2(x, self.top), egui::vec2(w, self.line_h)), false)
            }
            None => {
                // Its heading, then the cell beside it, on a line of its own.
                let y = if c == 0 { self.top } else { self.bottom + 4.0 };
                let head = egui::Rect::from_min_size(egui::pos2(self.left, y), egui::vec2(STACK_LABEL, self.line_h));
                let mut h = self.ui.new_child(
                    egui::UiBuilder::new()
                        .max_rect(head)
                        .layout(egui::Layout::left_to_right(egui::Align::Center))
                        .id_salt(("forge_table_head", self.row, c)),
                );
                h.set_clip_rect(head.intersect(self.ui.clip_rect()));
                if let Some((name, help)) = self.columns.get(c) {
                    crate::help::heading(&mut h, name, help);
                }
                let x = self.left + STACK_LABEL + GAP;
                let w = (self.width - STACK_LABEL - GAP).max(10.0);
                self.bottom = self.bottom.max(h.min_rect().bottom());
                (egui::Rect::from_min_size(egui::pos2(x, y), egui::vec2(w, self.line_h)), true)
            }
        };
        let clip = egui::Rect::from_x_y_ranges(rect.x_range(), self.ui.clip_rect().y_range())
            .intersect(self.ui.clip_rect());
        let mut child = self.ui.new_child(
            egui::UiBuilder::new()
                .max_rect(rect)
                .layout(egui::Layout::left_to_right(egui::Align::Center))
                .id_salt(("forge_table_cell", self.row, c)),
        );
        child.set_clip_rect(clip);
        let r = add(&mut child);
        let used = child.min_rect();
        if !stacked {
            if let Some(s) = self.seen.get_mut(c) {
                *s = s.max(used.width());
            }
        } else if used.right() > rect.right() + 1.0 {
            *self.cut = true;
            self.ui.painter().with_clip_rect(self.ui.clip_rect()).vline(
                rect.right() - 1.0,
                used.y_range(),
                egui::Stroke::new(3.0_f32, egui::Color32::from_rgb(230, 60, 60)),
            );
        }
        self.bottom = self.bottom.max(used.bottom());
        r
    }

    /// An empty cell (a column this row has nothing in).
    pub fn skip(&mut self) {
        self.cell(|_| {});
    }
}

/// How wide a heading is with its ?.
fn heading_width(ui: &egui::Ui, name: &str) -> f32 {
    let font = egui::TextStyle::Body.resolve(ui.style());
    let w = ui.fonts_mut(|f| f.layout_no_wrap(name.to_string(), font, egui::Color32::WHITE).size().x);
    // The ? button and the space before it.
    w + 22.0
}

/// What a table did this frame.
#[derive(Default)]
pub struct TableOut {
    /// A row whose free part (not a control in it) was clicked.
    pub clicked: Option<usize>,
    /// The rows were stacked (too narrow for a table).
    #[allow(dead_code)] // read by the tests
    pub stacked: bool,
}

/// Draw `rows` rows of `columns` (after a # column), each by `row`; `fill` is the column that
/// takes what's left (see the module). `picked` is shaded.
pub fn table(
    ui: &mut egui::Ui,
    salt: impl std::hash::Hash,
    columns: &[Col],
    fill: usize,
    rows: usize,
    picked: Option<usize>,
    mut row: impl FnMut(&mut Cells, usize),
) -> TableOut {
    let id = ui.make_persistent_id(("forge_table", salt));
    let mut st: State = ui.data(|d| d.get_temp(id)).unwrap_or_default();
    let n = columns.len();
    let fill = fill.min(n.saturating_sub(1));
    let heads: Vec<f32> = columns.iter().map(|(h, _)| heading_width(ui, h)).collect();
    if st.want.len() != n {
        st.want = heads.clone();
    }
    let left = ui.cursor().min.x;
    let avail = ui.available_width().max(10.0);
    let line_h = ui.spacing().interact_size.y;

    // The widths: the others as measured, the fill column what's left.
    let mut widths: Vec<f32> = (0..n).map(|c| st.want[c].max(heads[c])).collect();
    let others: f32 = NUM_W + GAP * n as f32 + (0..n).filter(|c| *c != fill).map(|c| widths[c]).sum::<f32>();
    let fill_w = avail - others;
    let stacked = n > 0 && fill_w < heads[fill].max(MIN_FILL);
    if n > 0 {
        widths[fill] = fill_w.max(0.0);
    }
    let mut xs = Vec::with_capacity(n);
    let mut x = left + NUM_W + GAP;
    for w in &widths {
        xs.push(x);
        x += w + GAP;
    }

    let mut out = TableOut { stacked, ..Default::default() };
    // The headings (stacked rows carry theirs beside each cell).
    if !stacked && rows > 0 {
        let top = ui.cursor().min.y;
        let mut bottom = top + line_h;
        for c in 0..n {
            let rect = egui::Rect::from_min_size(egui::pos2(xs[c], top), egui::vec2(widths[c], line_h));
            let mut h = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(rect)
                    .layout(egui::Layout::left_to_right(egui::Align::Center))
                    .id_salt(("forge_table_heading", c)),
            );
            h.set_clip_rect(rect.intersect(ui.clip_rect()));
            crate::help::strong(&mut h, columns[c].0, columns[c].1);
            bottom = bottom.max(h.min_rect().bottom());
        }
        ui.advance_cursor_after_rect(egui::Rect::from_min_max(egui::pos2(left, top), egui::pos2(left + avail, bottom + 2.0)));
    }

    let stripe = ui.visuals().faint_bg_color;
    let sel = ui.visuals().selection.bg_fill.gamma_multiply(0.35);
    let mut seen = vec![0.0f32; n];
    let mut cut = false;
    let mut rects = Vec::with_capacity(rows);
    for i in 0..rows {
        // Registered before the row's widgets, so they sit on top and keep their own clicks.
        if let Some(r) = st.rects.get(i) {
            if ui.interact(*r, id.with(("row_hit", i)), egui::Sense::click()).clicked() {
                out.clicked = Some(i);
            }
        }
        let bg = ui.painter().add(egui::Shape::Noop);
        let top = ui.cursor().min.y + 3.0;
        // The row's number.
        let num = egui::Rect::from_min_size(egui::pos2(left, top), egui::vec2(NUM_W, line_h));
        let mut nu = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(num)
                .layout(egui::Layout::left_to_right(egui::Align::Center))
                .id_salt(("forge_table_num", i)),
        );
        nu.label(egui::RichText::new(format!("{}", i + 1)).weak());
        let mut cells = Cells {
            ui,
            columns,
            layout: (!stacked).then_some((xs.as_slice(), widths.as_slice())),
            left: left + NUM_W + GAP,
            width: avail - NUM_W - GAP,
            row: i,
            col: 0,
            top,
            bottom: top + line_h,
            line_h,
            seen: &mut seen,
            cut: &mut cut,
        };
        row(&mut cells, i);
        let bottom = cells.bottom + 3.0;
        let rect = egui::Rect::from_min_max(egui::pos2(left, top - 3.0), egui::pos2(left + avail, bottom));
        let fillc = if picked == Some(i) {
            Some(sel)
        } else if i % 2 == 1 || stacked {
            Some(stripe)
        } else {
            None
        };
        if let Some(f) = fillc {
            ui.painter().set(bg, egui::Shape::rect_filled(rect, 2.0, f));
        }
        ui.advance_cursor_after_rect(rect);
        if stacked {
            ui.add_space(4.0);
        }
        rects.push(rect);
    }

    // A cell wider than its column: measure again with the new widths before showing it.
    if !stacked && rows > 0 {
        let grew = (0..n).any(|c| c != fill && seen[c] > widths[c] + 0.5);
        let shrank = (0..n).any(|c| c != fill && seen[c] + 0.5 < st.want[c].max(heads[c]));
        for c in 0..n {
            if c != fill {
                st.want[c] = seen[c];
            }
        }
        if grew {
            ui.ctx().request_discard("a table cell grew past its column");
        } else if shrank {
            ui.ctx().request_repaint();
        }
    }
    if cut {
        let key = id.with("cut_logged");
        if !ui.data(|d| d.get_temp::<bool>(key).unwrap_or(false)) {
            ui.data_mut(|d| d.insert_temp(key, true));
            bevy::log::warn!("forge layout: a table cell is wider than its whole table (cut at its side)");
        }
    }
    st.rects = rects;
    ui.data_mut(|d| d.insert_temp(id, st));
    out
}

/// After an editor's details (`out`, its scroll area): anything that ran past their right side
/// gets a red edge, and a line in the log naming `what` (once per place), so it's seen and fixed
/// rather than cut off.
pub fn guard<R>(ui: &egui::Ui, out: &egui::scroll_area::ScrollAreaOutput<R>, what: &str) {
    let room = out.inner_rect;
    let over = out.content_size.x - room.width();
    if over <= 1.0 {
        return;
    }
    ui.painter().vline(
        room.right() - 2.0,
        room.y_range(),
        egui::Stroke::new(3.0_f32, egui::Color32::from_rgb(230, 60, 60)),
    );
    let key = egui::Id::new(("forge_overflow_logged", what));
    if !ui.data(|d| d.get_temp::<bool>(key).unwrap_or(false)) {
        ui.data_mut(|d| d.insert_temp(key, true));
        bevy::log::warn!("forge layout: {what} runs {over:.0} px past its side");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Lay out a table of a narrow column and a very wide one at `width`, a few frames.
    fn run(width: f32, wide: f32) -> (bool, f32, f32) {
        let ctx = egui::Context::default();
        let mut result = (false, 0.0, 0.0);
        for _ in 0..4 {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(width, 600.0))),
                ..Default::default()
            };
            let _ = ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let room = ui.max_rect().right();
                    let out = table(ui, "t", &[("Name", "a"), ("Count", "b"), ("Wide", "c")], 0, 3, None, |c, _| {
                        c.cell(|ui| ui.label("A long item name that should be cut"));
                        c.cell(|ui| ui.label("12"));
                        c.cell(|ui| ui.add_sized([wide, 18.0], egui::Label::new("x")));
                    });
                    result = (out.stacked, ui.min_rect().right(), room);
                });
            });
        }
        result
    }

    #[test]
    fn a_wide_table_stacks_and_never_runs_off() {
        let (stacked, right, room) = run(420.0, 380.0);
        assert!(stacked, "too narrow for the columns: the rows stack");
        assert!(right <= room + 1.0, "nothing past the side: {right} > {room}");
    }

    #[test]
    fn a_table_that_fits_stays_a_table() {
        let (stacked, right, room) = run(1200.0, 200.0);
        assert!(!stacked);
        assert!(right <= room + 1.0, "{right} > {room}");
    }
}
