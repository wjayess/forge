//! The New quest wizard (Quest editor › ✚ New quest): six short steps that make a simple,
//! working quest, written to the sandbox as one history entry ([`crate::quests::new_quest`]).
//! The quest editor then opens it for everything else.
//!
//! It shows over the editor as a modal (the editor behind is dimmed and takes no clicks).

use bevy_egui::egui;

use crate::catalog::{Catalogs, Lookup};
use crate::db::{Db, SpawnKind};
use crate::fields::{self, money_text};
use crate::quest_rewards as rewards;
use crate::history::Row;
use crate::quest_editor::Names;
use crate::quests::{DropSource, NewQuest};
use crate::record;

const STEPS: &[&str] = &["Basics", "Giver", "Objectives", "Texts", "Rewards", "Review"];
const ALLIANCE: i64 = 1 | 4 | 8 | 64;
const HORDE: i64 = 2 | 16 | 32 | 128;
/// `GAMEOBJECT_TYPE_QUESTGIVER`: the only object type the server takes as a quest giver.
pub const QUESTGIVER_OBJECT: u32 = 2;

#[derive(Clone, Copy, PartialEq, Eq, Default)]
enum Side {
    #[default]
    Both,
    Alliance,
    Horde,
}

/// The wizard's state: the quest being described, and where the user is.
#[derive(Default)]
pub struct Wizard {
    open: bool,
    step: usize,
    /// The furthest step reached (earlier ones can be clicked).
    reached: usize,
    error: Option<String>,

    entry: u32,
    title: String,
    level: i64,
    min_level: i64,
    min_auto: bool,
    side: Side,
    /// `ZoneOrSort` (negative = a quest category).
    zone: i64,

    /// (is a gameobject, entry).
    giver: (bool, u32),
    ender: (bool, u32),
    same_ender: bool,
    make_giver: bool,

    kills: Vec<(u32, i64)>,
    items: Vec<(u32, i64)>,
    /// Where the required items drop, for these items.
    drops: Vec<DropSource>,
    drops_for: Vec<u32>,

    details: String,
    objectives: String,
    objectives_auto: bool,
    progress: String,
    completion: String,

    /// The importance step ([`crate::quest_rewards::STEPS`]) and money choice
    /// ([`crate::quest_rewards::MONEY`]); they follow Blizzard's usual for the quest's shape
    /// until picked by hand (`rewards_picked`).
    xp_step: usize,
    money_choice: usize,
    rewards_picked: bool,
    choice: Vec<(u32, i64)>,
    fixed: Vec<(u32, i64)>,
    rep: (u32, i64),
    /// The reputation row was added (shown even before a faction is picked).
    rep_shown: bool,
}

impl Wizard {
    /// Start a new quest: a fresh form, the camera's zone and the selected NPC or object.
    pub fn start(
        &mut self,
        db: &mut Db,
        names: &Names,
        zone: Option<u32>,
        selected: Option<(SpawnKind, u32)>,
    ) {
        *self = Wizard {
            open: true,
            level: 1,
            min_level: 1,
            min_auto: true,
            zone: zone.map_or(0, i64::from),
            same_ender: true,
            make_giver: true,
            objectives_auto: true,
            ..Default::default()
        };
        self.giver = match selected {
            Some((SpawnKind::Creature, e)) => (false, e),
            Some((SpawnKind::GameObject, e)) if names.givers.name(e).is_some() => (true, e),
            _ => (false, 0),
        };
        db.ask_next_quest();
    }

    pub fn close(&mut self) {
        self.open = false;
    }

    fn ender(&self) -> (bool, u32) {
        if self.same_ender {
            self.giver
        } else {
            self.ender
        }
    }

    /// Blizzard's quests shaped like this one (a new quest stands alone: no chain yet).
    fn like(&self) -> rewards::Like {
        let objectives = self.kills.iter().chain(&self.items).any(|(e, _)| *e > 0);
        rewards::like(rewards::Shape { kind: if objectives { 2 } else { 0 }, pos: 0, typ: 0 })
    }

