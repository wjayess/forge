//! `forge.toml`: the client and server folders, how to reach the VMaNGOS database, and the
//! viewer's defaults. Folder paths in the file may be relative to the file itself, so one config
//! works on macOS and Windows alike.
//!
//! forge does nothing until both folders are set and valid: [`crate::setup`] asks for them first.

use std::path::{Component, Path, PathBuf};

use bevy::prelude::Resource;
use serde::{Deserialize, Serialize};

/// The file name forge looks for.
pub const FILE_NAME: &str = "forge.toml";
/// The sandbox's folder, beside forge.toml ([`ForgeConfig::sandbox_dir`]).
pub const SANDBOX_FOLDER: &str = "sandbox";

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ClientConfig {
    /// The benilla client's folder, the one holding `Data/` with the MPQs. Empty until setup.
    pub folder: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ServerConfig {
    /// The VMaNGOS server folder, the one holding `mangosd` and `mangosd.conf` (directly, or in
    /// `bin/` and `etc/`). Empty until setup.
    pub folder: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DatabaseConfig {
    /// Take the connection and patch from the server's `mangosd.conf` on every start, so forge
    /// always talks to the database the server does. Off, the fields below are used as written.
    pub use_server_conf: bool,
    pub host: String,
    pub port: u16,
    /// forge's own login, filled in from `[sandbox]` (never the server's): see [`SandboxConfig`].
    #[serde(skip)]
    pub user: String,
    #[serde(skip)]
    pub password: String,
    /// The VMaNGOS world database (`WorldDatabase.Info`'s last field): the real one, which forge
    /// only reads (to clone it into the sandbox).
    pub world_db: String,
    /// The content patch, as mangosd.conf's `WowPatch` (10 = 1.12): templates and spawns are
    /// filtered to it, as the server filters them.
    pub patch: u32,
    /// No longer read: forge always connects (it doesn't open without its sandbox). Kept so
    /// older forge.toml files still load.
    pub auto_connect: bool,
}

impl Default for DatabaseConfig {
    fn default() -> Self {
        Self {
            use_server_conf: true,
            host: "127.0.0.1".into(),
            port: 3306,
            user: String::new(),
            password: String::new(),
            world_db: "mangos".into(),
            patch: 10,
            auto_connect: true,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Bookmark {
    pub name: String,
    pub map: u32,
    pub position: [f32; 3],
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct ViewerConfig {
    pub start_map: u32,
    pub start_position: [f32; 3],
    /// Spawns closer than this many yards are drawn with their models and names (one distance:
    /// if you can see the model, you see the name). `model_distance` is its old name.
    #[serde(alias = "model_distance")]
    pub view_distance: f32,
    pub camera_speed: f32,
    pub bookmarks: Vec<Bookmark>,
    /// A frame-rate cap; 0 (the default) for none: vsync then paces frames to the display's
    /// refresh, which is smooth. A cap that doesn't divide the refresh rate (60 on a 120 Hz
    /// screen drifts against it) makes motion stutter.
    pub max_fps: u32,
    /// The window's size in logical pixels (what the OS calls the screen's resolution). Unset,
    /// or the screen's own size: the window is maximized. forge's window can't be resized by
    /// hand; Settings changes this.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub resolution: Option<[u32; 2]>,
    /// How loud forge plays sounds, 0–1 (today only the display editor's voices).
    pub volume: f32,
}

impl Default for ViewerConfig {
    fn default() -> Self {
        Self {
            start_map: 0,
            // Northshire, benilla's own boot anchor.
            start_position: [-8949.95, -132.49, 83.5],
            view_distance: 250.0,
            camera_speed: 60.0,
            bookmarks: Vec::new(),
            max_fps: 0,
            resolution: None,
            volume: 1.0,
        }
    }
}

/// The sandbox forge edits instead of the real server: a cloned world database, a history database,
/// and a folder of hard-linked client and server data ([`crate::sandbox`]).
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct SandboxConfig {
    /// The cloned world database forge reads and edits. Must start with `forge_`.
    pub world_db: String,
    /// The history database. Must start with `forge_`.
    pub meta_db: String,
    /// forge's own MySQL login: all of `forge_*`, and only reading anything else.
    pub db_user: String,
    pub db_password: String,
    /// The test realm's copy of the characters database. Must start with `forge_`.
    pub characters_db: String,
    /// The test realm's copy of the logs database. Must start with `forge_`.
    pub logs_db: String,
    /// The test realm's name in `realmd.realmlist` (its id and port are read from there).
    pub test_realm: String,
}

impl Default for SandboxConfig {
    fn default() -> Self {
        Self {
            world_db: "forge_world".into(),
            meta_db: "forge_meta".into(),
            db_user: "forge".into(),
            db_password: "forge".into(),
            characters_db: "forge_characters".into(),
            logs_db: "forge_logs".into(),
            test_realm: "Forge Test".into(),
        }
    }
}

/// Play: benilla on the sandbox and the test realm ([`crate::play`]).
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct PlayConfig {
    /// The benilla program; empty = `benilla` (`benilla.exe`) in the client folder.
    pub benilla: String,
    /// The benilla profile (`benilla-config`) the sandbox's own is copied from the first time;
    /// empty = the one beside benilla, else the benilla checkout's (`src/benilla/benilla-config`).
    pub profile: String,
}

/// Publish ([`crate::publish`]).
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct PublishConfig {
    /// Where each published record's SQL file goes; relative to this file.
    pub sql_folder: String,
}

impl Default for PublishConfig {
    fn default() -> Self {
        Self {
            sql_folder: "../custom-sql".into(),
        }
    }
}

/// Editing in the world ([`crate::spawn_edit`]).
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct EditConfig {
    /// A creature's waypoints (`creature_movement`) move and turn with it.
    pub waypoints_follow: bool,
}

impl Default for EditConfig {
    fn default() -> Self {
        Self {
            waypoints_follow: true,
        }
    }
}

/// The whole file.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub client: ClientConfig,
    pub server: ServerConfig,
    pub database: DatabaseConfig,
    pub sandbox: SandboxConfig,
    pub viewer: ViewerConfig,
    pub play: PlayConfig,
    pub publish: PublishConfig,
    pub edit: EditConfig,
}

/// The loaded config and where it came from, as an app resource.
#[derive(Resource, Clone, Debug)]
pub struct ForgeConfig {
    pub config: Config,
    /// The file it is read from and saved to: beside the executable unless told otherwise.
    pub path: PathBuf,
    /// A parse error to show, if the file existed but was malformed.
    pub error: Option<String>,
    /// The server's `mangosd.conf`, read at startup once the server folder is known; `Err` holds
    /// why it couldn't be read.
    pub server_conf: Option<Result<ServerConf, String>>,
}

impl ForgeConfig {
    /// The folder relative paths resolve against.
    pub fn base_dir(&self) -> PathBuf {
        self.path
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_else(|| PathBuf::from("."))
    }

    /// A folder setting as an absolute path; `None` while unset.
    pub fn resolve(&self, folder: &str) -> Option<PathBuf> {
        let folder = folder.trim();
        if folder.is_empty() {
            return None;
        }
        let p = PathBuf::from(folder);
        let p = if p.is_absolute() {
            p
        } else {
            self.base_dir().join(p)
        };
        Some(std::fs::canonicalize(&p).unwrap_or(p))
    }

    pub fn client_dir(&self) -> Option<PathBuf> {
        self.resolve(&self.config.client.folder)
    }

    pub fn server_dir(&self) -> Option<PathBuf> {
        self.resolve(&self.config.server.folder)
    }

    /// How a picked folder is written to the file: relative to the file when the two share a
    /// root (so the WoWServer tree can move, or be the same on two machines), else absolute.
    pub fn store_path(&self, folder: &Path) -> String {
        let base = std::fs::canonicalize(self.base_dir()).unwrap_or_else(|_| self.base_dir());
        let target = std::fs::canonicalize(folder).unwrap_or_else(|_| folder.to_path_buf());
        match relative_to(&target, &base) {
            Some(rel) if !rel.as_os_str().is_empty() => rel.to_string_lossy().replace('\\', "/"),
            _ => target.to_string_lossy().into_owned(),
        }
    }

    /// The database settings forge actually connects with: the file's, or, when
    /// `use_server_conf` is on and `mangosd.conf` was read, the server's own host, port, world
    /// database and patch. The login is always forge's own (`[sandbox]`), never the server's.
    pub fn effective_db(&self) -> DatabaseConfig {
        let db = &self.config.database;
        let mut out = match (&self.server_conf, db.use_server_conf) {
            (Some(Ok(conf)), true) => db.with_server_conf(conf),
            _ => db.clone(),
        };
        out.user = self.config.sandbox.db_user.clone();
        out.password = self.config.sandbox.db_password.clone();
        out
    }

    /// Publish's SQL folder, absolute (it needn't exist yet).
    pub fn publish_sql_dir(&self) -> PathBuf {
        let folder = self.config.publish.sql_folder.trim();
        let p = PathBuf::from(if folder.is_empty() {
            "../custom-sql"
        } else {
            folder
        });
        let p = if p.is_absolute() {
            p
        } else {
            self.base_dir().join(p)
        };
        normalize(&p)
    }

    /// The sandbox folder: always `sandbox` beside forge.toml (so beside forge itself; it may
    /// not exist yet). Nobody picks it: where it is never matters (Jacob's rule).
    pub fn sandbox_dir(&self) -> PathBuf {
        normalize(&self.base_dir().join(SANDBOX_FOLDER))
    }

    /// The server's data folder (maps, vmaps, mmaps, dbc): mangosd.conf's `DataDir`, which mangosd
    /// reads relative to where it runs, tried beside `mangosd`, the conf and the server folder.
    pub fn server_data_dir(&self, mangosd: &Path, conf: &Path) -> Option<PathBuf> {
        let data = match &self.server_conf {
            Some(Ok(c)) => c.data_dir.clone().unwrap_or_else(|| "data".into()),
            _ => "data".into(),
        };
        let data = PathBuf::from(data);
        let looks_right = |p: &Path| p.join("maps").is_dir() || p.join("vmaps").is_dir();
        if data.is_absolute() {
            return looks_right(&data).then(|| normalize(&data));
        }
        let mut bases: Vec<PathBuf> = Vec::new();
        bases.extend(mangosd.parent().map(Path::to_path_buf));
        bases.extend(conf.parent().map(Path::to_path_buf));
        bases.extend(self.server_dir());
        bases
            .into_iter()
            .map(|b| normalize(&b.join(&data)))
            .find(|p| looks_right(p))
    }

    /// Write the current config back to [`Self::path`].
    pub fn save(&mut self) -> Result<(), String> {
        let text = toml::to_string_pretty(&self.config).map_err(|e| e.to_string())?;
        let header = "# forge configuration (written by forge; comments are not preserved).\n\
                      # Relative folder paths are relative to this file.\n\n";
        if let Some(dir) = self.path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        std::fs::write(&self.path, format!("{header}{text}"))
            .map_err(|e| format!("{}: {e}", self.path.display()))?;
        self.error = None;
        Ok(())
    }
}

/// `p` with `.` and `..` folded away, without touching the disk (canonicalize needs the path to
/// exist, and on Windows adds a `\\?\` prefix).
pub fn normalize(p: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for c in p.components() {
        match c {
            Component::CurDir => {}
            Component::ParentDir => {
                if !out.pop() {
                    out.push("..");
                }
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

/// `target` relative to `base`, walking up with `..` as needed; `None` when they share no root
/// (different drives on Windows).
fn relative_to(target: &Path, base: &Path) -> Option<PathBuf> {
    let t: Vec<Component> = target.components().collect();
    let b: Vec<Component> = base.components().collect();
    // Different prefixes (drive letters) or roots: no relative path.
    if t.first() != b.first() {
        return None;
    }
    let common = t.iter().zip(&b).take_while(|(a, b)| a == b).count();
    // Sharing only the filesystem root is not worth a chain of `..`s.
    if common <= 1 {
        return None;
    }
    let mut out = PathBuf::new();
    for _ in common..b.len() {
        out.push("..");
    }
    for c in &t[common..] {
        out.push(c.as_os_str());
    }
    Some(out)
}

/// The command-line flags forge understands.
pub struct Args {
    /// `--config <path>`.
    pub config: Option<PathBuf>,
}

pub fn args() -> Args {
    let mut out = Args { config: None };
    let mut it = std::env::args().skip(1);
    while let Some(a) = it.next() {
        if a == "--config" {
            out.config = it.next().map(PathBuf::from);
        } else if let Some(p) = a.strip_prefix("--config=") {
            out.config = Some(PathBuf::from(p));
        }
    }
    out
}

/// Where forge's config is: beside the executable, so forge can be copied anywhere and run
/// (`--config` or `$FORGE_CONFIG` name another file).
fn config_path(args: &Args) -> PathBuf {
    let beside = || std::env::current_exe().ok().map(|exe| exe.with_file_name(FILE_NAME));
    args.config
        .clone()
        .or_else(|| std::env::var_os("FORGE_CONFIG").map(PathBuf::from))
        .or_else(beside)
        .unwrap_or_else(|| PathBuf::from(FILE_NAME))
}

/// forge's config, made with the defaults when there is none yet.
pub fn load(args: &Args) -> ForgeConfig {
    load_at(config_path(args))
}

fn load_at(path: PathBuf) -> ForgeConfig {
    let mut cfg = ForgeConfig {
        config: Config::default(),
        path,
        error: None,
        server_conf: None,
    };
    if cfg.path.is_file() {
        match std::fs::read_to_string(&cfg.path)
            .map_err(|e| e.to_string())
            .and_then(|t| toml::from_str::<Config>(&t).map_err(|e| e.to_string()))
        {
            Ok(config) => cfg.config = config,
            Err(e) => {
                eprintln!("forge: {} is not valid ({e}); using defaults", cfg.path.display());
                cfg.error = Some(e);
            }
        }
    } else {
        match cfg.save() {
            Ok(()) => eprintln!("forge: made {}", cfg.path.display()),
            Err(e) => eprintln!("forge: couldn't make its config ({e})"),
        }
    }
    if let Ok(path) = std::fs::canonicalize(&cfg.path) {
        cfg.path = path;
    }
    cfg
}

// ---------------------------------------------------------------------------------------------
// mangosd.conf

/// What forge takes from the server's `mangosd.conf`.
#[derive(Clone, Debug, PartialEq)]
pub struct ServerConf {
    pub host: String,
    pub port: u16,
    pub user: String,
    pub password: String,
    pub world_db: String,
    pub patch: Option<u32>,
    /// `DataDir`, as written.
    pub data_dir: Option<String>,
    /// The database names in `CharacterDatabase.Info` and `LogsDatabase.Info`.
    pub characters_db: Option<String>,
    pub logs_db: Option<String>,
}

/// Parse `WorldDatabase.Info = "host;port;user;password;database"` and `WowPatch = N`.
pub fn read_server_conf(conf: &Path) -> Result<ServerConf, String> {
    let text = std::fs::read_to_string(conf).map_err(|e| format!("{}: {e}", conf.display()))?;
    let mut info = None;
    let mut patch = None;
    let mut data_dir = None;
    let mut characters_db = None;
    let mut logs_db = None;
    let db_name = |v: &str| v.rsplit(';').next().map(str::to_string);
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('#') || line.is_empty() {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let value = value.trim().trim_matches('"');
        match key.trim() {
            "WorldDatabase.Info" => info = Some(value.to_string()),
            "WowPatch" => patch = value.parse().ok(),
            "DataDir" => data_dir = Some(value.to_string()),
            "CharacterDatabase.Info" => characters_db = db_name(value),
            "LogsDatabase.Info" => logs_db = db_name(value),
            _ => {}
        }
    }
    let info = info.ok_or("no WorldDatabase.Info line in mangosd.conf")?;
    let parts: Vec<&str> = info.split(';').collect();
    let [host, port, user, password, world_db] = parts.as_slice() else {
        return Err(format!(
            "WorldDatabase.Info should be \"host;port;user;password;database\", found {} fields",
            parts.len()
        ));
    };
    Ok(ServerConf {
        // "." means a local named pipe / socket to mangosd; forge connects over TCP.
        host: if *host == "." {
            "127.0.0.1".into()
        } else {
            host.to_string()
        },
        port: port.parse().unwrap_or(3306),
        user: user.to_string(),
        password: password.to_string(),
        world_db: world_db.to_string(),
        patch,
        data_dir,
        characters_db,
        logs_db,
    })
}

impl DatabaseConfig {
    /// This config with the server conf's host, port, world database and patch filled in (not
    /// its login: forge uses its own).
    pub fn with_server_conf(&self, conf: &ServerConf) -> Self {
        Self {
            host: conf.host.clone(),
            port: conf.port,
            world_db: conf.world_db.clone(),
            patch: conf.patch.unwrap_or(self.patch),
            ..self.clone()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_missing_config_is_made_where_it_is_looked_for() {
        let dir = std::env::temp_dir().join(format!("forge-config-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(FILE_NAME);

        let made = load_at(path.clone());
        assert!(path.is_file() && made.error.is_none());
        assert_eq!(made.config.client.folder, Config::default().client.folder);

        // What is in the file is used from then on.
        let mut edited = made;
        edited.config.viewer.start_map = 1;
        edited.save().unwrap();
        assert_eq!(load_at(path).config.viewer.start_map, 1);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
