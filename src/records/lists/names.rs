//! The names forge gives shared lists ("Riverpaw Gnoll drops"; VMaNGOS has none), by (kind
//! key, id): `list-names.txt` in the changes folder, a line per name, `<kind> <id> <name>`.

use super::*;

/// The names' file, in the changes folder (not a `.toml`: those are changed records).
pub const NAMES_FILE: &str = "list-names.txt";

/// Every name, by (kind key, id). No file = no names; a line that isn't a name is skipped.
pub fn list_names(root: &Path) -> std::io::Result<HashMap<(String, u32), String>> {
    let text = match std::fs::read_to_string(root.join(NAMES_FILE)) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(HashMap::new()),
        Err(e) => return Err(e),
    };
    let mut out = HashMap::new();
    for line in text.lines() {
        let mut parts = line.splitn(3, ' ');
        let (Some(kind), Some(id), Some(name)) = (parts.next(), parts.next(), parts.next()) else { continue };
        if let (Ok(id), false) = (id.parse::<u32>(), name.trim().is_empty()) {
            out.insert((kind.to_string(), id), name.trim().to_string());
        }
    }
    Ok(out)
}

/// Name a list (an empty name takes its name away).
pub fn set_list_name(root: &Path, kind: &str, id: u32, name: &str) -> std::io::Result<()> {
    let mut names = list_names(root)?;
    let name: String = name.trim().chars().filter(|c| !c.is_control()).take(255).collect();
    if name.is_empty() {
        names.remove(&(kind.to_string(), id));
    } else {
        names.insert((kind.to_string(), id), name);
    }
    let file = root.join(NAMES_FILE);
    if names.is_empty() {
        return crate::changes::store::remove_file(&file);
    }
    let mut lines: Vec<((String, u32), String)> = names.into_iter().collect();
    lines.sort();
    let text: String = lines.iter().map(|((kind, id), name)| format!("{kind} {id} {name}\n")).collect();
    crate::changes::store::replace_file(&file, text.as_bytes())
}

/// What a list is called: its name, else "Shared drop list 4000".
pub fn list_title(names: &HashMap<(String, u32), String>, kind: &ListKind, id: u32) -> String {
    names
        .get(&(kind.key.to_string(), id))
        .cloned()
        .unwrap_or_else(|| format!("{} {id}", kind.title))
}