    fn quest(&self) -> NewQuest {
        let rows = |v: &[(u32, i64)]| -> Vec<(u32, i64)> {
            v.iter().filter(|(e, n)| *e > 0 && *n > 0).copied().collect()
        };
        NewQuest {
            entry: self.entry,
            title: self.title.trim().to_string(),
            level: self.level,
            min_level: self.min_level,
            races: match self.side {
                Side::Both => 0,
                Side::Alliance => ALLIANCE,
                Side::Horde => HORDE,
            },
            zone: self.zone,
            giver: self.giver,
            ender: self.ender(),
            make_giver: self.make_giver,
            kills: rows(&self.kills),
            items: rows(&self.items),
            details: self.details.clone(),
            objectives: self.objectives.clone(),
            progress: self.progress.clone(),
            completion: self.completion.clone(),
            xp: rewards::xp(self.level, self.xp_step).unwrap_or(0),
            max_money: rewards::max_level_money(self.level, self.xp_step).unwrap_or(0),
            money: rewards::money(self.level, self.money_choice).unwrap_or(0),
            choice: rows(&self.choice),
            fixed: rows(&self.fixed),
            rep: self.rep,
        }
    }

    /// Why this step can't go on yet, if it can't.
    fn blocker(&self, step: usize) -> Option<String> {
        match step {
            0 if self.title.trim().is_empty() => Some("Give it a title".into()),
            0 if self.entry == 0 => Some("Waiting for a free id…".into()),
            0 if self.min_level > self.level => {
                Some("The min level is above the quest level".into())
            }
            1 if self.giver.1 == 0 => Some("Pick who gives it".into()),
            1 if self.ender().1 == 0 => Some("Pick who takes it back".into()),
            2 if self.kills.iter().chain(&self.items).any(|(e, _)| *e == 0) => {
                Some("An objective has no creature or item picked".into())
            }
            _ => None,
        }
    }

    /// The quest-log line, from the objectives.
    fn suggested_objectives(&self, names: &Names) -> String {
        let mut parts = Vec::new();
        for (e, n) in self.kills.iter().filter(|(e, _)| *e > 0) {
            let name = names.creatures.name(*e).unwrap_or("?");
            parts.push(format!("kill {n} {name}"));
        }
        for (e, n) in self.items.iter().filter(|(e, _)| *e > 0) {
            let name = names.items.name(*e).unwrap_or("?");
            parts.push(format!("bring {n} {name}"));
        }
        let (object, id) = self.ender();
        let ender = if object { &names.givers } else { &names.creatures }
            .name(id)
            .unwrap_or("?")
            .to_string();
        if parts.is_empty() {
            return format!("Speak to {ender}.");
        }
        let mut text = match parts.len() {
            1 => parts[0].clone(),
            n => format!("{} and {}", parts[..n - 1].join(", "), parts[n - 1]),
        };
        if let Some(first) = text.get(..1) {
            text = first.to_uppercase() + &text[1..];
        }
        if self.items.iter().any(|(e, _)| *e > 0) {
            format!("{text} to {ender}.")
        } else {
            format!("{text}, then return to {ender}.")
        }
    }
}

