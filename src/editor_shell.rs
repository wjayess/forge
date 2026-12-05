//! The editor template (Jacob's rule: every editor is built like the creature editor). What
//! isn't about one kind of record lives here; an editor only says what is its own (its tables,
//! tabs, sections, summary and field list).
//!
//! The shape, top to bottom:
//! - [`window`]: one window fixed in the middle (`windows::editor_size`), Esc and ✕, split into
//!   the record list (left, [`record_list`]) and the details (right), with the loading cover
//!   ([`busy`], `edit_cover`) over both while the database works;
//! - [`header`]: name (cut with "…"), #id 📋, Patch picker, "• unsaved" │ ↺ Revert 💾 Save
//!   (greyed with why) │ ✚ New …;
//! - a second line of small actions ([`spawns_button`], [`small_action`]: 🎯 spawns, ✚ Place
//!   one, 🗑 Delete …);
//! - [`summary`]: what it is in a few words, each part opening its tab;
//! - [`tabs`]: the tabs and "Find a field" (a rare field's hit opens its tab's Other);
//! - the tab's sections: every field shown (`facets::every`), rare ones under a collapsed
//!   "Other" (`facets::other`, [`facet_section`]), anything holding several things a list box
//!   (`listbox::list_box`), ids 0 = none with "none" beside it (`fields::id`);
//! - leaving with unsaved edits asks ([`unsaved_prompt`]: Save and close (white) / Keep
//!   editing / Revert and close), and an undo or redo re-reads the record unless it has unsaved
//!   edits ([`history_moved`]).

use std::sync::Arc;

use bevy_egui::egui;

use crate::facets::{self, Facet, Shown};
use crate::history::Row;

/// An editor's tabs.
pub trait Tabs: Copy + PartialEq + 'static {
    const ALL: &'static [Self];
    fn name(self) -> &'static str;
}

