//! Editors › Displays…: a creature display (`CreatureDisplayInfo.dbc` row) and what goes with it,
//! built on the editor template ([`crate::editor_shell`]): every display on the left (search by
//! id, model or a creature wearing it), the open one on the right with a live preview beside its
//! tabs (General · Look · Server · Advanced).
//!
//! A display lives on both sides: its look and click voice are client tables (saved as forge's
//! patch in the sandbox's client and as VMaNGOS' copies, [`crate::displays`]), its size and speeds
//! for the server are `creature_display_info_addon` rows. Save writes both as one history entry;
//! the world's creatures wearing it re-place. Leaving with unsaved changes asks first.
//!
//! The preview ([`crate::models::ModelPreview`]) is the edited display drawn by the same pieces
//! as the world's creatures, so what it shows is what the world will show after Save.

use std::cell::Cell;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::sync::Arc;

use bevy::prelude::*;
use bevy_egui::{egui, EguiContexts};

use crate::catalog::Lookup;
use crate::db::Db;
use crate::displays::{DisplayCatalog, DisplayRecord, DisplaySummary, ADDON, EXTRA, INFO};
use crate::editor_shell::{self as shell, end_section, heading, Tabs};
use crate::facets::{self, Facet, Shown};
use crate::fields;
use crate::history::Row;
use crate::models::{ModelPreview, PreviewStatus, PreviewWant};
use crate::record::{self, float, int, set_int, text, Record};

pub struct DisplayEditorPlugin;

impl Plugin for DisplayEditorPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<DisplayEditor>();
    }
}

const WARN: egui::Color32 = egui::Color32::from_rgb(240, 200, 90);
const LIST_WIDTH: f32 = 300.0;
/// The preview column's width (the details' minimum on the right of a split).
const PREVIEW_W: f32 = 360.0;
const PREVIEW_HELP: &str = "The display as it is now, edits included, drawn as the world draws \
    creatures. It stands where the camera is in the world, so it's lit like that place.\n\nDrag \
    it with the left mouse button to turn it (left and right) or look over and under it (up and \
    down, up to 70°), with the right one to slide the view (never far from \
    the model); scroll over it to zoom. Recenter puts the view back. Enlarge shows it big, with \
    the same controls.\n\nNot shown: opacity (forge draws every creature solid).";
/// The editor's width, × forge's window (wider than the others, for the preview).
const WINDOW_WIDTH: f32 = 0.75;

/// The display editor's state.
#[derive(Resource, Default)]
pub struct DisplayEditor {
    pub open: bool,
    /// An ✏ elsewhere (the creature editor's Displays): open with this display.
    pub open_request: Option<u32>,
    /// A creature an ✏ asked for, handed to the creature editor once this one has closed.
    pub creature_wanted: Option<u32>,
    /// Closed to make way for another window: [`crate::windows`] opens it.
    pub then_open: Option<crate::windows::Win>,
    search: shell::ListSearch,
    tab: Tab,
    find: String,
    open_other: bool,
    /// [`Db::history_gen`] when the display was last read: an undo or redo re-reads it.
    gen: u64,
    selected: Option<u32>,
    loaded: Option<DisplayRecord>,
    edit: Option<Record>,
    /// Its one `CreatureDisplayInfo` row (the header's patch picker wants an index).
    row: usize,
    ask: Option<Leave>,
    after_save: Option<Leave>,
    asked: bool,
    /// Its humanoid look is shared with other displays and was changed: `Some(true)` = change it
    /// for all of them, `Some(false)` = it got a look of its own.
    extra_choice: Option<bool>,
    /// The look's baked-over values last frame ([`follow_bake`]); `None` = just loaded.
    bake_seen: Option<Vec<i64>>,
    /// The creature whose ✏ opened it (entry, name, display column): Save can make a copy just
    /// for it. Cleared when another display is opened from the list.
    from: Option<(u32, String, &'static str)>,
    /// Save was asked while other creatures wear it: the "N creatures wear this display" prompt.
    save_ask: bool,
    /// How the save under way goes (a copy opens the copy afterwards).
    saving: Option<crate::displays::SaveAs>,
    shown: Shown,
    names: Names,
    wizard: crate::display_wizard::Wizard,
}

/// The display editor's tabs.
#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub(crate) enum Tab {
    #[default]
    General,
    /// Skins and the humanoid look.
    Look,
    /// `creature_display_info_addon`: what the server knows of it.
    Server,
    /// Every column.
    Advanced,
}

impl Tabs for Tab {
    const ALL: &'static [Tab] = &[Tab::General, Tab::Look, Tab::Server, Tab::Advanced];

    fn name(self) -> &'static str {
        match self {
            Tab::General => "General",
            Tab::Look => "Look",
            Tab::Server => "Server",
            Tab::Advanced => "Advanced",
        }
    }
}

/// Every field, for "Find a field".
const FIELDS: &[shell::Field<Tab>] = &[
    ("Model", Tab::General, false),
    ("Size", Tab::General, false),
    ("Click voice", Tab::General, false),
    ("Opacity", Tab::General, true),
    ("Combat sounds", Tab::General, true),
    ("Footstep and thud size", Tab::General, true),
    ("Blood", Tab::General, true),
    ("Worn by", Tab::General, false),
    ("Skins", Tab::Look, false),
    ("Skin set", Tab::Look, false),
    ("Race", Tab::Look, false),
    ("Sex", Tab::Look, false),
    ("Skin colour", Tab::Look, false),
    ("Face", Tab::Look, false),
    ("Hair style", Tab::Look, false),
    ("Hair colour", Tab::Look, false),
    ("Facial hair", Tab::Look, false),
    ("Worn items", Tab::Look, false),
    ("Reach", Tab::Server, false),
    ("Hit size", Tab::Server, false),
    ("Walk speed", Tab::Server, false),
    ("Run speed", Tab::Server, false),
    ("Gender", Tab::Server, true),
    ("Other gender's display", Tab::Server, true),
    ("Every column", Tab::Advanced, false),
];

/// Names from the display catalog, rebuilt when it changes.
#[derive(Default)]
pub struct Names {
    pub displays: Arc<Vec<DisplaySummary>>,
    /// Display id → "Gnoll · Hogger" (the list's text, the wizard's id field).
    pub display_names: Lookup,
    pub models: Lookup,
    pub items: Lookup,
    pub voices: Vec<(i64, String)>,
    pub sound_sets: Vec<(i64, String)>,
    built: usize,
}

/// Ways of leaving the display being edited; with unsaved changes each asks first.
#[derive(Clone, Copy)]
enum Leave {
    Close,
    Switch(u32),
    Open(crate::windows::Win),
    /// Open a creature wearing it in the creature editor.
    Creature(u32),
}

/// A display's list line: "Gnoll · Hogger", "Gnoll", or its id when it names no model.
pub fn display_text(s: &DisplaySummary) -> String {
    match (s.model.is_empty(), s.user.is_empty()) {
        (true, _) => format!("Display {}", s.id),
        (false, true) => s.model.clone(),
        (false, false) => format!("{} · {}", s.model, s.user),
    }
}

impl DisplayEditor {
    fn revert(&mut self) {
        if let Some(l) = &self.loaded {
            self.edit = Some(l.record.clone());
            self.shown.clear();
        }
        self.extra_choice = None;
        self.bake_seen = None;
        self.gen = u64::MAX;
    }