/// Draw the wizard; returns the new quest's id once it's been added.
pub fn window(
    ctx: &egui::Context,
    w: &mut Wizard,
    names: &Names,
    cat: &Catalogs,
    db: &mut Db,
) -> Option<u32> {
    if !w.open {
        return None;
    }
    // The next free id, shown only: the DB worker picks it again on Create.
    if let Some(e) = db.next_quest {
        w.entry = e;
    }
    match db.quest_added.take() {
        Some(Ok(e)) => {
            w.open = false;
            return Some(e);
        }
        Some(Err(e)) => w.error = Some(e),
        None => {}
    }
    let wanted: Vec<u32> = w.items.iter().map(|(e, _)| *e).filter(|e| *e > 0).collect();
    if wanted != w.drops_for {
        db.ask_item_drops(wanted.clone());
        w.drops_for = wanted;
    }
    if let Some(d) = db.item_drops.take() {
        w.drops = d;
    }

    // Esc = Cancel.
    let mut cancel = crate::esc::closes(ctx, egui::Id::new("forge_new_quest"));
    let mut create = false;
    egui::Modal::new(egui::Id::new("forge_new_quest")).show(ctx, |ui| {
        ui.set_width(660.0);
        ui.set_height(540.0);
        ui.horizontal(|ui| {
            ui.heading("New quest");
            ui.add_space(12.0);
            for (i, name) in STEPS.iter().enumerate() {
                let text = format!("{} {name}", i + 1);
                let r = ui.add_enabled(
                    i <= w.reached,
                    egui::Button::selectable(w.step == i, text),
                );
                if r.clicked() {
                    w.step = i;
                }
            }
        });
        ui.separator();
        let footer = 34.0;
        let body_h = (ui.available_height() - footer).max(100.0);
        crate::fields::scroll()
            .id_salt("forge_new_quest_body")
            .auto_shrink([false, false])
            .max_height(body_h)
            .min_scrolled_height(body_h)
            .show(ui, |ui| match w.step {
                0 => basics(ui, w, cat),
                1 => giver(ui, w, names),
                2 => objectives(ui, w, names),
                3 => texts(ui, w, names),
                4 => rewards(ui, w, names, cat),
                _ => review(ui, w, names, cat),
            });
        ui.separator();
        ui.horizontal(|ui| {
            if ui.button("Cancel").on_hover_text("Close without adding anything").clicked() {
                cancel = true;
            }
            if let Some(e) = &w.error {
                ui.colored_label(egui::Color32::from_rgb(240, 120, 100), e);
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let last = w.step + 1 == STEPS.len();
                let blocker = w.blocker(w.step);
                if last {
                    let busy = db.quest_busy;
                    let ready = db.sandbox_ready();
                    let r = ui
                        .add_enabled(!busy && ready, egui::Button::new("✚ Create quest"))
                        .on_hover_text("Add it to the sandbox as one history entry")
                        .on_disabled_hover_text(if ready {
                            "Adding…"
                        } else {
                            crate::editing::NEEDS_SANDBOX
                        });
                    if r.clicked() {
                        create = true;
                    }
                } else {
                    let r = ui.add_enabled(blocker.is_none(), egui::Button::new("Next ⏵"));
                    if r.clicked() {
                        w.step += 1;
                        w.reached = w.reached.max(w.step);
                        enter_step(w, names);
                    }
                    if let Some(b) = &blocker {
                        ui.label(egui::RichText::new(b).weak());
                    }
                }
                if w.step > 0 && ui.button("⏴ Back").clicked() {
                    w.step -= 1;
                }
            });
        });
    });
    if cancel {
        w.open = false;
    }
    if create {
        // Every step must check out, not only this one.
        match (0..STEPS.len()).find_map(|s| w.blocker(s).map(|b| (s, b))) {
            Some((s, b)) => {
                w.step = s;
                w.error = Some(b);
            }
            None => {
                w.error = None;
                db.add_quest(w.quest());
            }
        }
    }
    None
}

/// Fill what a step suggests when it's first shown: the quest-log line, the usual rewards.
fn enter_step(w: &mut Wizard, names: &Names) {
    w.error = None;
    if w.step == 3 && w.objectives_auto {
        w.objectives = w.suggested_objectives(names);
    }
    if w.step == 4 && !w.rewards_picked {
        // What Blizzard's quests like this one mostly gave.
        let like = w.like();
        w.xp_step = like.usual_step();
        w.money_choice = usize::from(like.money * 2 > like.quests);
    }
}

/// An id picked from a lookup (the editor's id field on a one-value row).
fn pick(ui: &mut egui::Ui, salt: &str, v: &mut u32, lookup: &Lookup) -> bool {
    let mut row: Row = vec![("v".into(), mysql::Value::Int(*v as i64))];
    let changed = fields::id(ui, salt, &mut row, "v", lookup, 1);
    if changed {
        *v = record::int(&row, "v").max(0) as u32;
    }
    changed
}