/// One field for "Find a field": its label, its tab, and whether it's under the tab's Other.
pub type Field<T> = (&'static str, T, bool);

/// A section's title (with what it means behind a ?).
pub fn heading(ui: &mut egui::Ui, title: &str, note: Option<&str>) {
    ui.add_space(8.0);
    ui.horizontal(|ui| {
        ui.label(egui::RichText::new(title).strong().size(15.0));
        if let Some(n) = note {
            crate::help::mark(ui, n);
        }
    });
    ui.add_space(2.0);
}

/// The line under a section.
pub fn end_section(ui: &mut egui::Ui) {
    ui.add_space(6.0);
    ui.separator();
}

/// A section of facets: its title, its common rows, its rare ones under a collapsed Other.
#[allow(clippy::too_many_arguments)]
pub fn facet_section<C>(
    ui: &mut egui::Ui,
    title: &str,
    note: Option<&str>,
    open_other: bool,
    q: &mut Row,
    d: &Row,
    shown: &mut Shown,
    ctx: &C,
    list: &[Facet<C>],
) {
    heading(ui, title, note);
    facets::grid(ui, title, |ui| facets::rows(ui, q, d, list, shown, ctx));
    facets::other(ui, title, open_other, q, d, list, ctx);
    end_section(ui);
}

/// The record list's search and its matches (kept between frames).
#[derive(Default)]
pub struct ListSearch {
    pub text: String,
    matches: Vec<usize>,
    matched_for: Option<(String, usize)>,
}

/// How one record shows in the list.
pub struct ListRow {
    pub text: String,
    /// Its colour (an item's quality); `None` = the usual.
    pub color: Option<egui::Color32>,
    /// More about it on hover (shown also when the text isn't cut).
    pub more: Option<String>,
}

/// The record list (left): a search box (id or name; an exact id first), "N things", and
/// every match, one line each, the open one highlighted. Returns the entry clicked.
#[allow(clippy::too_many_arguments)]
pub fn record_list<T>(
    ui: &mut egui::Ui,
    salt: &str,
    hint: &str,
    noun_plural: &str,
    search: &mut ListSearch,
    items: &Arc<Vec<T>>,
    connected: bool,
    selected: Option<u32>,
    entry: impl Fn(&T) -> u32,
    matches: impl Fn(&T, &str) -> bool,
    row: impl Fn(&T) -> ListRow,
) -> Option<u32> {
    crate::tabbing::add(
        ui,
        egui::TextEdit::singleline(&mut search.text).hint_text(hint).desired_width(f32::INFINITY),
    );
    let key = (search.text.clone(), Arc::as_ptr(items) as *const u8 as usize);
    if search.matched_for.as_ref() != Some(&key) {
        let q = search.text.trim().to_lowercase();
        let number = q.parse::<u32>().ok();
        search.matches = items
            .iter()
            .enumerate()
            .filter(|(_, s)| q.is_empty() || Some(entry(s)) == number || matches(s, &q))
            .map(|(i, _)| i)
            .collect();
        if let Some(n) = number {
            search.matches.sort_by_key(|&i| entry(&items[i]) != n);
        }
        search.matched_for = Some(key);
    }
    if items.is_empty() {
        ui.label(if connected {
            format!("Reading the {noun_plural}…")
        } else {
            "Connect to the database first.".to_string()
        });
        return None;
    }
    ui.label(egui::RichText::new(format!("{} {noun_plural}", search.matches.len())).weak());
    let row_h = ui.spacing().interact_size.y + ui.spacing().item_spacing.y;
    let mut pick = None;
    // Long names end in "…" at the list's width.
    ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
    crate::fields::scroll()
        .id_salt(("forge_record_list", salt))
        .auto_shrink([false, false])
        .show_rows(ui, row_h, search.matches.len(), |ui, range| {
            for &i in &search.matches[range] {
                let s = &items[i];
                let e = entry(s);
                let ListRow { text, color, more } = row(s);
                ui.horizontal(|ui| {
                    ui.add_sized(
                        [48.0, row_h - 4.0],
                        egui::Label::new(egui::RichText::new(e.to_string()).monospace().weak()),
                    );
                    let cut = crate::fields::cut_off(ui, &text, ui.available_width());
                    let rich = match color {
                        Some(c) => egui::RichText::new(&text).color(c),
                        None => egui::RichText::new(&text),
                    };
                    let r = ui.add(egui::Button::selectable(selected == Some(e), rich).truncate());
                    let r = match (&more, cut) {
                        (Some(m), _) => r.on_hover_text(format!("{text}\n{m}")),
                        (None, true) => r.on_hover_text(&text),
                        (None, false) => r,
                    };
                    if r.clicked() {
                        pick = Some(e);
                    }
                });
            }
        });
    pick
}

/// The editor window: fixed in the middle, split into the list (left) and the details (right),
/// both drawn by `body`, with the loading cover over both while `busy` says what's going on.
/// Returns whether it stays open (✕ and Esc close it).
pub fn window(
    ctx: &egui::Context,
    id: &str,
    title: &str,
    list_width: f32,
    busy: Option<&str>,
    body: impl FnOnce(&mut egui::Ui, &mut egui::Ui),
) -> bool {
    let size = crate::windows::editor_size(ctx);
    window_sized(ctx, id, title, list_width, size, busy, body)
}

/// [`window`] at its own size (the display editor's is wider).
pub fn window_sized(
    ctx: &egui::Context,
    id: &str,
    title: &str,
    list_width: f32,
    size: egui::Vec2,
    busy: Option<&str>,
    body: impl FnOnce(&mut egui::Ui, &mut egui::Ui),
) -> bool {
    let id = egui::Id::new(id);
    let mut open = !crate::esc::closes(ctx, id);
    crate::windows::fixed(egui::Window::new(title).id(id), ctx, Some(size))
        .open(&mut open)
        .scroll(false)
        .show(ctx, |ui| {
            let (rect, _) = ui.allocate_exact_size(ui.available_size(), egui::Sense::hover());
            let (mut left, mut right) = crate::fields::split(ui, rect, list_width);
            body(&mut left, &mut right);
            crate::edit_cover::cover(ui, title, rect, busy);
        });
    open
}

/// What the loading cover says: saving, else reading (`noun`: "the creature").
pub fn busy(saving: bool, reading: bool, noun: &str) -> Option<String> {
    if saving {
        Some("Saving…".to_string())
    } else if reading {
        Some(format!("Reading {noun}…"))
    } else {
        None
    }
}

/// The history moved since the record was read (undo, redo, any save): true once per move.
/// The caller re-reads the record when it has no unsaved edits.
pub fn history_moved(history_gen: u64, gen: &mut u64) -> bool {
    if history_gen != *gen {
        *gen = history_gen;
        true
    } else {
        false
    }
}

/// The header's state.
pub struct Header<'a> {
    /// "creature": "✚ New creature", "Pick a creature on the left."
    pub noun: &'a str,
    /// The name shown; `None` = nothing loaded yet.
    pub name: Option<String>,
    /// The name's colour (an item's quality); `None` = the usual.
    pub color: Option<egui::Color32>,
    pub entry: u32,
    /// The template's patch rows (the picker shows with several) and the one being edited.
    pub rows: &'a [Row],
    pub row: &'a mut usize,
    pub effective: Option<usize>,
    /// A record was asked for (it's being read).
    pub selected: bool,
    pub dirty: bool,
    /// The sandbox exists (else read only).
    pub ready: bool,
    /// A save is running.
    pub busy: bool,
    /// Why the edits can't be saved yet.
    pub blocker: Option<String>,
    /// "Make a creature step by step".
    pub new_hover: &'a str,
}