    fn dirty(&self) -> bool {
        match (&self.loaded, &self.edit) {
            (Some(l), Some(e)) => [INFO, EXTRA, ADDON].iter().any(|t| l.record.rows(t) != e.rows(t)),
            _ => false,
        }
    }

    /// The humanoid look was changed while other displays share it.
    fn shared_look_changed(&self) -> bool {
        match (&self.loaded, &self.edit) {
            (Some(l), Some(e)) => {
                !l.extra_shared.is_empty()
                    && l.record.rows(EXTRA) != e.rows(EXTRA)
                    && l.record.rows(EXTRA).first().map(crate::dbc_table::id_of)
                        == e.rows(EXTRA).first().map(crate::dbc_table::id_of)
            }
            _ => false,
        }
    }

    fn blocker(&self) -> Option<String> {
        let e = self.edit.as_ref()?;
        let info = e.rows(INFO).first()?;
        if int(info, "ModelID") == 0 {
            return Some("It needs a model (General)".into());
        }
        if float(info, "CreatureModelScale") <= 0.0 {
            return Some("Its size must be above 0 (General)".into());
        }
        if let Some(i) = DisplayRecord::addon_row(e) {
            let a = &e.rows(ADDON)[i];
            if float(a, "speed_walk") <= 0.0 || float(a, "speed_run") <= 0.0 {
                return Some("Walk and run speed must be above 0 (Server)".into());
            }
        }
        if self.shared_look_changed() && self.extra_choice.is_none() {
            return Some("Pick whether its look changes for every display sharing it (Look)".into());
        }
        None
    }

    /// Save: straight away when at most one creature wears it, else ask how first.
    fn save(&mut self, db: &mut Db) {
        let Some(l) = &self.loaded else { return };
        if l.users.len() > 1 {
            self.save_ask = true;
        } else {
            self.save_as(db, crate::displays::SaveAs::All);
        }
    }

    fn save_as(&mut self, db: &mut Db, how: crate::displays::SaveAs) {
        use crate::displays::SaveAs;
        let (Some(l), Some(e)) = (&self.loaded, &self.edit) else { return };
        let model = self.model_name();
        let label = match &how {
            SaveAs::All => format!("Edit display {} ({model})", l.id),
            SaveAs::NewDisplay => format!("Copy display {} ({model}) with changes", l.id),
            SaveAs::JustFor { entry, .. } => {
                let name = self.from.as_ref().map_or(String::new(), |f| f.1.clone());
                format!("Copy display {} ({model}) with changes for {name} ({entry})", l.id)
            }
        };
        db.save_display(l.clone(), e.clone(), how.clone(), label);
        self.saving = Some(how);
    }

    fn model_name(&self) -> String {
        let m = self
            .edit
            .as_ref()
            .and_then(|e| e.rows(INFO).first())
            .map_or(0, |r| int(r, "ModelID") as u32);
        self.names.models.name(m).unwrap_or("no model").to_string()
    }

    fn leave(&mut self, db: &mut Db, how: Leave) {
        if self.dirty() {
            self.ask = Some(how);
        } else {
            self.go(db, how);
        }
    }

    /// Close to make way for another window, asking first when there are unsaved changes.
    pub fn leave_for(&mut self, db: &mut Db, w: crate::windows::Win) {
        self.leave(db, Leave::Open(w));
    }

    fn go(&mut self, db: &mut Db, how: Leave) {
        match how {
            Leave::Close => self.close(),
            Leave::Switch(id) => self.open_display(db, id),
            Leave::Open(w) => {
                self.close();
                self.then_open = Some(w);
            }
            Leave::Creature(e) => {
                self.close();
                self.creature_wanted = Some(e);
            }
        }
    }

    fn close(&mut self) {
        self.wizard.close();
        self.open = false;
        self.ask = None;
        self.after_save = None;
        self.save_ask = false;
        self.from = None;
    }

    fn open_display(&mut self, db: &mut Db, id: u32) {
        if self.selected == Some(id) && self.loaded.is_some() {
            return;
        }
        if self.dirty() {
            self.ask = Some(Leave::Switch(id));
            return;
        }
        self.selected = Some(id);
        self.loaded = None;
        self.edit = None;
        self.extra_choice = None;
        self.bake_seen = None;
        self.from = None;
        db.load_display(id);
    }
}

fn rebuild_names(names: &mut Names, cat: &Arc<DisplayCatalog>) {
    let key = Arc::as_ptr(cat) as usize;
    if names.built == key {
        return;
    }
    names.built = key;
    names.displays = Arc::new(cat.displays.clone());
    names.display_names =
        Lookup::new(cat.displays.iter().map(|d| (d.id, display_text(d))).collect());
    names.models = Lookup::new(cat.models.iter().map(|m| (m.id, m.name.clone())).collect());
    names.items = Lookup::new(cat.item_displays.clone());
    names.voices = std::iter::once((0, "None".to_string()))
        .chain(cat.voices.iter().map(|v| (i64::from(v.id), v.name.clone())))
        .collect();
    names.sound_sets = std::iter::once((0, "The model's own".to_string()))
        .chain(cat.sound_sets.iter().map(|(id, n)| (i64::from(*id), format!("Like {n}"))))
        .collect();
}