fn grid(ui: &mut egui::Ui, salt: &str, body: impl FnOnce(&mut egui::Ui)) {
    egui::Grid::new(("forge_new_quest_grid", salt))
        .num_columns(2)
        .spacing([12.0, 6.0])
        .show(ui, body);
}

fn note(ui: &mut egui::Ui, text: &str) {
    ui.label(egui::RichText::new(text).weak());
}

fn basics(ui: &mut egui::Ui, w: &mut Wizard, cat: &Catalogs) {
    grid(ui, "basics", |ui| {
        crate::help::label(ui, "Title", "The quest's name, in the quest log and over the offer.");
        crate::tabbing::add(ui, egui::TextEdit::singleline(&mut w.title).desired_width(380.0));
        ui.end_row();
        crate::help::label(ui, "Quest id", "Its entry: the next free one, taken again when it's created.");
        crate::fields::next_free_id(ui, "new_quest_id", i64::from(w.entry));
        ui.end_row();
        crate::help::label(ui, "Quest level", "The quest's level: its colour in the log and its XP.");
        if crate::tabbing::add(ui, egui::DragValue::new(&mut w.level).range(1..=63))
            .changed()
            && w.min_auto
        {
            w.min_level = (w.level - 4).max(1);
        }
        ui.end_row();
        crate::help::label(ui, "Min level", "The lowest level that can take it. It follows the quest level minus 4, the game's usual gap, until you change it.");
        if crate::tabbing::add(ui, egui::DragValue::new(&mut w.min_level).range(1..=63)).changed() {
            w.min_auto = false;
        }
        ui.end_row();
        crate::help::label(ui, "Side", "Who can take it: both sides, or only the Alliance or Horde races.");
        ui.horizontal(|ui| {
            ui.radio_value(&mut w.side, Side::Both, "Both");
            ui.radio_value(&mut w.side, Side::Alliance, "Alliance");
            ui.radio_value(&mut w.side, Side::Horde, "Horde");
        });
        ui.end_row();
        crate::help::label(ui, "Zone or category", "Where the quest log files it: a zone, or a category such as a profession or class. It starts at the zone the camera is in.");
        ui.horizontal(|ui| {
            let mut category = w.zone < 0;
            ui.radio_value(&mut category, false, "Zone");
            ui.radio_value(&mut category, true, "Category");
            if category != (w.zone < 0) {
                w.zone = -w.zone;
            }
            let mut row: Row = vec![("z".into(), mysql::Value::Int(w.zone))];
            let (lookup, sign) = if category {
                (&cat.quest_sorts, -1)
            } else {
                (&cat.zones, 1)
            };
            if fields::id(ui, "new_quest_zone", &mut row, "z", lookup, sign) {
                w.zone = record::int(&row, "z");
            }
        });
        ui.end_row();
    });
}

/// One "who" picker: NPC or quest-giver object.
fn who(ui: &mut egui::Ui, salt: &str, v: &mut (bool, u32), names: &Names) {
    ui.horizontal(|ui| {
        let before = v.0;
        ui.radio_value(&mut v.0, false, "NPC");
        ui.radio_value(&mut v.0, true, "Object");
        if v.0 != before {
            v.1 = 0;
        }
        let lookup = if v.0 { &names.givers } else { &names.creatures };
        pick(ui, salt, &mut v.1, lookup);
    });
}

fn giver(ui: &mut egui::Ui, w: &mut Wizard, names: &Names) {
    grid(ui, "giver", |ui| {
        crate::help::label(ui, "Given by", "Who offers it: an NPC, or a quest-giver object (type 2; the server takes no other objects). Starts at the one selected in the world.");
        who(ui, "new_quest_giver", &mut w.giver, names);
        ui.end_row();
        crate::help::label(ui, "Taken back by", "Who it's turned in to: the same one, or another NPC or quest-giver object.");
        ui.vertical(|ui| {
            ui.checkbox(&mut w.same_ender, "The same one");
            if !w.same_ender {
                who(ui, "new_quest_ender", &mut w.ender, names);
            }
        });
        ui.end_row();
    });
    // NPCs without the quest-giver flag offer no quests.
    let mut lacking: Vec<&str> = Vec::new();
    for (object, id) in [w.giver, w.ender()] {
        if !object && id > 0 && !names.questgivers.contains(&id) {
            let n = names.creatures.name(id).unwrap_or("?");
            if !lacking.contains(&n) {
                lacking.push(n);
            }
        }
    }
    if !lacking.is_empty() {
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.checkbox(&mut w.make_giver, format!("Make {} a quest giver", lacking.join(" and ")));
            crate::help::mark(
                ui,
                "Sets the quest-giver flag on its creature template (in the same history entry). \
                 Without it the NPC offers no quests.",
            );
        });
        if !w.make_giver {
            ui.colored_label(
                egui::Color32::from_rgb(240, 160, 80),
                "Without the flag the quest won't show.",
            );
        }
    }
}