/// What the header's buttons asked for.
#[derive(Default)]
pub struct HeaderOut {
    pub save: bool,
    pub revert: bool,
    pub new: bool,
}

/// Line 1: what's open on the left, Revert │ Save │ ✚ New on the right (drawn first, so a
/// long name is cut short instead of running under them).
pub fn header(ui: &mut egui::Ui, h: Header) -> HeaderOut {
    let mut out = HeaderOut::default();
    let Header {
        noun,
        name,
        color,
        entry,
        rows,
        row,
        effective,
        selected,
        dirty,
        ready,
        busy,
        blocker,
        new_hover,
    } = h;
    ui.horizontal(|ui| {
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui
                .add_enabled(ready, egui::Button::new(format!("✚ New {noun}")))
                .on_hover_text(new_hover)
                .on_disabled_hover_text(crate::editing::NEEDS_SANDBOX)
                .clicked()
            {
                out.new = true;
            }
            ui.separator();
            let why = if !ready {
                crate::editing::NEEDS_SANDBOX.to_string()
            } else if let Some(b) = &blocker {
                b.clone()
            } else {
                "Nothing to save".to_string()
            };
            if ui
                .add_enabled(dirty && ready && blocker.is_none() && !busy, egui::Button::new("💾 Save"))
                .on_hover_text("Save to the sandbox as one history entry (Edit › Undo undoes it)")
                .on_disabled_hover_text(why)
                .clicked()
            {
                out.save = true;
            }
            if ui
                .add_enabled(dirty, egui::Button::new("↺ Revert"))
                .on_hover_text("Throw away the unsaved changes")
                .clicked()
            {
                out.revert = true;
            }
            ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                if let Some(name) = name {
                    let name = if name.is_empty() { "(unnamed)".to_string() } else { name };
                    // The name, cut with "…" to leave room for what follows it.
                    let after = crate::fields::header_after(rows.len(), dirty);
                    crate::fields::header_name_in(ui, &name, after, color);
                    ui.label(egui::RichText::new(format!("#{entry}")).monospace());
                    crate::copy::copy_icon(ui, (noun, "entry"), entry.to_string());
                    crate::fields::patch_picker(ui, &format!("forge_{noun}_patch_row"), rows, row, effective);
                    if dirty {
                        ui.colored_label(egui::Color32::from_rgb(240, 200, 90), "• unsaved");
                    }
                } else if selected {
                    ui.label(format!("Reading the {noun}…"));
                } else {
                    ui.label(format!("Pick a {noun} on the left."));
                }
            });
        });
    });
    if !ready {
        ui.label(
            egui::RichText::new("Read only until the sandbox exists (Server › Sandbox…).").weak(),
        );
    }
    out
}