/// The window.
#[allow(clippy::too_many_arguments)]
pub fn display_window(
    mut contexts: EguiContexts,
    mut ed: ResMut<DisplayEditor>,
    mut db: ResMut<Db>,
    mut preview: ResMut<ModelPreview>,
    mut sounds: ResMut<crate::sound::Sounds>,
    mut creatures: ResMut<crate::creature_editor::CreatureEditor>,
    mut tool: ResMut<crate::spawn_edit::SpawnEdit>,
    store: Res<crate::spawns::SpawnStore>,
    mut shown: Local<Option<u32>>,
) -> Result {
    // Another display shown (picked, opened from a creature, new, or a saved copy): the preview
    // starts from its own view again (Spin stays as it was).
    if ed.selected != *shown {
        *shown = ed.selected;
        preview.recenter();
    }
    // A creature an ✏ here asked for (this editor closed itself).
    if let Some(e) = ed.creature_wanted.take() {
        creatures.open = true;
        creatures.open_request = Some(e);
    }
    // An ✏ in the creature editor (it closed itself).
    let mut from = None;
    if let Some(d) = creatures.display_wanted.take() {
        ed.open_request = Some(d);
        from = creatures.display_from.take();
    }
    if let Some(d) = ed.open_request.take() {
        ed.open = true;
        ed.open_display(&mut db, d);
        if ed.selected == Some(d) && from.is_some() {
            ed.from = from;
        }
    }
    if !ed.open {
        return Ok(());
    }
    if shell::history_moved(db.history_gen, &mut ed.gen) {
        if let (Some(id), true) = (ed.selected, ed.loaded.is_some() && !ed.dirty()) {
            db.load_display(id);
        }
    }
    // The world takes no input while the editor is open (`ui::track_capture`).
    tool.stop();
    let ed = &mut *ed;
    if !ed.asked && db.is_connected() {
        db.load_display_catalog();
        if db.creatures.is_empty() {
            db.load_creature_catalog();
        }
        ed.asked = true;
    }
    if let Some(answer) = db.display.take() {
        let saved = db.display_saved.take();
        let after = if saved.is_some() { ed.after_save.take() } else { None };
        let how = if saved.is_some() { ed.saving.take() } else { None };
        match answer {
            _ if saved == Some(false) => {}
            // A copy was saved: the editor shows the copy now (a copy for the creature keeps
            // that creature: it wears the copy).
            Ok(d) if saved == Some(true) && Some(d.id) != ed.selected => {
                if !matches!(how, Some(crate::displays::SaveAs::JustFor { .. })) {
                    ed.from = None;
                }
                ed.selected = Some(d.id);
                ed.edit = Some(d.record.clone());
                ed.loaded = Some(*d);
                ed.row = 0;
                ed.extra_choice = None;
                ed.bake_seen = None;
                ed.shown.clear();
            }
            Ok(d) if Some(d.id) == ed.selected => {
                ed.edit = Some(d.record.clone());
                ed.loaded = Some(*d);
                ed.row = 0;
                ed.extra_choice = None;
                ed.bake_seen = None;
                ed.shown.clear();
            }
            Ok(_) => {}
            Err(e) => db.notices.push(format!("Display: {e}")),
        }
        if let (Some(how), Some(true)) = (after, saved) {
            if !ed.dirty() {
                ed.go(&mut db, how);
            }
        }
    }
    if !ed.open {
        return Ok(());
    }
    let cat = db.display_catalog.clone();
    rebuild_names(&mut ed.names, &cat);
    // The display of the creature selected in the world, for the wizard to start from.
    let selected_display = store
        .selected_spawn()
        .filter(|s| s.kind == crate::db::SpawnKind::Creature)
        .map(|s| s.display_id);

    let ctx = contexts.ctx_mut()?.clone();
    let busy = shell::busy(db.display_busy, db.reads.display > 0, "the display").or_else(|| {
        (db.is_connected() && cat.displays.is_empty()).then(|| "Reading the displays…".to_string())
    });
    let mut play: Option<u32> = None;
    let open = shell::window_sized(
        &ctx,
        "forge_display_editor",
        "Display editor",
        LIST_WIDTH,
        crate::windows::editor_size_wide(&ctx, WINDOW_WIDTH),
        busy.as_deref(),
        |left, right| {
            list(left, ed, &mut db);
            if detail(right, ed, &mut db, &cat, &mut preview, &mut play) {
                let base = ed.selected.or(selected_display).unwrap_or(0);
                ed.wizard.start(&mut db, base);
            }
        },
    );
    if let Some(kit) = play {
        sounds.play(cat.kits.get(&kit).map(Vec::as_slice).unwrap_or(&[]));
    }
    if let Some(id) = crate::display_wizard::window(&ctx, &mut ed.wizard, &ed.names, &mut db) {
        ed.open_display(&mut db, id);
    }
    if !open && ed.ask.is_none() {
        ed.leave(&mut db, Leave::Close);
    }
    leave_prompt(&ctx, ed, &mut db);
    shared_save_prompt(&ctx, ed, &mut db);
    Ok(())
}

/// Save on a display several creatures wear: change it for all of them, save the changes as a
/// new display, or (opened from a creature's ✏) make a copy that creature alone wears.
fn shared_save_prompt(ctx: &egui::Context, ed: &mut DisplayEditor, db: &mut Db) {
    use crate::displays::SaveAs;
    if !ed.save_ask {
        return;
    }
    let Some(l) = &ed.loaded else {
        ed.save_ask = false;
        return;
    };
    let id = egui::Id::new("forge_display_shared_save");
    let mut cancel = crate::esc::closes(ctx, id);
    let mut pick: Option<SaveAs> = None;
    let n = l.users.len();
    let names: Vec<&str> = l.users.iter().take(6).map(|(_, name)| name.as_str()).collect();
    let more = n.saturating_sub(names.len());
    egui::Window::new("Other creatures wear this display")
        .id(id)
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
        .show(ctx, |ui| {
            ui.set_max_width(520.0);
            let mut who = names.join(", ");
            if more > 0 {
                who.push_str(&format!(" and {more} more"));
            }
            ui.label(format!("{n} creatures wear display {}: {who}.", l.id));
            ui.label("Changing it changes how all of them look and sound.");
            ui.add_space(8.0);
            ui.horizontal_wrapped(|ui| {
                let all = egui::Button::new(
                    egui::RichText::new(format!("Change it for all {n}")).color(egui::Color32::BLACK),
                )
                .fill(egui::Color32::WHITE);
                if ui.add(all).on_hover_text("Save the changes to this display").clicked() {
                    pick = Some(SaveAs::All);
                }
                if let Some((entry, name, column)) = &ed.from {
                    let who = if name.is_empty() { format!("creature {entry}") } else { name.clone() };
                    if ui
                        .button(format!("Just for {who}"))
                        .on_hover_text(format!(
                            "A new display with the changes, which {who} wears instead; the others keep this one"
                        ))
                        .clicked()
                    {
                        pick = Some(SaveAs::JustFor { entry: *entry, column: column.to_string() });
                    }
                }
                if ui
                    .button("Save as a new display")
                    .on_hover_text("A copy with the changes; this display stays as it is, and nothing wears the copy yet")
                    .clicked()
                {
                    pick = Some(SaveAs::NewDisplay);
                }
                if ui.button("Cancel").clicked() {
                    cancel = true;
                }
            });
        });
    if let Some(how) = pick {
        ed.save_ask = false;
        ed.save_as(db, how);
    } else if cancel {
        ed.save_ask = false;
        ed.after_save = None;
    }
}

/// Leaving with unsaved changes: save, keep editing, or revert.
fn leave_prompt(ctx: &egui::Context, ed: &mut DisplayEditor, db: &mut Db) {
    let Some(how) = ed.ask else { return };
    let verb = match how {
        Leave::Switch(_) => "switch",
        _ => "close",
    };
    let ok = shell::save_ok(db.sandbox_ready(), ed.blocker(), db.display_busy);
    match shell::unsaved_prompt(ctx, "forge_display_unsaved", "This display", verb, ok) {
        Some(shell::Unsaved::Save) => {
            ed.save(db);
            ed.after_save = Some(how);
            ed.ask = None;
        }
        Some(shell::Unsaved::Keep) => ed.ask = None,
        Some(shell::Unsaved::Revert) => {
            ed.ask = None;
            ed.revert();
            ed.go(db, how);
        }
        None => {}
    }
}

fn list(ui: &mut egui::Ui, ed: &mut DisplayEditor, db: &mut Db) {
    let items = ed.names.displays.clone();
    let pick = shell::record_list(
        ui,
        "displays",
        "Search: id, model or creature",
        "displays",
        &mut ed.search,
        &items,
        db.is_connected(),
        ed.selected,
        |s| s.id,
        |s, q| s.lc.contains(q),
        |s| shell::ListRow {
            text: display_text(s),
            color: None,
            more: Some(match (s.users, s.humanoid) {
                (0, false) => "Worn by no creature".to_string(),
                (0, true) => "Humanoid · worn by no creature".to_string(),
                (1, h) => format!("{}worn by 1 creature", if h { "Humanoid · " } else { "" }),
                (n, h) => format!("{}worn by {n} creatures", if h { "Humanoid · " } else { "" }),
            }),
        },
    );
    if let Some(id) = pick {
        ed.open_display(db, id);
    }
}

/// What the sections read besides the rows they edit.
pub(crate) struct View<'a> {
    cat: &'a DisplayCatalog,
    names: &'a Names,
    lim: &'a Record,
    text_w: Cell<f32>,
    /// A sound kit ▶ asked to hear.
    play: Cell<Option<u32>>,
    /// A creature an ✏ asked to open.
    creature: Cell<Option<u32>>,
    open_other: bool,
}