/// A list of (entry, count) rows with remove buttons and an add button, up to `max`.
fn entries(
    ui: &mut egui::Ui,
    salt: &str,
    list: &mut Vec<(u32, i64)>,
    lookup: &Lookup,
    max: usize,
    add: &str,
    mut below: impl FnMut(&mut egui::Ui, u32),
) {
    let mut remove = None;
    for (i, (e, n)) in list.iter_mut().enumerate() {
        ui.horizontal(|ui| {
            pick(ui, &format!("{salt}{i}"), e, lookup);
            ui.label("×");
            crate::tabbing::add(ui, egui::DragValue::new(n).range(1..=255));
            if ui.small_button("🗑").on_hover_text("Remove").clicked() {
                remove = Some(i);
            }
        });
        below(ui, *e);
    }
    if let Some(i) = remove {
        list.remove(i);
    }
    if list.len() < max && ui.small_button(add).clicked() {
        list.push((0, 1));
    }
}

fn objectives(ui: &mut egui::Ui, w: &mut Wizard, names: &Names) {
    crate::help::strong(ui, "Kill", "Creatures to kill, and how many (up to 4). Objects to use aren't offered here: they only count when the object itself is set up for the quest (the gameobject editor's job; add them in the quest editor afterwards).");
    entries(ui, "new_quest_kill", &mut w.kills, &names.creatures, 4, "+ Add a creature to kill", |_, _| {});
    ui.add_space(6.0);
    crate::help::strong(ui, "Collect", "Items to bring back, and how many (up to 4); they're taken when it's turned in. Where each drops shows beside it.");
    let drops = &w.drops;
    entries(ui, "new_quest_item", &mut w.items, &names.items, 4, "+ Add an item to collect", |ui, e| {
        if e == 0 {
            return;
        }
        let from: Vec<String> = drops
            .iter()
            .filter(|d| d.item == e)
            .take(4)
            .map(|d| {
                let l = if d.object { &names.objects } else { &names.creatures };
                format!("{} ({}%)", l.name(d.source).unwrap_or("?"), d.chance)
            })
            .collect();
        if from.is_empty() {
            ui.colored_label(
                egui::Color32::from_rgb(240, 160, 80),
                "Nothing drops it yet (loot is set in the loot editor, later).",
            );
        } else {
            note(ui, &format!("Drops from {}", from.join(", ")));
        }
    });
    ui.add_space(6.0);
    if w.kills.is_empty() && w.items.is_empty() {
        note(ui, "No objectives: the player just takes it to whoever takes it back.");
    }
}