/// "🎯 N spawns": go to the nearest (greyed with none). `count` = None while unknown.
pub fn spawns_button(ui: &mut egui::Ui, count: Option<u32>) -> bool {
    let hover = match count {
        Some(0) => "No spawns".to_string(),
        Some(1) => "Go to its spawn".to_string(),
        Some(n) => format!("Go to the nearest of its {n} spawns"),
        None => "Go to its nearest spawn".to_string(),
    };
    let text = match count {
        Some(1) => "🎯 1 spawn".to_string(),
        Some(n) => format!("🎯 {n} spawns"),
        None => "🎯 Spawns".to_string(),
    };
    ui.add_enabled(count != Some(0), egui::Button::new(text).small())
        .on_hover_text(&hover)
        .on_disabled_hover_text(&hover)
        .clicked()
}

/// A small button on the second line ("✚ Place one", "🗑 Delete creature").
pub fn small_action(ui: &mut egui::Ui, text: &str, enabled: bool, hover: &str, why_not: &str) -> bool {
    ui.add_enabled(enabled, egui::Button::new(text).small())
        .on_hover_text(hover)
        .on_disabled_hover_text(why_not)
        .clicked()
}

/// The summary line: each part opens its tab. Returns the tab clicked.
/// `after(ui, n)` runs after part n (a 🎯 beside the part it's about).
pub fn summary<T: Tabs>(
    ui: &mut egui::Ui,
    parts: &[(String, T)],
    after: &mut dyn FnMut(&mut egui::Ui, usize),
) -> Option<T> {
    let mut out = None;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        for (n, (text, tab)) in parts.iter().enumerate() {
            if n > 0 {
                ui.label(egui::RichText::new("·").weak());
            }
            if ui
                .add(egui::Label::new(egui::RichText::new(text)).sense(egui::Sense::click()))
                .on_hover_text(format!("Open {}", tab.name()))
                .clicked()
            {
                out = Some(*tab);
            }
            after(ui, n);
        }
    });
    out
}

/// The tabs and "Find a field" (its hits under it: a click opens the field's tab, and its
/// Other when the field is rare).
pub fn tabs<T: Tabs>(
    ui: &mut egui::Ui,
    tab: &mut T,
    find: &mut String,
    fields: &[Field<T>],
    open_other: &mut bool,
) {
    ui.add_space(4.0);
    const FIND_W: f32 = 170.0;
    // The tabs' own width (each label, its padding and the gap after it): beside the search
    // box when they fit, else the search box goes on the line below (never under the tabs).
    let font = egui::TextStyle::Button.resolve(ui.style());
    let pad = ui.spacing().button_padding.x * 2.0 + ui.spacing().item_spacing.x;
    let tabs_w: f32 = T::ALL
        .iter()
        .map(|t| {
            let w = ui.fonts_mut(|f| {
                f.layout_no_wrap(t.name().to_string(), font.clone(), egui::Color32::WHITE).size().x
            });
            w + pad
        })
        .sum();
    let one_line = tabs_w + FIND_W + 16.0 <= ui.available_width();
    let draw_tabs = |ui: &mut egui::Ui, tab: &mut T| {
        for &t in T::ALL {
            if ui.selectable_label(*tab == t, t.name()).clicked() {
                *tab = t;
            }
        }
    };
    let draw_find = |ui: &mut egui::Ui, find: &mut String| {
        let r = ui.add(egui::TextEdit::singleline(find).hint_text("Find a field").desired_width(FIND_W));
        crate::tabbing::field(ui, &r);
    };
    if one_line {
        ui.horizontal(|ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                draw_find(ui, find);
                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| draw_tabs(ui, tab));
            });
        });
    } else {
        ui.horizontal(|ui| draw_tabs(ui, tab));
        ui.horizontal(|ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| draw_find(ui, find));
        });
    }
    let q = find.trim().to_lowercase();
    if !q.is_empty() {
        let hits: Vec<&Field<T>> = fields.iter().filter(|f| f.0.to_lowercase().contains(&q)).collect();
        let mut picked = None;
        ui.horizontal_wrapped(|ui| {
            if hits.is_empty() {
                ui.label(egui::RichText::new("No field by that name").weak());
            }
            for &&(label, t, rare) in &hits {
                let text = if rare {
                    format!("{label} · {} › Other", t.name())
                } else {
                    format!("{label} · {}", t.name())
                };
                if ui.small_button(text).on_hover_text("Show it").clicked() {
                    picked = Some((t, rare));
                }
            }
        });
        if let Some((t, rare)) = picked {
            *tab = t;
            *open_other = rare;
            find.clear();
        }
    }
    ui.separator();
}