type F<'a> = Facet<View<'a>>;

impl View<'_> {
    /// The option counts for a humanoid row's race and sex.
    fn look(&self, extra: &Row) -> Option<&crate::displays::LookRanges> {
        self.cat.looks.get(&(int(extra, "Race") as u8, int(extra, "Sex") as u8))
    }
}

/// A humanoid look option as a slider over the options the client's tables have (0…max).
/// Nothing past them can be set: a stored value outside is put back in range (past the top =
/// the top, below 0 = 0). A baked look keeps its stored numbers until a slider moves: the bake
/// hides them (783 of the client's looks are baked with numbers out of range), and changing one
/// clears the bake. Without a count (an unknown race), a plain number.
fn look_slider(ui: &mut egui::Ui, q: &mut Row, col: &str, count: Option<u32>, v: &View) {
    let Some(count) = count.filter(|n| *n > 0) else {
        fields::number(ui, q, col, v.lim.limit(EXTRA, col));
        return;
    };
    let max = i64::from(count) - 1;
    let mut at = int(q, col).clamp(0, max);
    if at != int(q, col) && text(q, "BakeName").is_empty() {
        set_int(q, col, at);
    }
    ui.horizontal(|ui| {
        ui.spacing_mut().slider_width = (v.text_w.get() - 150.0).clamp(80.0, 260.0);
        if ui.add_enabled(max > 0, egui::Slider::new(&mut at, 0..=max).integer()).changed() {
            set_int(q, col, at.clamp(0, max));
        }
        ui.label(egui::RichText::new(format!("of {max}")).weak());
    });
}

/// The header's summary: its model, and "Humanoid" when it has a humanoid look (identity only).
fn summary(info: &Row, humanoid: bool, names: &Names) -> Vec<(String, Tab)> {
    let model = names.models.name(int(info, "ModelID") as u32).unwrap_or("No model");
    let mut out = vec![(format!("{model} model"), Tab::General)];
    if humanoid {
        out.push(("Humanoid".to_string(), Tab::Look));
    }
    out
}

/// The right side; returns whether "✚ New display" was clicked.
fn detail(
    ui: &mut egui::Ui,
    ed: &mut DisplayEditor,
    db: &mut Db,
    cat: &Arc<DisplayCatalog>,
    preview: &mut ModelPreview,
    play: &mut Option<u32>,
) -> bool {
    let dirty = ed.dirty();
    let ready = db.sandbox_ready();
    let blocker = ed.blocker();
    let out = {
        let DisplayEditor { loaded, edit, row, selected, names, .. } = &mut *ed;
        let rows = edit.as_ref().map(|e| e.rows(INFO)).unwrap_or(&[]);
        let name = loaded.as_ref().map(|l| {
            names
                .display_names
                .name(l.id)
                .map(str::to_string)
                .unwrap_or_else(|| format!("Display {}", l.id))
        });
        shell::header(
            ui,
            shell::Header {
                noun: "display",
                name,
                color: None,
                entry: loaded.as_ref().map_or(0, |l| l.id),
                rows,
                row,
                effective: Some(0),
                selected: selected.is_some(),
                dirty,
                ready,
                busy: db.display_busy,
                blocker,
                new_hover: "Make a display: a copy of one, or a plain one on a model",
            },
        )
    };
    if out.save {
        ed.save(db);
    }
    if out.revert {
        ed.revert();
    }
    ui.separator();
    if let Some(info) = ed.edit.as_ref().and_then(|e| e.rows(INFO).first()) {
        let humanoid = ed.edit.as_ref().is_some_and(|e| !e.rows(EXTRA).is_empty());
        if let Some(t) = shell::summary(ui, &summary(info, humanoid, &ed.names), &mut |_, _| {}) {
            ed.tab = t;
        }
    }
    shell::tabs(ui, &mut ed.tab, &mut ed.find, FIELDS, &mut ed.open_other);
    let tab = ed.tab;
    let open_other = std::mem::take(&mut ed.open_other);
    let shared_changed = ed.shared_look_changed();
    let DisplayEditor {
        loaded,
        edit,
        names,
        shown,
        extra_choice,
        bake_seen,
        ..
    } = ed;
    let (Some(loaded), Some(edit)) = (loaded.as_ref(), edit.as_mut()) else {
        return out.new;
    };
    let view = View {
        cat,
        names,
        lim: &loaded.record,
        text_w: Cell::new(300.0),
        play: Cell::new(None),
        creature: Cell::new(None),
        open_other,
    };
    // The sections (left) and the preview (right), each the rest of the height.
    let rect = ui.available_rect_before_wrap();
    let (mut sections, mut side) = fields::split(ui, rect, rect.width() - PREVIEW_W - 10.0);
    ui.advance_cursor_after_rect(rect);
    follow_bake(edit, bake_seen);
    preview_pane(&mut side, edit, cat, preview);
    let sections = &mut sections;
    facets::every(|| {
        let out = fields::scroll()
            .id_salt(("forge_display_detail", tab.name()))
            .auto_shrink([false, false])
            .show(sections, |ui| {
                view.text_w.set(crate::creature_editor::text_width(ui));
                match tab {
                    Tab::General => {
                        general(ui, edit, shown, &view);
                        worn_by(ui, loaded, &view);
                    }
                    Tab::Look => look(ui, edit, loaded, shown, extra_choice, shared_changed, &view),
                    Tab::Server => server(ui, edit, loaded, shown, &view),
                    Tab::Advanced => advanced(ui, edit, &view),
                }
            });
        crate::table::guard(sections, &out, &format!("Display editor › {}", tab.name()));
    });
    *play = view.play.get();
    let creature = view.creature.get();
    drop(view);
    if let Some(c) = creature {
        ed.leave(db, Leave::Creature(c));
    }
    out.new
}

/// The live preview: the edited display. Drag turns it, the wheel zooms; Enlarge shows it
/// big in a window of its own (same controls; Esc or ✖ closes it).
fn preview_pane(ui: &mut egui::Ui, edit: &Record, cat: &DisplayCatalog, preview: &mut ModelPreview) {
    ui.horizontal(|ui| {
        ui.label(egui::RichText::new("Preview").strong());
        crate::help::mark(ui, PREVIEW_HELP);
    });
    let info = edit.rows(INFO).first();
    let extra = edit.rows(EXTRA).first();
    let sig = {
        let mut h = DefaultHasher::new();
        format!("{info:?}{extra:?}").hash(&mut h);
        // The model list it's looked up in: a display opened before the list was read is
        // looked up again once it arrives (or is read again after a display change).
        (cat as *const DisplayCatalog as usize).hash(&mut h);
        h.finish()
    };
    let side = (ui.available_width() - 4.0).clamp(120.0, PREVIEW_W);
    let ppp = ui.ctx().pixels_per_point();
    let (tex, status) = preview.show(sig, side * ppp, || want(cat, info?, extra, sig));
    preview_view(ui, preview, tex, status, side);
    ui.horizontal(|ui| {
        ui.checkbox(&mut preview.spin, "Spin");
        if ui
            .add_enabled(preview.moved(), egui::Button::new("Recenter").small())
            .on_hover_text("Put the view back: centred, at the start's distance")
            .clicked()
        {
            preview.recenter();
        }
        if ui.small_button("Enlarge").on_hover_text("Show it big").clicked() {
            preview.big = true;
        }
    });
    if preview.big {
        big_preview(ui.ctx(), preview, sig, cat, info, extra);
    }
}