fn texts(ui: &mut egui::Ui, w: &mut Wizard, names: &Names) {
    crate::help::strong(ui, "Description", "The story shown when the quest is offered.\n\nCodes: $N the player's name · $C class · $R race · $G male:female; · $B line break.");
    crate::tabbing::add(ui, egui::TextEdit::multiline(&mut w.details)
            .desired_rows(6)
            .desired_width(f32::INFINITY),
    );
    ui.horizontal(|ui| {
        crate::help::strong(
            ui,
            "Objectives",
            "The short summary under \"Quest Objectives\" in the quest log and the offer. Suggest writes one from the objectives.\n\nCodes: $N the player's name · $C class · $R race · $G male:female; · $B line break.",
        );
        if ui.small_button("Suggest").clicked() {
            w.objectives = w.suggested_objectives(names);
            w.objectives_auto = true;
        }
    });
    if crate::tabbing::add(ui, egui::TextEdit::multiline(&mut w.objectives)
                .desired_rows(2)
                .desired_width(f32::INFINITY),
        )
        .changed()
    {
        w.objectives_auto = false;
    }
    crate::help::strong(ui, "Progress", "What the ender says when spoken to before the quest is done.\n\nCodes: $N the player's name · $C class · $R race · $G male:female; · $B line break.");
    crate::tabbing::add(ui, egui::TextEdit::multiline(&mut w.progress)
            .desired_rows(3)
            .desired_width(f32::INFINITY),
    );
    crate::help::strong(ui, "Completion", "What the ender says when the quest is turned in, above the rewards.\n\nCodes: $N the player's name · $C class · $R race · $G male:female; · $B line break.");
    crate::tabbing::add(ui, egui::TextEdit::multiline(&mut w.completion)
            .desired_rows(4)
            .desired_width(f32::INFINITY),
    );
}

/// "1× · 18s".
fn money_label(level: i64, choice: usize) -> String {
    match choice {
        0 => "None".to_string(),
        c => format!("{} · {}", rewards::MONEY[c].0, money_text(rewards::money(level, c).unwrap_or(0))),
    }
}

fn rewards(ui: &mut egui::Ui, w: &mut Wizard, names: &Names, cat: &Catalogs) {
    grid(ui, "rewards", |ui| {
        let like = w.like();
        crate::help::label(ui, "Importance", "How much the quest matters in its story; it sets the XP to Blizzard's amount for that step at the quest's level. Hover the box for how Blizzard rated quests like this one.");
        ui.horizontal(|ui| {
            let before = w.xp_step;
            egui::ComboBox::from_id_salt("forge_new_quest_step")
                .selected_text(rewards::step_name(w.xp_step))
                .show_ui(ui, |ui| {
                    for s in 0..rewards::STEPS.len() {
                        let xp = rewards::xp(w.level, s).unwrap_or(0);
                        ui.selectable_value(&mut w.xp_step, s, format!("{} · {xp} XP", rewards::step_name(s)))
                            .on_hover_text(rewards::STEPS[s].1);
                    }
                })
                .response
                .on_hover_text(format!("Blizzard's {}: {}", like.what, like.top()));
            if w.xp_step != before {
                w.rewards_picked = true;
            }
            ui.label(format!("{} XP", rewards::xp(w.level, w.xp_step).unwrap_or(0)));
        });
        ui.end_row();
        crate::help::label(ui, "Money", "Money for turning it in, as a multiple of what Blizzard's quests of this level usually gave. Hover the box for how often Blizzard gave money for quests like this.");
        ui.horizontal(|ui| {
            let before = w.money_choice;
            egui::ComboBox::from_id_salt("forge_new_quest_money")
                .selected_text(money_label(w.level, w.money_choice))
                .show_ui(ui, |ui| {
                    for c in 0..rewards::MONEY.len() {
                        ui.selectable_value(&mut w.money_choice, c, money_label(w.level, c));
                    }
                })
                .response
                .on_hover_text(format!(
                    "Blizzard gave money in {}% of {}",
                    like.money * 100 / like.quests.max(1),
                    like.what
                ));
            if w.money_choice != before {
                w.rewards_picked = true;
            }
        });
        ui.end_row();
        if w.rep_shown || w.rep.0 > 0 {
            crate::help::label(ui, "Reputation", "Reputation with a faction for turning it in.");
            ui.horizontal(|ui| {
                pick(ui, "new_quest_rep", &mut w.rep.0, &cat.factions);
                ui.label("+");
                crate::tabbing::add(ui, egui::DragValue::new(&mut w.rep.1).range(-100_000..=100_000));
                if ui.small_button("🗑").on_hover_text("Remove").clicked() {
                    w.rep = (0, 0);
                    w.rep_shown = false;
                }
            });
            ui.end_row();
        }
    });
    if !w.rep_shown && w.rep.0 == 0 && ui.small_button("+ Add a reputation reward").clicked() {
        w.rep_shown = true;
    }
    ui.add_space(6.0);
    ui.label(egui::RichText::new("Choose one of").strong());
    entries(ui, "new_quest_choice", &mut w.choice, &names.items, 6, "+ Add a choice", |_, _| {});
    ui.add_space(6.0);
    ui.label(egui::RichText::new("Always given").strong());
    entries(ui, "new_quest_fixed", &mut w.fixed, &names.items, 4, "+ Add an item", |_, _| {});
}

