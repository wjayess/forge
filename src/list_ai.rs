//! The list editor's AI events layout ([`crate::lists::AI_EVENTS`]): a creature's
//! `creature_ai_events` rows (VMaNGOS EventAI, used when its AI is "EventAI"). Each event is
//! when (a type and its values), how often (chance, repeat timer), and what it does: up to three
//! `creature_ai_scripts` ids, whose steps are shown read only (they have no primary key, so
//! Publish couldn't carry them). Times are stored in milliseconds and shown in seconds.

use std::collections::HashMap;

use bevy_egui::egui;

use crate::catalog::Lookup;
use crate::copy::copy_icon;
use crate::fields;
use crate::history::Row;
use crate::lists::{AiInfo, AI_EVENTS};
use crate::record::{int, set_int, set_text, Record};

const WARN: egui::Color32 = egui::Color32::from_rgb(230, 170, 60);
const BAD: egui::Color32 = egui::Color32::from_rgb(240, 120, 100);

/// What an event value is.
#[derive(Clone, Copy, PartialEq, Eq)]
enum P {
    Pct,
    Spell,
    Yd,
    Num,
    /// 0 / 1.
    YesNo,
    /// Who it sees (`ULR_*`).
    Reaction,
}

/// One event type (VMaNGOS `EventAI_Type`): its values (param number 1–4, label, kind), and
/// which params are a "first after" and a "then every" min–max pair (milliseconds).
struct Type {
    id: i64,
    name: &'static str,
    params: &'static [(usize, &'static str, P)],
    first: Option<usize>,
    repeat: Option<usize>,
}

const fn t(
    id: i64,
    name: &'static str,
    params: &'static [(usize, &'static str, P)],
    first: Option<usize>,
    repeat: Option<usize>,
) -> Type {
    Type { id, name, params, first, repeat }
}

const PCT: &[(usize, &str, P)] = &[(1, "at most", P::Pct), (2, "at least", P::Pct)];
const AURA: &[(usize, &str, P)] = &[(1, "aura", P::Spell), (2, "stacks", P::Num)];
const CREATURE: &[(usize, &str, P)] = &[(1, "creature entry (0 = any)", P::Num)];

const TYPES: &[Type] = &[
    t(0, "In combat, on a timer", &[], Some(1), Some(3)),
    t(1, "Out of combat, on a timer", &[], Some(1), Some(3)),
    t(2, "Its health is in a range", PCT, None, Some(3)),
    t(3, "Its mana is in a range", PCT, None, Some(3)),
    t(4, "It's pulled (aggro)", &[], None, None),
    t(5, "It kills", &[(3, "players only", P::YesNo)], None, Some(1)),
    t(6, "It dies", &[], None, None),
    t(7, "It evades (resets)", &[], None, None),
    t(8, "It's hit by a spell", &[(1, "spell (0 = any)", P::Spell), (2, "school mask", P::Num)], None, Some(3)),
    t(9, "Its target is in range", &[(1, "from (yd)", P::Yd), (2, "to (yd)", P::Yd)], None, Some(3)),
    t(10, "It sees someone, out of combat", &[(1, "who", P::Reaction), (2, "within (yd)", P::Yd)], None, Some(3)),
    t(11, "It spawns", &[], None, None),
    t(12, "Its target's health is in a range", PCT, None, Some(3)),
    t(13, "Its target casts", &[], None, Some(1)),
    t(14, "A friend is hurt", &[(1, "health missing", P::Num), (2, "within (yd)", P::Yd)], None, Some(3)),
    t(15, "A friend is crowd-controlled", &[(2, "within (yd)", P::Yd)], None, Some(3)),
    t(16, "A friend lacks a buff", &[(1, "buff", P::Spell), (2, "within (yd)", P::Yd)], None, Some(3)),
    t(17, "It summons a creature", CREATURE, None, Some(2)),
    t(18, "Its target's mana is in a range", PCT, None, Some(3)),
    t(19, "A quest is accepted from it", &[(1, "quest", P::Num)], None, None),
    t(20, "A quest is turned in to it", &[], None, None),
    t(21, "It's back home after evading", &[], None, None),
    t(22, "A player emotes at it", &[(1, "text emote id", P::Num)], None, None),
    t(23, "It has an aura", AURA, None, Some(3)),
    t(24, "Its target has an aura", AURA, None, Some(3)),
    t(25, "A creature it summoned dies", CREATURE, None, Some(2)),
    t(26, "A creature it summoned despawns", CREATURE, None, Some(2)),
    t(27, "It lacks an aura", AURA, None, Some(3)),
    t(28, "Its target lacks an aura", AURA, None, Some(3)),
    t(29, "It reaches a point", &[(1, "motion type", P::Num), (2, "point id", P::Num)], None, Some(3)),
    t(30, "It leaves combat", &[], None, None),
    t(31, "A script sends an event", &[(1, "event id", P::Num), (2, "data", P::Num)], None, None),
    t(32, "A group member dies", &[(1, "creature entry", P::Num), (2, "only the leader", P::YesNo)], None, None),
    t(33, "Its target is rooted", &[], None, Some(1)),
    t(34, "It's hit by an aura type", &[(1, "aura type", P::Num)], None, Some(3)),
    t(35, "It notices a stealthed player", &[], None, Some(1)),
    t(36, "Its spell hits its target", &[(1, "spell (0 = any)", P::Spell), (2, "school mask", P::Num)], None, Some(3)),
];