/// The enlarged preview: a window over the editor, as big as the view allows.
fn big_preview(
    ctx: &egui::Context,
    preview: &mut ModelPreview,
    sig: u64,
    cat: &DisplayCatalog,
    info: Option<&Row>,
    extra: Option<&Row>,
) {
    let id = egui::Id::new("forge_display_preview_big");
    if crate::esc::closes(ctx, id) {
        preview.big = false;
        return;
    }
    let view = ctx.available_rect().size();
    let side = (view.x.min(view.y) * 0.8 - 60.0).max(300.0);
    let mut close = false;
    egui::Modal::new(id).show(ctx, |ui| {
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new("Preview").strong());
            crate::help::mark(ui, PREVIEW_HELP);
            ui.checkbox(&mut preview.spin, "Spin");
            if ui
                .add_enabled(preview.moved(), egui::Button::new("Recenter").small())
                .on_hover_text("Put the view back: centred, at the start's distance")
                .clicked()
            {
                preview.recenter();
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.small_button("✖").on_hover_text("Close (Esc)").clicked() {
                    close = true;
                }
            });
        });
        let (tex, status) = preview.show(sig, side * ctx.pixels_per_point(), || {
            want(cat, info?, extra, sig)
        });
        preview_view(ui, preview, tex, status, side);
    });
    if close {
        preview.big = false;
    }
}

/// The preview image, `side` points square: left-drag turns the model, the wheel zooms.
fn preview_view(
    ui: &mut egui::Ui,
    preview: &mut ModelPreview,
    tex: Option<egui::TextureId>,
    status: PreviewStatus,
    side: f32,
) {
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(side, side), egui::Sense::click_and_drag());
    if resp.dragged_by(egui::PointerButton::Primary) {
        preview.spin = false;
        preview.yaw += resp.drag_delta().x * 0.01;
        preview.tilt_by(resp.drag_delta().y * 0.01);
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
    } else if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
    }
    if resp.dragged_by(egui::PointerButton::Secondary) {
        preview.pan_by(resp.drag_delta() / side);
        ui.ctx().set_cursor_icon(egui::CursorIcon::AllScroll);
    }
    if resp.hovered() {
        // The wheel zooms here, and doesn't scroll the column around it.
        let wheel = ui.ctx().input_mut(|i| {
            let y = i.smooth_scroll_delta.y;
            i.smooth_scroll_delta = egui::Vec2::ZERO;
            y
        });
        if wheel != 0.0 {
            preview.zoom_by(wheel);
        }
    }
    ui.painter().rect_filled(rect, 4.0, egui::Color32::from_rgb(18, 18, 20));
    match (tex, status) {
        (Some(t), PreviewStatus::Ready) => {
            egui::Image::new((t, rect.size()))
                .corner_radius(4.0)
                .paint_at(ui, rect);
        }
        (_, s) => {
            let text = if s == PreviewStatus::NoModel { "No model to show" } else { "Loading the model…" };
            ui.painter().text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                text,
                egui::FontId::proportional(13.0),
                egui::Color32::GRAY,
            );
        }
    }
}

/// The edited display as the engine resolves one (`CreatureCatalog::model`).
fn want(cat: &DisplayCatalog, info: &Row, extra: Option<&Row>, sig: u64) -> Option<PreviewWant> {
    let m = cat.models.iter().find(|m| m.id == int(info, "ModelID") as u32)?;
    let scale = match float(info, "CreatureModelScale") as f32 {
        s if s > 0.0 => s,
        _ => 1.0,
    };
    let some = |s: String| (!s.is_empty()).then_some(s);
    let textures = [0, 1, 2].map(|i| some(text(info, &format!("TextureVariation{i}"))));
    let humanoid = (int(info, "ExtendedDisplayInfoID") != 0)
        .then(|| extra.map(|e| benilla_formats::NpcAppearance {
            race: int(e, "Race") as u8,
            sex: int(e, "Sex") as u8,
            skin: int(e, "SkinColor") as u8,
            face: int(e, "FaceType") as u8,
            hair_style: int(e, "HairStyle") as u8,
            hair_color: int(e, "HairColor") as u8,
            facial_hair: int(e, "FacialHair") as u8,
            equipment: std::array::from_fn(|i| int(e, &format!("Equipment{i}")) as u32),
            bake_name: some(text(e, "BakeName")),
        }))
        .flatten();
    Some(PreviewWant {
        sig,
        model: benilla_formats::CreatureModel {
            model_path: m.path.clone(),
            scale: m.scale * scale,
            textures,
            npc_appearance: humanoid,
            blood_display: int(info, "BloodLevel") as i32,
            blood_model: m.blood,
            collision_height: m.collision_height,
        },
        display_scale: scale,
    })
}

fn general(ui: &mut egui::Ui, edit: &mut Record, shown: &mut Shown, v: &View) {
    let d = v.lim.defaults.get(INFO).cloned().unwrap_or_default();
    let Some(q) = edit.rows_mut(INFO).first_mut() else { return };
    let list: Vec<F> = vec![
        F::new("model", "Model", "The 3D model it shows (a CreatureModelData.dbc id), named by its file. Changing it usually needs new skins too (Look): skins are texture names that belong to a model.", &["ModelID"], |ui, q, v| {
            fields::id(ui, "display_model", q, "ModelID", &v.names.models, 1);
        }),
        F::new("size", "Size", "How big it's drawn, on top of the model's own size: 1 = as the model is, 2 = twice as big. A creature's own size (creature editor › General › Displays) multiplies this again.", &["CreatureModelScale"], |ui, q, v| {
            ui.horizontal(|ui| {
                fields::decimal(ui, q, "CreatureModelScale");
                let own = v.cat.models.iter().find(|m| m.id == int(q, "ModelID") as u32).map_or(1.0, |m| m.scale);
                if (own - 1.0).abs() > 0.001 {
                    let total = own * float(q, "CreatureModelScale") as f32;
                    ui.label(egui::RichText::new(format!("× the model's {} = {}", trim(own), trim(total))).weak());
                }
            });
        }),
        F::new("voice", "Click voice", "What players hear when they click a creature wearing this display: a greeting, a goodbye when they close its window, and an annoyed line when they keep clicking. ▶ plays one of each (the game picks one of several at random).", &["NPCSoundID"], |ui, q, v| {
            ui.vertical(|ui| {
                fields::choice(ui, "display_voice", q, "NPCSoundID", &v.names.voices);
                ui.horizontal(|ui| voice_buttons(ui, v, int(q, "NPCSoundID") as u32));
            });
        }),
        F::new("alpha", "Opacity", "How solid it's drawn: 255 = solid, 0 = invisible, in between see-through (ghosts, spirits). forge's world and preview draw every creature solid.", &["CreatureModelAlpha"], |ui, q, v| {
            fields::number(ui, q, "CreatureModelAlpha", v.lim.limit(INFO, "CreatureModelAlpha"));
        })
        .rare(),
        F::new("sound", "Combat sounds", "The sounds it makes in a fight: attacks, getting hit, dying, its footsteps. \"The model's own\" uses the sounds that come with the model; any other borrows another model's.", &["SoundID"], |ui, q, v| {
            fields::choice(ui, "display_sound", q, "SoundID", &v.names.sound_sets);
        })
        .rare(),
        F::new("size_class", "Footstep and thud size", "How heavy it sounds when it walks and when it falls dead (the size of its footsteps and death thud). −1 = the model's own.", &["SizeClass"], |ui, q, _| {
            fields::choice(ui, "display_size_class", q, "SizeClass", &[
                (-1, "The model's own".to_string()),
                (0, "Small".to_string()),
                (1, "Medium".to_string()),
                (2, "Large".to_string()),
                (3, "Giant".to_string()),
                (4, "Colossal".to_string()),
            ]);
        })
        .rare(),
        F::new("blood", "Blood", "Which blood it bleeds when hit (a UnitBloodLevels.dbc row). 0 = the model's own.", &["BloodLevel"], |ui, q, v| {
            fields::number(ui, q, "BloodLevel", v.lim.limit(INFO, "BloodLevel"));
        })
        .rare(),
    ];
    shell::facet_section(ui, "General", None, v.open_other, q, &d, shown, v, &list);
}

