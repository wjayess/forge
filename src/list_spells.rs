//! The list editor's spell list layout ([`crate::lists::SPELLS`]): one `creature_spells` row
//! with up to 8 spells side by side (`spellId_1` … `spellId_8`), shown as a table, a spell per
//! row, in slot order. Order is priority: about every 1.2 s the creature casts the first ready
//! spell (VMaNGOS `CreatureAI::DoSpellsListCasts`). Timers are seconds.
//!
//! A slot is in use when it has a spell or a chance (empty slots are all zeros); 🗑 moves the
//! slots below it up, and the row goes when its last spell does.

use std::collections::HashMap;

use bevy_egui::egui;

use crate::catalog::Lookup;
use crate::fields;
use crate::lists::{SPELLS, SPELL_SLOTS};
use crate::record::{int, set_int, set_text, Record};

/// A slot's columns, without the `_N` suffix.
const COLUMNS: &[&str] = &[
    "spellId",
    "probability",
    "castTarget",
    "targetParam1",
    "targetParam2",
    "castFlags",
    "delayInitialMin",
    "delayInitialMax",
    "delayRepeatMin",
    "delayRepeatMax",
    "scriptId",
];

/// Who a spell is cast at (VMaNGOS `TARGET_T_*`, the ones a unit's spell can use): (value,
/// name, first value's label, second value's label).
const TARGETS: &[(i64, &str, Option<&str>, Option<&str>)] = &[
    (0, "Itself", None, None),
    (1, "Its current target", None, None),
    (2, "Second on threat", None, None),
    (3, "Last on threat", None, None),
    (4, "Random enemy", None, None),
    (5, "Random enemy, not the top threat", None, None),
    (6, "Nearest enemy", None, None),
    (7, "Farthest enemy", None, None),
    (8, "Itself or its owner", None, None),
    (9, "Its owner", None, None),
    (10, "Nearest creature of an entry", Some("creature entry"), Some("within (yd)")),
    (11, "The creature with a guid", Some("guid"), None),
    (12, "A creature from instance data", Some("data field"), None),
    (16, "Random friend", Some("within (yd)"), Some("not its target (1 = yes)")),
    (17, "Most injured friend", Some("within (yd)"), Some("below health %")),
    (18, "Most injured friend, not its target", Some("within (yd)"), Some("below health %")),
    (19, "Friend missing a buff", Some("within (yd)"), Some("buff (spell id)")),
    (20, "Friend missing a buff, not its target", Some("within (yd)"), Some("buff (spell id)")),
    (21, "Friend under crowd control", Some("within (yd)"), None),
    (25, "Nearest player", Some("within (yd)"), None),
    (26, "Nearest hostile player", Some("within (yd)"), None),
    (27, "Nearest friendly player", Some("within (yd)"), None),
    (28, "Random creature of an entry", Some("creature entry"), Some("within (yd)")),
];

/// Cast flags (VMaNGOS `CastFlags`).
const FLAGS: &[(i64, &str)] = &[
    (0x1, "Interrupts its casting"),
    (0x2, "Triggered (free, instant)"),
    (0x4, "Forced (skips checks)"),
    (0x8, "Main ranged spell"),
    (0x10, "Only when it can't reach"),
    (0x20, "Only if the target lacks it"),
    (0x40, "Only in melee range"),
    (0x80, "Only out of melee range"),
    (0x100, "Only while the target casts"),
];

/// The table's column headings and what each means.
const HEADER: &[crate::listbox::Col] = &[
    ("#", ""),
    (
        "Spell",
        "The spell, and how it's cast:\nInterrupts its casting: stops what it's casting to cast this.\n\
         Triggered: cast for free and at once.\nForced: skips the usual checks.\nMain ranged spell: \
         what it casts instead of meleeing (casters keep their distance).\nThe \"Only …\" ones limit when \
         it's tried.\n\n\"then runs script N\": a creature_spells_scripts id run after the cast (steps \
         on hover, read only).",
    ),
    ("Chance", "When it's ready, the chance it's cast; else it waits its repeat time."),
    ("Cast at", "Who it's cast at; some choices take values below them (a range, an aura it must lack)."),
    (
        "Timing",
        "first after: seconds into the fight before it can first be cast (a random time between \
         the two).\nthen every: seconds between casts (a random time between the two).\n\nRed: \
         the first number is bigger than the second, so the server skips the spell.",
    ),
    ("Order", "Move it up or down the list (higher = tried first)."),
    ("", ""),
];

fn col(c: &str, k: usize) -> String {
    format!("{c}_{k}")
}

/// Whether slot `k` (1-based) is in use: a spell, or a chance (empty slots are all zeros).
fn used(row: &crate::history::Row, k: usize) -> bool {
    int(row, &col("spellId", k)) != 0 || int(row, &col("probability", k)) != 0
}

