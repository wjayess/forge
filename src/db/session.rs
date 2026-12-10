//! The worker's connection to the world database, and what it keeps between jobs.
//!
//! A [`Session`] lasts from one connect to the next. Its methods are what the worker can do;
//! they are spread over the files beside this one by what they are about (`kind.rs` the
//! editors' records, `spawn_rows.rs` spawns and templates, `lookups.rs` what the editors look
//! up, `after_change.rs` undo, redo and what must follow a change, `outside.rs` rows changed
//! outside forge). The app's [`Db`] has a method for each, which runs it on the worker.

use super::*;

pub struct Session {
    pub(super) conn: Conn,
    /// The game version the server runs (`WowPatch`): which patch rows it uses.
    pub(super) patch: u32,
    /// The world database: what forge reads and edits.
    pub(super) world: String,
    pub(super) folder: ChangesFolder,
    /// Every edit goes through it.
    pub(super) history: History,
    /// The connection settings (a snapshot thread logs in with them again).
    pub(super) cfg: DatabaseConfig,
    /// What the connection status says: "mangos@127.0.0.1:3306/mangos".
    server: String,
    pub(super) creatures: HashMap<u32, CreatureTemplate>,
    pub(super) gameobjects: HashMap<u32, GameObjectTemplate>,
    /// `creature_equip_template`: equipment id → item entries (main, off, ranged).
    pub(super) equipment: HashMap<u32, [u32; 3]>,
    /// `item_template`: entry → (display id, inventory type, sheath).
    pub(super) items: HashMap<u32, (u32, u8, u8)>,
    /// The icons of item looks, once read (the item catalog carries them).
    pub(super) item_icons: Option<Arc<Vec<(u32, String)>>>,
    /// What names every condition, and the history's write count it was read at (read again
    /// once anything is written, or when the Conditions editor asks for its list).
    pub(super) named_conditions: Option<(u64, crate::records::conditions::NamedBy)>,
    pub(super) watch: Watch,
    /// The server's map files read for Find spawn's areas.
    pub(super) areas: crate::world::server_areas::ServerAreas,
    /// Where its answers go: the app drains them once a frame.
    tx: Sender<DbEvent>,
    /// The worker's own inbox, for the threads a session starts to hand back what they did.
    pub(super) inbox: Inbox,
}

/// What the world view needs of a creature template.
#[derive(Clone)]
pub(super) struct CreatureTemplate {
    pub(super) name: String,
    pub(super) subname: String,
    pub(super) level_min: u32,
    pub(super) level_max: u32,
    pub(super) display_id: u32,
    pub(super) rank: u32,
    pub(super) display_scale: f32,
    pub(super) equipment_id: u32,
    pub(super) mount_display: u32,
    pub(super) faction: u32,
    pub(super) movement_type: u8,
    pub(super) npc_flags: u32,
}

/// A spawn's `creature_addon` row: overrides of its template.
#[derive(Clone, Copy)]
pub(super) struct Addon {
    pub(super) display_id: u32,
    pub(super) mount_display: i64,
    pub(super) equipment_id: i64,
    pub(super) stand_state: u8,
    pub(super) sheath_state: u8,
}

/// What the world view needs of a gameobject template.
#[derive(Clone)]
pub(super) struct GameObjectTemplate {
    pub(super) name: String,
    pub(super) kind: u32,
    pub(super) display_id: u32,
    pub(super) size: f32,
}

/// The snapshot and what the last check against it found.
pub(super) struct Watch {
    /// The snapshot file, beside forge.toml.
    pub(super) file: std::path::PathBuf,
    /// Which database it is of ("127.0.0.1:3306/mangos").
    pub(super) tag: String,
    pub(super) info: Option<snapshot::Info>,
    /// The rows changed outside forge, each with its token.
    pub(super) rows: Vec<(String, snapshot::Outside)>,
    pub(super) total: usize,
    pub(super) notes: Vec<String>,
    /// What a thread is doing now; empty when none is.
    pub(super) busy: &'static str,
    /// The thread whose answer is waited for.
    pub(super) job: u64,
    /// The rows a VMaNGOS update changed (on records forge has changes for), by token: the
    /// snapshot has them as the update left them.
    pub(super) updated: HashSet<String>,
    /// The VMaNGOS updates not run yet, and where they were read from and run.
    pub(super) updates: UpdatesState,
    pub(super) updates_from: Option<crate::changes::updates::Updates>,
}