/// ▶ Hello ▶ Goodbye ▶ Annoyed for a click voice.
fn voice_buttons(ui: &mut egui::Ui, v: &View, voice: u32) {
    let Some(vc) = v.cat.voices.iter().find(|x| x.id == voice) else { return };
    for (kit, what) in [(vc.hello, "Hello"), (vc.goodbye, "Goodbye"), (vc.pissed, "Annoyed")] {
        let has = v.cat.kits.get(&kit).is_some_and(|f| !f.is_empty());
        if ui
            .add_enabled(has, egui::Button::new(format!("▶ {what}")))
            .on_hover_text(format!("Play its {} line", what.to_lowercase()))
            .on_disabled_hover_text("It has no such line")
            .clicked()
        {
            v.play.set(Some(kit));
        }
    }
}

/// The creatures wearing it, each with its ✏.
fn worn_by(ui: &mut egui::Ui, loaded: &DisplayRecord, v: &View) {
    heading(
        ui,
        "Worn by",
        Some("Creatures that use this display in any of their display slots. A change here changes all of them."),
    );
    if loaded.users.is_empty() {
        ui.label(egui::RichText::new("No creature wears it.").weak());
    }
    for (entry, name) in loaded.users.iter().take(100) {
        let n = if name.is_empty() { format!("Creature {entry}") } else { format!("{name} ({entry})") };
        if fields::name_edit(ui, &n, "Open it in the creature editor") {
            v.creature.set(Some(*entry));
        }
    }
    if loaded.users.len() > 100 {
        ui.label(egui::RichText::new(format!("and {} more", loaded.users.len() - 100)).weak());
    }
    end_section(ui);
}

/// The race and sex a character model's path says ("Character\Orc\Female\OrcFemale.mdx").
fn race_sex_of(path: &str) -> (i64, i64) {
    let p = path.to_lowercase();
    let race = [
        ("\\human\\", 1),
        ("\\orc\\", 2),
        ("\\dwarf\\", 3),
        ("\\nightelf\\", 4),
        ("\\scourge\\", 5),
        ("\\tauren\\", 6),
        ("\\gnome\\", 7),
        ("\\troll\\", 8),
        ("\\goblin\\", 9),
    ]
    .iter()
    .find(|(k, _)| p.contains(k))
    .map_or(1, |(_, r)| *r);
    let sex = if p.contains("\\female\\") { 1 } else { 0 };
    (race, sex)
}

const RACES: &[(i64, &str)] = &[
    (1, "Human"),
    (2, "Orc"),
    (3, "Dwarf"),
    (4, "Night Elf"),
    (5, "Undead"),
    (6, "Tauren"),
    (7, "Gnome"),
    (8, "Troll"),
    (9, "Goblin"),
];

/// `Equipment0` … `Equipment9`: the body slots a humanoid look dresses.
/// The humanoid look's values a baked texture paints over: race and sex (a bake is one body),
/// skin colour, face, hair and facial hair (the scalp and beard are painted on the head), and
/// the items painted onto the body (shirt, chest, belt, legs, feet, wrists, hands, tabard; a
/// helm and shoulders are models of their own, a cape isn't a slot here).
const BAKED: [&str; 15] = [
    "Race", "Sex", "SkinColor", "FaceType", "HairStyle", "HairColor", "FacialHair",
    "Equipment2", "Equipment3", "Equipment4", "Equipment5", "Equipment6", "Equipment7",
    "Equipment8", "Equipment9",
];

/// A change a baked texture would hide clears it, silently (it's only a file name: Revert or
/// undo restore it). Only the moment a value changes: a bake typed in again (Advanced) stays.
fn follow_bake(edit: &mut Record, seen: &mut Option<Vec<i64>>) {
    let Some(now) = edit.rows_mut(EXTRA).first_mut() else {
        *seen = None;
        return;
    };
    let vals: Vec<i64> = BAKED.iter().map(|c| int(now, c)).collect();
    if seen.as_ref().is_some_and(|was| *was != vals) && !text(now, "BakeName").is_empty() {
        record::set_text(now, "BakeName", "");
    }
    *seen = Some(vals);
}

const SLOTS: [&str; 10] = [
    "Head", "Shoulders", "Shirt", "Chest", "Belt", "Legs", "Feet", "Wrists", "Hands", "Tabard",
];