fn review(ui: &mut egui::Ui, w: &mut Wizard, names: &Names, cat: &Catalogs) {
    let q = w.quest();
    let who = |(object, id): (bool, u32)| {
        let l = if object { &names.givers } else { &names.creatures };
        format!(
            "{} {} ({id})",
            if object { "object" } else { "NPC" },
            l.name(id).unwrap_or("?")
        )
    };
    let list = |v: &[(u32, i64)], l: &Lookup| {
        v.iter()
            .map(|(e, n)| format!("{n} × {} ({e})", l.name(*e).unwrap_or("?")))
            .collect::<Vec<_>>()
            .join(", ")
    };
    let place = if q.zone < 0 {
        cat.quest_sorts.name((-q.zone) as u32)
    } else {
        cat.zones.name(q.zone as u32)
    }
    .unwrap_or("none");
    grid(ui, "review", |ui| {
        let mut line = |k: &str, v: String| {
            ui.label(egui::RichText::new(k).strong());
            ui.label(v);
            ui.end_row();
        };
        line("Quest", format!("{} ({})", q.title, q.entry));
        line("Level", format!("{}, from level {}", q.level, q.min_level));
        line(
            "Side",
            match w.side {
                Side::Both => "Both",
                Side::Alliance => "Alliance",
                Side::Horde => "Horde",
            }
            .into(),
        );
        line("Zone or category", place.into());
        line("Given by", who(q.giver));
        line("Taken back by", who(q.ender));
        if !q.kills.is_empty() {
            line("Kill", list(&q.kills, &names.creatures));
        }
        if !q.items.is_empty() {
            line("Collect", list(&q.items, &names.items));
        }
        line("Objectives", q.objectives.clone());
        line("XP and money", format!("{} XP, {}", q.xp, money_text(q.money)));
        if !q.choice.is_empty() {
            line("Choose one of", list(&q.choice, &names.items));
        }
        if !q.fixed.is_empty() {
            line("Always given", list(&q.fixed, &names.items));
        }
        if q.rep.0 > 0 {
            line(
                "Reputation",
                format!("{:+} {}", q.rep.1, cat.factions.name(q.rep.0).unwrap_or("?")),
            );
        }
    });
    ui.add_space(8.0);
    note(
        ui,
        &format!(
            "Written to the sandbox as one history entry, \"Add quest {} ({})\": its quest row \
             (patch 0, so every patch has it) and who gives and takes it{}. Edit › Undo \
             removes all of it. The quest editor opens it afterwards.",
            q.title,
            q.entry,
            if q.make_giver {
                ", plus the quest-giver flag where it's missing"
            } else {
                ""
            }
        ),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_objective_line_reads_like_the_game() {
        let names = Names {
            creatures: Lookup::new(vec![(6, "Kobold Vermin".into()), (197, "Marshal McBride".into())]),
            items: Lookup::new(vec![(772, "Large Candle".into())]),
            ..Default::default()
        };
        let mut w = Wizard {
            giver: (false, 197),
            same_ender: true,
            kills: vec![(6, 10)],
            ..Default::default()
        };
        assert_eq!(
            w.suggested_objectives(&names),
            "Kill 10 Kobold Vermin, then return to Marshal McBride."
        );
        w.items = vec![(772, 8)];
        assert_eq!(
            w.suggested_objectives(&names),
            "Kill 10 Kobold Vermin and bring 8 Large Candle to Marshal McBride."
        );
        w.kills.clear();
        w.items.clear();
        assert_eq!(w.suggested_objectives(&names), "Speak to Marshal McBride.");
    }
}