fn used_slots(row: &crate::history::Row) -> Vec<usize> {
    (1..=SPELL_SLOTS).filter(|&k| used(row, k)).collect()
}

/// Why the list can't be saved yet (the server would skip such a spell without a word).
pub(crate) fn blocker(edit: &Record) -> Option<String> {
    let row = edit.rows(SPELLS.table).first()?;
    for (n, k) in used_slots(row).into_iter().enumerate() {
        if int(row, &col("spellId", k)) == 0 {
            return Some("Pick the spell in the empty row".into());
        }
        for (what, min, max) in [
            ("first cast", "delayInitialMin", "delayInitialMax"),
            ("repeat", "delayRepeatMin", "delayRepeatMax"),
        ] {
            if int(row, &col(min, k)) > int(row, &col(max, k)) {
                return Some(format!(
                    "Spell {}: its {what} time's least is more than its most",
                    n + 1
                ));
            }
        }
    }
    None
}

/// Swaps two slots, or removes one (the slots below move up; the row goes with its last spell).
fn changes(edit: &mut Record, swap: Option<(usize, usize)>, remove: Option<usize>) {
    let table = SPELLS.table;
    if let Some((a, b)) = swap {
        let row = &mut edit.rows_mut(table)[0];
        for c in COLUMNS {
            let (x, y) = (int(row, &col(c, a)), int(row, &col(c, b)));
            set_int(row, &col(c, a), y);
            set_int(row, &col(c, b), x);
        }
    }
    if let Some(k) = remove {
        let row = &mut edit.rows_mut(table)[0];
        // The slots below move up; the last one empties.
        for j in k..SPELL_SLOTS {
            for c in COLUMNS {
                let v = int(row, &col(c, j + 1));
                set_int(row, &col(c, j), v);
            }
        }
        for c in COLUMNS {
            set_int(row, &col(c, SPELL_SLOTS), 0);
        }
        if used_slots(row).is_empty() {
            edit.rows_mut(table).clear();
        }
    }
}

/// The first free slot, and whether a slot waits for its spell.
fn room(edit: &Record) -> (Option<usize>, bool) {
    let table = SPELLS.table;
    let free = match edit.rows(table).first() {
        Some(row) => (1..=SPELL_SLOTS).find(|&k| !used(row, k)),
        None => Some(1),
    };
    let empty = edit
        .rows(table)
        .first()
        .is_some_and(|r| used_slots(r).iter().any(|&k| int(r, &col("spellId", k)) == 0));
    (free, empty)
}