#[allow(clippy::too_many_arguments)]
fn look(
    ui: &mut egui::Ui,
    edit: &mut Record,
    loaded: &DisplayRecord,
    shown: &mut Shown,
    extra_choice: &mut Option<bool>,
    shared_changed: bool,
    v: &View,
) {
    let humanoid = !edit.rows(EXTRA).is_empty();
    // Skins.
    let model = edit.rows(INFO).first().map_or(0, |r| int(r, "ModelID") as u32);
    heading(
        ui,
        "Skins",
        Some("Texture names for the model's skin slots, found in the model's own folder (a wolf's grey or black fur, a murloc's colours). Most models use only the first. A humanoid look (below) is dressed by its body and items instead, so its skins are ignored."),
    );
    if let Some(info) = edit.rows_mut(INFO).first_mut() {
        let sets = v.cat.skins.get(&model).map(Vec::as_slice).unwrap_or(&[]);
        facets::grid(ui, "display_skins", |ui| {
            for i in 0..3 {
                let col = format!("TextureVariation{i}");
                facets::label(ui, ["Skin 1", "Skin 2", "Skin 3"][i], "A texture name in the model's folder, without its folder or .blp. Empty = none.");
                facets::value(ui, |ui| fields::line(ui, info, &col, v.text_w.get()));
                ui.label("");
                ui.end_row();
            }
            facets::label(ui, "Skin set", "The skin combinations other displays of this model use, most used first: picking one fills the three skins.");
            facets::value(ui, |ui| {
                if sets.is_empty() {
                    ui.label(egui::RichText::new("No other display of this model has skins").weak());
                    return;
                }
                egui::ComboBox::from_id_salt("display_skin_set")
                    .selected_text(format!("{} used with this model", sets.len()))
                    .height(320.0)
                    .show_ui(ui, |ui| {
                        for set in sets {
                            let t: Vec<&str> = set.iter().map(String::as_str).filter(|s| !s.is_empty()).collect();
                            if ui.selectable_label(false, t.join(" / ")).clicked() {
                                for (i, s) in set.iter().enumerate() {
                                    record::set_text(info, &format!("TextureVariation{i}"), s);
                                }
                            }
                        }
                    });
            });
            ui.label("");
            ui.end_row();
        });
    }
    end_section(ui);

    // The humanoid look.
    heading(
        ui,
        "Humanoid look",
        Some("For displays on a player race's model (Character\\…): the body, face, hair and the items it wears, as a player is dressed (a CreatureDisplayInfoExtra.dbc row). Other models have none."),
    );
    if !humanoid {
        let path = v.cat.models.iter().find(|m| m.id == model).map(|m| m.path.clone()).unwrap_or_default();
        if path.to_lowercase().starts_with("character\\") {
            ui.label(egui::RichText::new("It has no humanoid look yet: it shows a bare body.").weak());
            if ui.button("+ Add a humanoid look").on_hover_text("Give it a body, face, hair and worn items of its own").clicked() {
                let (race, sex) = race_sex_of(&path);
                let id = i64::from(loaded.next_extra);
                if let Some(mut row) = edit.new_row(EXTRA, &[("ID", id), ("Race", race), ("Sex", sex)]) {
                    record::set_int(&mut row, "ID", id);
                    edit.rows_mut(EXTRA).push(row);
                    if let Some(info) = edit.rows_mut(INFO).first_mut() {
                        set_int(info, "ExtendedDisplayInfoID", id);
                    }
                }
            }
        } else {
            ui.label(egui::RichText::new("Not a player race's model: its look is the model and its skins.").weak());
        }
        end_section(ui);
        return;
    }
    // Shared with other displays: the first change asks whose look changes.
    if shared_changed && extra_choice.is_none() {
        let n = loaded.extra_shared.len();
        egui::Frame::group(ui.style()).stroke(egui::Stroke::new(1.0_f32, WARN)).show(ui, |ui| {
            let ids: Vec<String> = loaded.extra_shared.iter().take(8).map(u32::to_string).collect();
            ui.colored_label(
                WARN,
                format!(
                    "This look is shared with {n} other display{} ({}{}).",
                    if n == 1 { "" } else { "s" },
                    ids.join(", "),
                    if n > 8 { ", …" } else { "" }
                ),
            );
            ui.horizontal(|ui| {
                if ui.button(format!("Change it for all {}", n + 1)).clicked() {
                    *extra_choice = Some(true);
                }
                if ui.button("Just for this display").on_hover_text("It gets a look of its own; the others keep theirs").clicked() {
                    *extra_choice = Some(false);
                    let id = i64::from(loaded.next_extra);
                    if let Some(e) = edit.rows_mut(EXTRA).first_mut() {
                        set_int(e, "ID", id);
                    }
                    if let Some(info) = edit.rows_mut(INFO).first_mut() {
                        set_int(info, "ExtendedDisplayInfoID", id);
                    }
                }
            });
        });
    }
    let d = v.lim.defaults.get(EXTRA).cloned().unwrap_or_default();
    let Some(e) = edit.rows_mut(EXTRA).first_mut() else { return };
    let body: Vec<F> = vec![
        F::new("race", "Race", "Which race's body it has. Its model (General) should be that race's too.", &["Race"], |ui, q, _| {
            let races: Vec<(i64, String)> = RACES.iter().map(|(i, n)| (*i, n.to_string())).collect();
            fields::choice(ui, "display_race", q, "Race", &races);
        }),
        F::new("sex", "Sex", "Male or female body.", &["Sex"], |ui, q, _| {
            fields::choice(ui, "display_sex", q, "Sex", &[(0, "Male".to_string()), (1, "Female".to_string())]);
        }),
        F::new("skin", "Skin colour", "Which of the race's skin colours, as on the character creation screen (0 = the first).", &["SkinColor"], |ui, q, v| {
            look_slider(ui, q, "SkinColor", v.look(q).map(|l| l.skins), v);
        }),
        F::new("face", "Face", "Which of the race's faces (0 = the first).", &["FaceType"], |ui, q, v| {
            let n = v.look(q).map(|l| l.faces_for(int(q, "SkinColor") as u32));
            look_slider(ui, q, "FaceType", n, v);
        }),
        F::new("hair", "Hair style", "Which of the race's hair styles (0 = the first).", &["HairStyle"], |ui, q, v| {
            look_slider(ui, q, "HairStyle", v.look(q).map(|l| l.hair_styles), v);
        }),
        F::new("hair_color", "Hair colour", "Which of the race's hair colours (0 = the first).", &["HairColor"], |ui, q, v| {
            let n = v.look(q).map(|l| l.hair_colors_for(int(q, "HairStyle") as u32));
            look_slider(ui, q, "HairColor", n, v);
        }),
        F::new("facial", "Facial hair", "Which of the race's beards, tusks, piercings or markings (0 = the first).", &["FacialHair"], |ui, q, v| {
            look_slider(ui, q, "FacialHair", v.look(q).map(|l| l.facial_hair), v);
        }),
    ];
    facets::grid(ui, "display_body", |ui| facets::rows(ui, e, &d, &body, shown, v));
    facets::other(ui, "display_body", v.open_other, e, &d, &body, v);
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        ui.label(egui::RichText::new("Worn items").strong());
        crate::help::mark(ui, "What it wears in each body slot: an item look (an ItemDisplayInfo.dbc id), named by an item that has that look. 0 = nothing. Weapons are the creature's own (creature editor › Fight).");
    });
    facets::grid(ui, "display_worn", |ui| {
        for (i, slot) in SLOTS.iter().enumerate() {
            let col = format!("Equipment{i}");
            facets::label(ui, slot, "An item look worn there (an ItemDisplayInfo.dbc id). 0 = nothing.");
            facets::value(ui, |ui| ui.push_id(&col, |ui| fields::id(ui, &col, e, &col, &v.names.items, 1)));
            ui.label("");
            ui.end_row();
        }
    });
    end_section(ui);
}

fn server(ui: &mut egui::Ui, edit: &mut Record, loaded: &DisplayRecord, shown: &mut Shown, v: &View) {
    // The row the server uses, or one to fill (added once something differs from the defaults).
    let blank = v
        .lim
        .new_row(ADDON, &[("display_id", i64::from(loaded.id)), ("build", 0)])
        .unwrap_or_default();
    let at = DisplayRecord::addon_row(edit);
    let mut row = at.map_or_else(|| blank.clone(), |i| edit.rows(ADDON)[i].clone());
    let d = v.lim.defaults.get(ADDON).cloned().unwrap_or_default();
    let list: Vec<F> = vec![
        F::new("reach", "Reach", "How far its melee attacks reach, in yards (from its edge).", &["combat_reach"], |ui, q, _| {
            fields::decimal(ui, q, "combat_reach");
        }),
        F::new("radius", "Hit size", "How wide it is for the server, in yards: how close others must stand to hit it, and how far apart a group spreads.", &["bounding_radius"], |ui, q, _| {
            fields::decimal(ui, q, "bounding_radius");
        }),
        F::new("walk", "Walk speed", "How fast it walks, 1 = the usual. Used when the creature's own walk speed is 0, and for any creature turned into or riding this display.", &["speed_walk"], |ui, q, _| {
            fields::decimal(ui, q, "speed_walk");
        }),
        F::new("run", "Run speed", "How fast it runs, 1 = the usual (about 7 yards a second). Used when the creature's own run speed is 0, and for any creature turned into or riding this display.", &["speed_run"], |ui, q, _| {
            fields::decimal(ui, q, "speed_run");
        }),
        F::new("gender", "Gender", "Whether the server treats it as male, female or neither (for texts that say he or she).", &["gender"], |ui, q, _| {
            fields::choice(ui, "display_gender", q, "gender", &[
                (0, "Male".to_string()),
                (1, "Female".to_string()),
                (2, "Neither".to_string()),
            ]);
        })
        .rare(),
        F::new("other_gender", "Other gender's display", "The same look for the other gender: a creature wearing this display may show that one instead. 0 = none.", &["display_id_other_gender"], |ui, q, v| {
            fields::id(ui, "display_other_gender", q, "display_id_other_gender", &v.names.display_names, 1);
        })
        .rare(),
    ];
    if at.is_none() {
        ui.label(
            egui::RichText::new("The server has no values for it yet: it uses these defaults until one changes.")
                .weak(),
        );
    }
    shell::facet_section(
        ui,
        "Server",
        Some("What the server knows about it (creature_display_info_addon): sizes for fighting and default speeds. The game client doesn't read these."),
        v.open_other,
        &mut row,
        &d,
        shown,
        v,
        &list,
    );
    let rows = edit.rows_mut(ADDON);
    match at {
        Some(i) => {
            let had = DisplayRecord::addon_row(&loaded.record).is_some();
            // A row this editor added and put back to the defaults goes again.
            if !had && row == blank {
                rows.remove(i);
            } else {
                rows[i] = row;
            }
        }
        None if row != blank => rows.push(row),
        None => {}
    }
}