/// The unsaved prompt's answer.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Unsaved {
    Save,
    Keep,
    Revert,
}

/// "Unsaved changes": **Save and <verb>** (white; greyed with why while `save_ok` says no),
/// Keep editing (also Esc), Revert and <verb>. `what` = "This creature".
pub fn unsaved_prompt(
    ctx: &egui::Context,
    id: &str,
    what: &str,
    verb: &str,
    save_ok: Result<(), String>,
) -> Option<Unsaved> {
    let id = egui::Id::new(id);
    if crate::esc::closes(ctx, id) {
        return Some(Unsaved::Keep);
    }
    let mut out = None;
    egui::Window::new("Unsaved changes")
        .id(id)
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
        .show(ctx, |ui| {
            ui.label(format!("{what} has changes that aren't saved."));
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                let save = egui::Button::new(
                    egui::RichText::new(format!("Save and {verb}")).color(egui::Color32::BLACK),
                )
                .fill(egui::Color32::WHITE);
                let why = save_ok.as_ref().err().cloned().unwrap_or_default();
                if ui.add_enabled(save_ok.is_ok(), save).on_disabled_hover_text(why).clicked() {
                    out = Some(Unsaved::Save);
                }
                if ui.button("Keep editing").clicked() {
                    out = Some(Unsaved::Keep);
                }
                if ui.button(format!("Revert and {verb}")).clicked() {
                    out = Some(Unsaved::Revert);
                }
            });
        });
    out
}

/// Why a save can't go now (for the prompt): no sandbox, a blocker, a save running.
pub fn save_ok(ready: bool, blocker: Option<String>, busy: bool) -> Result<(), String> {
    if !ready {
        Err(crate::editing::NEEDS_SANDBOX.to_string())
    } else if let Some(b) = blocker {
        Err(b)
    } else if busy {
        Err("Saving…".to_string())
    } else {
        Ok(())
    }
}

/// A delete under way: waiting for what it would do, or what it would do.
pub enum Deleting {
    Checking(u32),
    Plan(Box<crate::creature_delete::DeletePlan>),
}

/// The delete prompt's answer.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum DeleteAnswer {
    Cancel,
    /// Delete it; `true` = with the lists only it uses.
    Delete(bool),
}