/// Event flags shown as tags (repeat has its own checkbox; VMaNGOS `EventFlags`).
const FLAGS: &[(i64, &str)] = &[
    (0x2, "Runs one script at random"),
    (0x4, "Not while casting"),
    (0x8, "Cooldown only if it worked"),
    (0x10, "Debug builds only"),
];
const REPEATS: i64 = 0x1;

const PHASES: [&str; 8] =
    ["phase 0", "phase 1", "phase 2", "phase 3", "phase 4", "phase 5", "phase 6", "phase 7"];

fn kind_of(row: &Row) -> Option<&'static Type> {
    let t = int(row, "event_type");
    TYPES.iter().find(|x| x.id == t)
}

fn p(n: usize) -> String {
    format!("event_param{n}")
}

/// Why the events can't be saved yet.
pub(crate) fn blocker(edit: &Record) -> Option<String> {
    for r in edit.rows(AI_EVENTS.table) {
        let id = int(r, "id");
        if (1..=3).all(|k| int(r, &format!("action{k}_script")) == 0) {
            return Some(format!("Event {id} does nothing: give it a script"));
        }
        let Some(t) = kind_of(r) else { continue };
        let mut pairs: Vec<usize> = t.first.into_iter().chain(t.repeat).collect();
        if t.params.first().is_some_and(|x| x.2 == P::Pct) {
            // "at most" ≥ "at least".
            if int(r, &p(1)) < int(r, &p(2)) {
                return Some(format!("Event {id}: its \"at most\" is below its \"at least\""));
            }
        }
        if t.params.iter().any(|x| x.2 == P::Yd) && t.id == 9 {
            pairs.push(1);
        }
        for a in pairs {
            if int(r, &p(a)) > int(r, &p(a + 1)) {
                return Some(format!("Event {id}: a range's first number is above its second"));
            }
        }
    }
    None
}

/// The events as one framed box (the creature editor's Behaviour): `title` with `help` behind
/// its ?, `header` after it, then an inner box per event and "+ Add event".
#[allow(clippy::too_many_arguments)]
pub(crate) fn events_box(
    ui: &mut egui::Ui,
    edit: &mut Record,
    id: u32,
    info: &AiInfo,
    scripts: &HashMap<u32, Vec<String>>,
    spells: &Lookup,
    name: &str,
    title: &str,
    help: &str,
    header: impl FnOnce(&mut egui::Ui),
) {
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
            body(ui, edit, id, info, scripts, spells, name);
        });
}

/// An inner box per event, then "+ Add event".
fn body(
    ui: &mut egui::Ui,
    edit: &mut Record,
    id: u32,
    info: &AiInfo,
    scripts: &HashMap<u32, Vec<String>>,
    spells: &Lookup,
    name: &str,
) {
    let table = AI_EVENTS.table;
    let mut remove = None;
    let n = edit.rows(table).len();
    if n == 0 {
        ui.label(egui::RichText::new("No events.").weak());
    }
    for i in 0..n {
        let row = &mut edit.rows_mut(table)[i];
        let eid = int(row, "id");
        ui.push_id(("ai_event", eid), |ui| {
            egui::Frame::group(ui.style()).show(ui, |ui| {
                ui.set_width(ui.available_width());
                if event(ui, row, info, scripts, spells) {
                    remove = Some(i);
                }
            });
        });
        ui.add_space(6.0);
    }
    if let Some(i) = remove {
        edit.rows_mut(table).remove(i);
    }
    let used: Vec<i64> = edit.rows(table).iter().map(|r| int(r, "id")).collect();
    let free = info.free_ids.iter().copied().find(|x| !used.contains(&i64::from(*x)));
    let r = ui
        .add_enabled(free.is_some(), egui::Button::new("+ Add event").small())
        .on_hover_text("A new event: in combat, first after 5–10 s, then every 10–15 s")
        .on_disabled_hover_text("No free event id left: save, then add more");
    if let (true, Some(eid)) = (r.clicked(), free) {
        if let Some(mut row) =
            edit.new_row(table, &[("id", i64::from(eid)), ("creature_id", i64::from(id))])
        {
            set_int(&mut row, "event_type", 0);
            set_int(&mut row, "event_chance", 100);
            set_int(&mut row, "event_flags", REPEATS);
            for (k, v) in [(1, 5000), (2, 10000), (3, 10000), (4, 15000)] {
                set_int(&mut row, &p(k), v);
            }
            set_text(&mut row, "comment", &format!("{name} - {}", TYPES[0].name));
            edit.rows_mut(table).push(row);
        }
    }
}