fn advanced(ui: &mut egui::Ui, edit: &mut Record, v: &View) {
    let parts: [(&str, &str, &[&str]); 3] = [
        (INFO, "CreatureDisplayInfo.dbc", &["ID", "ExtendedDisplayInfoID"]),
        (EXTRA, "CreatureDisplayInfoExtra.dbc", &["ID"]),
        (ADDON, "creature_display_info_addon", &["display_id", "build"]),
    ];
    for (table, title, fixed) in parts {
        let rows = edit.rows_mut(table);
        if rows.is_empty() {
            continue;
        }
        heading(ui, title, None);
        for (n, q) in rows.iter_mut().enumerate() {
            let cols: Vec<(String, mysql::Value)> = q.clone();
            egui::Grid::new(("forge_display_all", table, n))
                .num_columns(2)
                .striped(true)
                .show(ui, |ui| {
                    for (c, val) in cols {
                        ui.label(&c);
                        match val {
                            _ if fixed.contains(&c.as_str()) => {
                                ui.label(fields::cell(q, &c));
                            }
                            mysql::Value::Float(_) | mysql::Value::Double(_) => {
                                fields::decimal(ui, q, &c);
                            }
                            mysql::Value::Bytes(_) | mysql::Value::NULL => {
                                fields::line(ui, q, &c, 300.0);
                            }
                            _ => {
                                fields::number(ui, q, &c, v.lim.limit(table, &c));
                            }
                        }
                        ui.end_row();
                    }
                });
        }
        end_section(ui);
    }
}

/// 1.25 → "1.25", 1.0 → "1".
fn trim(x: f32) -> String {
    let s = format!("{x:.2}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn humanoid(bake: &str, skin: i64) -> Record {
        let mut r = Record::default();
        r.rows_mut(EXTRA).push(vec![
            ("ID".to_string(), mysql::Value::Int(5)),
            ("SkinColor".to_string(), mysql::Value::Int(skin)),
            ("HelmEquip".to_string(), mysql::Value::Int(0)),
            ("Equipment0".to_string(), mysql::Value::Int(0)),
            ("BakeName".to_string(), mysql::Value::Bytes(bake.as_bytes().to_vec())),
        ]);
        r
    }


    /// A change the bake paints over clears it; a helm change doesn't; a bake typed in again
    /// afterwards stays.
    #[test]
    fn a_hidden_change_clears_the_bake() {
        let mut e = humanoid("Bake.blp", 0);
        let mut seen = None;
        let bake = |e: &Record| text(&e.rows(EXTRA)[0], "BakeName");
        follow_bake(&mut e, &mut seen);
        assert_eq!(bake(&e), "Bake.blp", "just loaded");
        record::set_int(&mut e.rows_mut(EXTRA)[0], "Equipment0", 7);
        follow_bake(&mut e, &mut seen);
        assert_eq!(bake(&e), "Bake.blp", "a helm is a model of its own");
        record::set_int(&mut e.rows_mut(EXTRA)[0], "SkinColor", 2);
        follow_bake(&mut e, &mut seen);
        assert_eq!(bake(&e), "");
        record::set_text(&mut e.rows_mut(EXTRA)[0], "BakeName", "Again.blp");
        follow_bake(&mut e, &mut seen);
        assert_eq!(bake(&e), "Again.blp", "typed in again");
    }

    /// Every humanoid look in the client without a bake is within the sliders' ranges, so
    /// opening one never changes it (baked ones keep theirs until a slider moves;
    /// `FORGE_TEST_DATA`).
    #[test]
    fn every_real_look_is_in_range() {
        let Some(mut chain) = crate::dbc::tests::chain() else { return };
        let looks = crate::displays::look_ranges(&mut chain);
        let t = crate::display_dbc::read(&mut chain, &crate::display_dbc::DISPLAY_EXTRA).unwrap();
        let mut bad = Vec::new();
        for r in &t.rows {
            let Some(l) = looks.get(&(int(r, "Race") as u8, int(r, "Sex") as u8)) else { continue };
            let skin = int(r, "SkinColor");
            let style = int(r, "HairStyle");
            for (col, n) in [
                ("SkinColor", l.skins),
                ("FaceType", l.faces_for(skin as u32)),
                ("HairStyle", l.hair_styles),
                ("HairColor", l.hair_colors_for(style as u32)),
                ("FacialHair", l.facial_hair),
            ] {
                let x = int(r, col);
                if n > 0 && !(0..i64::from(n)).contains(&x) && text(r, "BakeName").is_empty() {
                    bad.push(format!("{} race {} sex {} {col} {x} of {n}", crate::dbc_table::id_of(r), int(r, "Race"), int(r, "Sex")));
                }
            }
        }
        assert!(bad.is_empty(), "{} out of range of {}: {:?}", bad.len(), t.rows.len(), &bad[..bad.len().min(30)]);
    }

    /// The client's tables give every playable race and sex options to pick from
    /// (`FORGE_TEST_DATA`).
    #[test]
    fn every_race_has_look_options() {
        let Some(mut chain) = crate::dbc::tests::chain() else { return };
        let looks = crate::displays::look_ranges(&mut chain);
        for race in [1u8, 2, 3, 4, 5, 6, 7, 8] {
            for sex in [0u8, 1] {
                let l = looks.get(&(race, sex)).unwrap_or_else(|| panic!("race {race} sex {sex}"));
                assert!(l.skins > 0 && l.hair_styles > 0, "race {race} sex {sex}: {l:?}");
                assert!(l.faces_for(0) > 0 && l.hair_colors_for(0) > 0, "race {race} sex {sex}: {l:?}");
            }
        }
    }

    #[test]
    fn find_a_field_names_each_field_once() {
        let mut seen = std::collections::HashSet::new();
        for (label, _, _) in FIELDS {
            assert!(seen.insert(*label), "{label} twice");
        }
        for t in Tab::ALL {
            assert!(FIELDS.iter().any(|f| f.1 == *t), "{} has no fields", t.name());
        }
    }

    #[test]
    fn a_character_model_says_its_race_and_sex() {
        assert_eq!(race_sex_of("Character\\Orc\\Female\\OrcFemale.mdx"), (2, 1));
        assert_eq!(race_sex_of("Character\\Scourge\\Male\\ScourgeMale.mdx"), (5, 0));
    }
}