/// "Delete <Name>?" (`noun`: "creature", "object"): what goes either way, its lists (kept when
/// anything else uses them), what blocks it. **<Noun> and its lists** (white) │ Just the
/// <noun> │ Cancel (also Esc).
pub fn delete_prompt(
    ctx: &egui::Context,
    id: &str,
    noun: &str,
    state: &Deleting,
    busy: bool,
) -> Option<DeleteAnswer> {
    let id = egui::Id::new(id);
    if crate::esc::closes(ctx, id) {
        return Some(DeleteAnswer::Cancel);
    }
    let mut title = noun.to_string();
    if let Some(c) = title.get_mut(..1) {
        c.make_ascii_uppercase();
    }
    let amber = egui::Color32::from_rgb(240, 160, 80);
    let mut out = None;
    egui::Modal::new(id).show(ctx, |ui| {
        ui.set_width(560.0);
        let plan = match state {
            Deleting::Checking(entry) => {
                ui.heading(format!("Delete {noun} {entry}?"));
                ui.add_space(6.0);
                ui.label("Checking what points at it…");
                ui.add_space(8.0);
                if ui.button("Cancel").clicked() {
                    out = Some(DeleteAnswer::Cancel);
                }
                return;
            }
            Deleting::Plan(p) => p,
        };
        ui.heading(format!("Delete {} ({})?", plan.name, plan.entry));
        ui.add_space(6.0);
        let list = |ui: &mut egui::Ui, lines: &[String], color: Option<egui::Color32>| {
            for l in lines {
                let t = egui::RichText::new(format!("– {l}"));
                ui.label(match color {
                    Some(c) => t.color(c),
                    None => t,
                });
            }
        };
        crate::fields::scroll().max_height(380.0).show(ui, |ui| {
            if !plan.blockers.is_empty() {
                ui.label(
                    egui::RichText::new(format!(
                        "It can't be deleted yet: these point at it, and nothing may point at a \
                         deleted {noun}. Change them first."
                    ))
                    .color(amber),
                );
                list(ui, &plan.blockers, Some(amber));
                return;
            }
            ui.label(egui::RichText::new("Goes either way").strong());
            list(ui, &plan.always, None);
            ui.add_space(6.0);
            ui.label(egui::RichText::new("Its lists").strong());
            if plan.lists.is_empty() {
                ui.label(egui::RichText::new("It names no lists.").weak());
            }
            for l in &plan.lists {
                let line = if l.shared_with.is_empty() {
                    format!("{}: only it uses it, so it goes with \"{title} and its lists\"", l.title)
                } else {
                    let mut who: Vec<String> = l.shared_with.iter().take(3).cloned().collect();
                    if l.shared_with.len() > 3 {
                        who.push(format!("{} more", l.shared_with.len() - 3));
                    }
                    format!("{}: kept either way, also used by {}", l.title, who.join(", "))
                };
                let r = ui.label(format!("– {line}"));
                if l.shared_with.len() > 3 {
                    r.on_hover_text(l.shared_with.join("\n"));
                }
            }
            ui.label(
                egui::RichText::new(
                    "Shared drop lists and texts its lists use are kept (they don't point at it).",
                )
                .weak(),
            );
            if !plan.notes.is_empty() {
                ui.add_space(6.0);
                list(ui, &plan.notes, Some(amber));
            }
        });
        ui.add_space(8.0);
        ui.separator();
        ui.horizontal(|ui| {
            let ok = plan.blockers.is_empty() && !busy;
            let all = egui::Button::new(
                egui::RichText::new(format!("{title} and its lists")).color(egui::Color32::BLACK),
            )
            .fill(egui::Color32::WHITE);
            if ui
                .add_enabled(ok, all)
                .on_hover_text("Delete it and every list only it uses (one history entry: Undo puts it all back)")
                .on_disabled_hover_text("Change what points at it first")
                .clicked()
            {
                out = Some(DeleteAnswer::Delete(true));
            }
            let just_ok = ok && plan.just_blockers.is_empty();
            let just_why = plan
                .just_blockers
                .first()
                .cloned()
                .unwrap_or_else(|| "Change what points at it first".into());
            if ui
                .add_enabled(just_ok, egui::Button::new(format!("Just the {noun}")))
                .on_hover_text("Delete it and the rows that are only about it; its lists stay")
                .on_disabled_hover_text(just_why)
                .clicked()
            {
                out = Some(DeleteAnswer::Delete(false));
            }
            if ui.button("Cancel").clicked() {
                out = Some(DeleteAnswer::Cancel);
            }
        });
    });
    out
}