/// One event's box; returns whether 🗑 was clicked.
fn event(
    ui: &mut egui::Ui,
    row: &mut Row,
    info: &AiInfo,
    scripts: &HashMap<u32, Vec<String>>,
    spells: &Lookup,
) -> bool {
    let eid = int(row, "id");
    let mut removed = false;
    // Line 1: id, when, chance, 🗑.
    ui.horizontal(|ui| {
        ui.label(egui::RichText::new(format!("Event {eid}")).strong());
        copy_icon(ui, ("ai_event_id", eid), eid.to_string());
        ui.label("when");
        let now = int(row, "event_type");
        let shown = kind_of(row).map_or_else(|| format!("type {now}"), |t| t.name.to_string());
        let mut pick = None;
        egui::ComboBox::from_id_salt("type")
            .selected_text(shown)
            .width(240.0)
            .height(400.0)
            .show_ui(ui, |ui| {
                for x in TYPES {
                    if ui.selectable_label(x.id == now, x.name).clicked() && x.id != now {
                        pick = Some(x);
                    }
                }
            });
        crate::help::mark(
            ui,
            "What sets the event off: in combat, health below a percent, a spell hitting it, its death, \
             and so on. The values on the next line depend on the type.",
        );
        if let Some(x) = pick {
            set_int(row, "event_type", x.id);
            for k in 1..=4 {
                set_int(row, &p(k), 0);
            }
            if x.id <= 1 {
                for (k, v) in [(1, 5000), (2, 10000), (3, 10000), (4, 15000)] {
                    set_int(row, &p(k), v);
                }
            }
        }
        ui.label("chance");
        fields::number(ui, row, "event_chance", (0, 100));
        ui.label("%");
        crate::help::mark(ui, "The chance it happens each time it could.");
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.small_button("🗑").on_hover_text("Remove this event").clicked() {
                removed = true;
            }
        });
    });
    let Some(t) = kind_of(row) else {
        ui.colored_label(WARN, "An event type forge doesn't know: its values are in the table.");
        return removed;
    };
    // Line 2: its values and timers.
    let has_values = !t.params.is_empty() || t.first.is_some() || t.repeat.is_some();
    if has_values {
        ui.horizontal_wrapped(|ui| {
            for &(n, label, kind) in t.params {
                ui.label(egui::RichText::new(label).weak());
                value(ui, row, n, kind, spells);
                ui.add_space(8.0);
            }
            if t.id == 9 {
                ui.label(egui::RichText::new("(yd)").weak());
            }
        });
        if let Some(a) = t.first {
            pair(ui, row, a, "first after", "Seconds before it can first happen (a random time between the two).");
        }
        if let Some(a) = t.repeat {
            ui.horizontal(|ui| {
                let mut on = int(row, "event_flags") & REPEATS != 0;
                if ui
                    .checkbox(&mut on, "repeats")
                    .changed()
                {
                    let f = int(row, "event_flags");
                    set_int(row, "event_flags", if on { f | REPEATS } else { f & !REPEATS });
                }
                if on {
                    pair_inline(ui, row, a, "every", "Seconds before it can happen again (a random time between the two).");
                } else {
                    crate::help::mark(ui, "Off: it happens once, until the creature resets (leaves combat, respawns).");
                }
            });
        }
    }
    // Line 3: what it does.
    ui.horizontal_wrapped(|ui| {
        ui.label("does");
        for k in 1..=3 {
            let c = format!("action{k}_script");
            fields::number(ui, row, &c, (0, i64::from(u32::MAX)));
            let s = int(row, &c);
            if s != 0 {
                match scripts.get(&(s as u32)) {
                    Some(steps) => {
                        let n = steps.len();
                        ui.label(
                            egui::RichText::new(if n == 1 { "1 step".into() } else { format!("{n} steps") })
                                .weak(),
                        )
                        .on_hover_text(format!("creature_ai_scripts {s} (read only):\n{}", steps.join("\n")));
                    }
                    None => {
                        ui.colored_label(WARN, "no steps found");
                    }
                }
            }
            ui.add_space(8.0);
        }
        crate::help::mark(
            ui,
            "What it does: up to three creature_ai_scripts ids, run in order; 0 = none. Steps show \
             on hover (read only here).",
        );
    });
    // Line 4: flags, phases, condition.
    let bits: Vec<(&str, i64, &str)> = FLAGS.iter().map(|(b, n)| ("event_flags", *b, *n)).collect();
    ui.horizontal(|ui| {
        fields::tags(ui, "flags", row, &bits, &[]);
        crate::help::mark(
            ui,
            "Runs one script at random: only one of its three scripts runs, picked at random.\n\
             Not while casting: waits while the creature casts.\nCooldown only if it worked: \
             the repeat timer restarts only when a script ran.\nDebug builds only: never on a \
             normal server.",
        );
    });
    ui.horizontal_wrapped(|ui| {
        crate::help::heading(ui, "not in", "The phases (set by its scripts) in which this event never happens.");
        let phases: Vec<(&str, i64, &str)> =
            PHASES.iter().enumerate().map(|(i, n)| ("event_inverse_phase_mask", 1i64 << i, *n)).collect();
        fields::tags(ui, "phases", row, &phases, &[]);
        let other = int(row, "event_inverse_phase_mask") & !0xff;
        if other != 0 {
            ui.colored_label(WARN, format!("+ phases above 7 (mask {other:#x})"));
        }
    });
    ui.horizontal(|ui| {
        crate::help::heading(ui, "only if condition", "A conditions id that must hold for it to happen; 0 = none.");
        fields::number(ui, row, "condition_id", (0, 16_777_215));
        let c = int(row, "condition_id");
        if c != 0 {
            match info.conditions.get(&(c as u32)) {
                Some(text) => {
                    ui.label(egui::RichText::new(text).weak());
                }
                None => {
                    ui.label(egui::RichText::new("(read when the list opens)").weak());
                }
            }
        } else {
            ui.label(egui::RichText::new("none").weak());
        }
    });
    // Line 5: the note.
    ui.horizontal(|ui| {
        crate::help::heading(ui, "note", "What the event is for (the server doesn't use it).");
        let w = (ui.available_width() - 10.0).max(160.0);
        fields::line(ui, row, "comment", w);
    });
    removed
}