/// A spell in slot `free` (chance 100, its current target, every 10–15 s); the list's row is
/// made first if it has none (described as `name`).
fn add(edit: &mut Record, free: Option<usize>, id: u32, name: &str) {
    let table = SPELLS.table;
    {
        if edit.rows(table).is_empty() {
            if let Some(mut row) = edit.new_row(table, &[("entry", id as i64)]) {
                // Empty slots are all zeros (the table's defaults say 100 and 1).
                for k in 1..=SPELL_SLOTS {
                    for c in COLUMNS {
                        set_int(&mut row, &col(c, k), 0);
                    }
                }
                set_text(&mut row, "name", name);
                edit.rows_mut(table).push(row);
            }
        }
        if let (Some(k), Some(row)) = (free, edit.rows_mut(table).first_mut()) {
            set_int(row, &col("probability", k), 100);
            set_int(row, &col("castTarget", k), 1);
            set_int(row, &col("delayRepeatMin", k), 10);
            set_int(row, &col("delayRepeatMax", k), 15);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn slot(
    cells: &mut crate::table::Cells,
    row: &mut crate::history::Row,
    k: usize,
    i: usize,
    n: usize,
    spells: &Lookup,
    scripts: &HashMap<u32, Vec<String>>,
    swap: &mut Option<(usize, usize)>,
) {
    let c = |name: &str| col(name, k);
    // Spell, its flags, its script.
    cells.cell(|ui| ui.vertical(|ui| {
        fields::id(ui, &format!("spell_list_spell{k}"), row, &c("spellId"), spells, 1);
        let flags = c("castFlags");
        let bits: Vec<(&str, i64, &str)> =
            FLAGS.iter().map(|(b, name)| (flags.as_str(), *b, *name)).collect();
        fields::tags(ui, &format!("spell_list_flags{k}"), row, &bits, &[]);
        let script = int(row, &c("scriptId"));
        if script != 0 {
            let steps = scripts
                .get(&(script as u32))
                .map_or_else(|| "No steps found".to_string(), |v| v.join("\n"));
            ui.label(egui::RichText::new(format!("then runs script {script}")).weak())
                .on_hover_text(format!("creature_spells_scripts (read only):\n{steps}"));
        }
    }));
    // Chance.
    cells.cell(|ui| {
        fields::number(ui, row, &c("probability"), (1, 100));
        ui.label("%");
    });
    // Target and its values.
    cells.cell(|ui| ui.vertical(|ui| {
        let t = int(row, &c("castTarget"));
        let found = TARGETS.iter().find(|x| x.0 == t);
        let shown = found.map_or_else(|| format!("type {t}"), |x| x.1.to_string());
        let mut pick = None;
        egui::ComboBox::from_id_salt(("spell_list_target", k))
            .selected_text(shown)
            .height(360.0)
            .show_ui(ui, |ui| {
                for x in TARGETS {
                    if ui.selectable_label(x.0 == t, x.1).clicked() && x.0 != t {
                        pick = Some(x.0);
                    }
                }
            });
        if let Some(t) = pick {
            set_int(row, &c("castTarget", ), t);
            set_int(row, &c("targetParam1"), 0);
            set_int(row, &c("targetParam2"), 0);
        }
        let found = TARGETS.iter().find(|x| x.0 == int(row, &c("castTarget")));
        for (label, column) in [
            (found.and_then(|x| x.2), c("targetParam1")),
            (found.and_then(|x| x.3), c("targetParam2")),
        ] {
            let Some(label) = label else { continue };
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new(label).weak());
                if label.contains("spell") {
                    fields::id(ui, &format!("{column}_id"), row, &column, spells, 1);
                } else {
                    fields::number(ui, row, &column, (0, 65535));
                }
            });
        }
    }));
    // Timing.
    cells.cell(|ui| ui.vertical(|ui| {
        for (label, min, max) in [
            ("first after", "delayInitialMin", "delayInitialMax"),
            ("then every", "delayRepeatMin", "delayRepeatMax"),
        ] {
            let bad = int(row, &c(min)) > int(row, &c(max));
            ui.horizontal(|ui| {
                if bad {
                    ui.colored_label(egui::Color32::from_rgb(240, 120, 100), label);
                } else {
                    ui.label(label);
                }
                fields::number(ui, row, &c(min), (0, 65535));
                ui.label("–");
                fields::number(ui, row, &c(max), (0, 65535));
                ui.label("s");
            });
        }
    }));
    // Order.
    cells.cell(|ui| {
        if ui
            .add_enabled(i > 0, egui::Button::new("⏶").small())
            .on_hover_text("Cast before the one above")
            .clicked()
        {
            *swap = Some((k - 1, k));
        }
        if ui
            .add_enabled(i + 1 < n, egui::Button::new("⏷").small())
            .on_hover_text("Cast after the one below")
            .clicked()
        {
            *swap = Some((k, k + 1));
        }
    });
}

/// The spell list as a list box (the creature editor's Fight): a spell per row in slot order
/// (Spell │ Chance │ Cast at │ Timing │ Order), + takes the first free slot, - removes the
/// picked one (the later ones move up). `header` goes after the title (Custom │ Same as …).
#[allow(clippy::too_many_arguments)]
pub(crate) fn spells_box(
    ui: &mut egui::Ui,
    edit: &mut Record,
    id: u32,
    spells: &Lookup,
    scripts: &HashMap<u32, Vec<String>>,
    name: &str,
    title: &str,
    help: &str,
    header: impl FnOnce(&mut egui::Ui),
) {
    let table = SPELLS.table;
    let slots = edit.rows(table).first().map(used_slots).unwrap_or_default();
    let (free, empty) = room(edit);
    let mut swap = None;
    let mut remove = None;
    let n = slots.len();
    let columns: Vec<crate::listbox::Col> = HEADER[1..HEADER.len() - 1].to_vec();
    let out = {
        let rows = edit.rows_mut(table);
        crate::listbox::list_box(
            ui,
            ("spells", id),
            title,
            help,
            header,
            &columns,
            0,
            n,
            |cells, i| {
                let k = slots[i];
                let row = &mut rows[0];
                slot(cells, row, k, i, n, spells, scripts, &mut swap);
            },
            if empty {
                crate::listbox::Plus::Off("Pick the spell in the empty row first")
            } else if free.is_none() {
                crate::listbox::Plus::Off("A list holds 8 spells at most")
            } else {
                crate::listbox::Plus::Button
            },
        )
    };
    if let Some(i) = out.remove {
        remove = slots.get(i).copied();
    }
    changes(edit, swap, remove);
    if out.add {
        add(edit, free, id, name);
    }
    // Its description (only the list's own note; the server doesn't use it).
    if let Some(row) = edit.rows_mut(table).first_mut() {
        ui.horizontal(|ui| {
            crate::help::label(ui, "Description", "A note on what the list is for (the server doesn't use it).");
            let w = (ui.available_width() - 20.0).clamp(160.0, 500.0);
            fields::line(ui, row, "name", w);
        });
    }
}