impl Session {
    /// Log in, open the changes folder, make the game match it, and read the templates.
    pub(super) fn open(cfg: &DatabaseConfig, folder: ChangesFolder, tx: Sender<DbEvent>, inbox: Inbox) -> Result<Session, String> {
        folder::check_root(&folder)?;
        let mut conn = folder::login(cfg)?;
        if !folder::can_write(&mut conn, &cfg.world_db) {
            return Err(folder::cant_write(cfg));
        }
        let tag = format!("{}:{}/{}", cfg.host, cfg.port, cfg.world_db);
        let applied = Applied::new(&folder.applied, &tag);
        // One snapshot per database, beside forge.toml as the applied file is.
        let file = folder.applied.with_file_name(snapshot::file_name(&tag));
        let watch = Watch {
            // (One that can't be read is said when it is first checked against.)
            info: snapshot::info(&file, &tag).ok().flatten(),
            file,
            tag,
            rows: Vec::new(),
            total: 0,
            notes: Vec::new(),
            busy: "",
            job: 0,
            updated: HashSet::new(),
            updates: UpdatesState::default(),
            updates_from: None,
        };
        let history = History::new(&cfg.world_db, &folder.root, applied).map_err(|e| e.to_string())?.with_client(folder.client());
        let mut s = Session {
            conn,
            patch: cfg.patch,
            world: cfg.world_db.clone(),
            folder,
            history,
            cfg: cfg.clone(),
            server: format!("{}@{}:{}/{}", cfg.user, cfg.host, cfg.port, cfg.world_db),
            creatures: HashMap::new(),
            gameobjects: HashMap::new(),
            equipment: HashMap::new(),
            items: HashMap::new(),
            item_icons: None,
            named_conditions: None,
            watch,
            areas: Default::default(),
            tx,
            inbox,
        };
        // The changes folder is the truth: whatever it says and the game lacks is written now
        // (a change pulled from another machine, a save cut short, a database made again from
        // scratch).
        let done = s.history.sync(&mut s.conn).map_err(|e| format!("reading the changes folder in {}: {e}", s.folder.root.display()))?;
        if done.written > 0 || done.clashes > 0 {
            s.notice(synced_text(&done));
        }
        if done.tables.iter().any(|t| crate::client::schemas::is_display_table(t)) {
            s.send(DbEvent::DisplaysChanged);
        }
        if done.tables.iter().any(|t| crate::client::schemas::is_faction_table(t)) {
            s.send(DbEvent::FactionsChanged);
        }
        if done.tables.iter().any(|t| crate::client::schemas::is_item_set_table(t)) {
            s.send(DbEvent::ItemSetsChanged);
        }
        if done.tables.iter().any(|t| crate::client::schemas::is_suffix_table(t)) {
            s.send(DbEvent::SuffixesChanged);
        }
        if done.tables.iter().any(|t| crate::client::schemas::is_spell_table(t)) {
            s.send(DbEvent::SpellsChanged);
        }
        if done.tables.iter().any(|t| crate::client::schemas::is_enchant_table(t)) {
            s.send(DbEvent::EnchantsChanged);
        }
        s.read_templates()?;
        s.announce();
        Ok(s)
    }

    /// Reads what the world view needs of every template. (The spawn queries name their
    /// tables bare, so the world database is made the login's current one first.)
    fn read_templates(&mut self) -> Result<(), String> {
        let world = &self.world;
        self.conn.query_drop(format!("USE {}", q(world))).map_err(|e| format!("can't use `{world}`: {e}"))?;
        self.creatures = load_creature_templates(&mut self.conn, self.patch).map_err(|e| format!("reading creature_template: {e}"))?;
        self.gameobjects = load_gameobject_templates(&mut self.conn, self.patch).map_err(|e| format!("reading gameobject_template: {e}"))?;
        // Equipment is a nicety: a schema difference costs the weapons, not the connection.
        self.equipment = load_equipment(&mut self.conn, self.patch).unwrap_or_else(|e| {
            bevy::log::warn!("forge: reading creature_equip_template: {e}; no NPC weapons");
            HashMap::new()
        });
        self.items = load_items(&mut self.conn, self.patch).unwrap_or_else(|e| {
            bevy::log::warn!("forge: reading item_template: {e}; no NPC weapons");
            HashMap::new()
        });
        Ok(())
    }

    /// Tell the app the connection is up: templates, entrances, the lock table, the history.
    fn announce(&mut self) {
        let entrances = load_entrances(&mut self.conn, self.patch).unwrap_or_else(|e| {
            bevy::log::warn!("forge: reading areatrigger_teleport: {e}; no dungeon entrances");
            Vec::new()
        });
        self.send(DbEvent::Connected {
            server: self.server.clone(),
            creature_templates: self.creatures.len(),
            gameobject_templates: self.gameobjects.len(),
            entrances,
            templates: Arc::new(self.template_list()),
        });
        self.send_lock_table();
        self.send_history();
    }

    /// Hands the app an event.
    pub(super) fn send(&self, event: DbEvent) {
        let _ = self.tx.send(event);
    }

    /// A message for the user.
    pub(super) fn notice(&self, text: impl Into<String>) {
        self.send(DbEvent::Notice(text.into()));
    }

    /// A change that leaves the world view as it is: only its message for the user.
    pub(super) fn changed(&self, message: String) {
        self.send(DbEvent::Changed { removed: Vec::new(), updated: Vec::new(), reload: false, message });
    }

    /// The spawns the world view shows read again, all of them.
    pub(super) fn reload_map(&self, message: String) {
        self.send(DbEvent::Changed { removed: Vec::new(), updated: Vec::new(), reload: true, message });
    }
}