/// One event value.
fn value(ui: &mut egui::Ui, row: &mut Row, n: usize, kind: P, spells: &Lookup) {
    let c = p(n);
    match kind {
        P::Pct => {
            fields::number(ui, row, &c, (0, 100));
            ui.label("%");
        }
        P::Spell => {
            fields::id(ui, &format!("ai_{c}"), row, &c, spells, 1);
        }
        P::Yd | P::Num => {
            fields::number(ui, row, &c, (0, i64::from(i32::MAX)));
        }
        P::YesNo => {
            let mut on = int(row, &c) != 0;
            if ui.checkbox(&mut on, "").changed() {
                set_int(row, &c, i64::from(on));
            }
        }
        P::Reaction => {
            const WHO: [&str; 3] = ["anyone", "hostile", "not hostile"];
            let v = int(row, &c);
            let shown = WHO.get(v as usize).map_or_else(|| format!("{v}"), |s| s.to_string());
            egui::ComboBox::from_id_salt(("who", n)).selected_text(shown).show_ui(ui, |ui| {
                for (i, w) in WHO.iter().enumerate() {
                    if ui.selectable_label(v == i as i64, *w).clicked() {
                        set_int(row, &c, i as i64);
                    }
                }
            });
        }
    }
}

/// "first after a–b s" on its own line.
fn pair(ui: &mut egui::Ui, row: &mut Row, a: usize, label: &str, hover: &str) {
    ui.horizontal(|ui| pair_inline(ui, row, a, label, hover));
}

fn pair_inline(ui: &mut egui::Ui, row: &mut Row, a: usize, label: &str, hover: &str) {
    let bad = int(row, &p(a)) > int(row, &p(a + 1));
    if bad {
        ui.colored_label(BAD, label);
    } else {
        ui.label(label);
    }
    crate::help::mark(ui, &format!("{hover}\n\nRed: the first number is bigger than the second."));
    seconds(ui, row, &p(a));
    ui.label("–");
    seconds(ui, row, &p(a + 1));
    ui.label("s");
}

/// A millisecond column shown in seconds (0.1 s steps).
fn seconds(ui: &mut egui::Ui, row: &mut Row, column: &str) {
    let mut s = int(row, column) as f64 / 1000.0;
    let r = ui.add(
        egui::DragValue::new(&mut s)
            .range(0.0..=2_000_000.0)
            .max_decimals(1)
            .speed(0.0),
    );
    crate::tabbing::field(ui, &r);
    if r.changed() {
        set_int(row, column, (s * 1000.0).round() as i64);
    }
}
