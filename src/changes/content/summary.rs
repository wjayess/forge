//! What the Changes window lists: the changes and the things they changed ([`subject`]), each
//! row's change in words ([`shown_text`]), and a value set back cancelling out
//! ([`cancel_back`]).

use super::*;

/// One change, for the Changes window.
#[derive(Clone, Debug, PartialEq)]
pub struct ChangeSummary {
    /// Names it for a Restore.
    pub id: String,
    /// "Edit creature Hogger (448)".
    pub label: String,
    /// When it was made (seconds since 1970).
    pub time: u64,
    /// Each row it wrote: the number of them is the rows it affected.
    pub rows: Vec<RowSummary>,
    /// What restoring it would take from later changes (asked about first).
    pub affected: Vec<Affected>,
}

/// A new change's columns against a row's earlier steps: a column set back to what it was
/// before an earlier change (the latest such) cancels out with it. That column leaves every
/// step from that one on, and the new one; a step left with nothing goes. Returns the ops for
/// the earlier steps (to apply in order) and the new step's columns left.
pub fn cancel_back(row: &Id, log: &[Logged], cols: Vec<Col>) -> (Vec<LogOp>, Vec<Col>) {
    let mut sim = log.to_vec();
    let mut ops = Vec::new();
    let mut left = Vec::new();
    let has = |s: &Logged, name: &str| match &s.change {
        Change::Changed(cs) => cs.iter().find(|c| c.name == name).cloned(),
        _ => None,
    };
    for c in cols {
        let back = sim.iter().rposition(|s| has(s, &c.name).is_some_and(|e| same_cell(&e.was, &c.set)));
        let Some(k) = back else {
            left.push(c);
            continue;
        };
        // Last first, so a removal leaves the earlier places as they are.
        for j in (k..sim.len()).rev() {
            let Change::Changed(cs) = &sim[j].change else { continue };
            if !cs.iter().any(|x| x.name == c.name) {
                continue;
            }
            let kept: Vec<Col> = cs.iter().filter(|x| x.name != c.name).cloned().collect();
            if kept.is_empty() {
                let gone = sim.remove(j);
                ops.push(LogOp::Remove(row.clone(), j, gone));
            } else {
                let now = Logged { change: Change::Changed(kept), ..sim[j].clone() };
                ops.push(LogOp::Put(row.clone(), sim[j].clone(), now.clone()));
                sim[j] = now;
            }
        }
    }
    (ops, left)
}

/// One thing that was changed (a creature, a spawn, an item…) with its changes, newest first.
#[derive(Clone, Debug, PartialEq)]
pub struct RecordSummary {
    /// Which thing ("creature 448", "creature guid 1").
    pub key: String,
    /// "Creature Hogger (448)", from its newest change.
    pub title: String,
    /// When it was last changed.
    pub time: u64,
    pub changes: Vec<ChangeSummary>,
    /// What restoring all of it would take from other things' later changes.
    pub affected: Vec<Affected>,
}

/// The thing a change was made to, from its label ("Edit creature Hogger (448)" → creature
/// 448, "Move creature Hogger (guid 1)" → that spawn): its key and its title. A label of
/// another shape ("Keep: creature_template 448") is its own thing.
pub fn subject(label: &str) -> (String, String) {
    let own = || {
        let t = label.strip_prefix("Keep: ").unwrap_or(label);
        (format!("other {t}"), t.to_string())
    };
    let l = label.strip_suffix(" to ground").unwrap_or(label);
    let l = l.strip_suffix(" and its lists").unwrap_or(l);
    let Some((verb, rest)) = l.split_once(' ') else { return own() };
    if !matches!(verb, "Edit" | "Add" | "Delete" | "Move" | "Turn" | "Snap") {
        return own();
    }
    let Some((kind, after)) = rest.split_once(' ') else { return own() };
    let Some(word) = (match kind {
        "creature" => Some("Creature"),
        "gameobject" => Some("Gameobject"),
        "item" => Some("Item"),
        "quest" => Some("Quest"),
        "display" => Some("Display"),
        _ => None,
    }) else {
        return own();
    };
    if let Some(at) = after.rfind(" (guid ").filter(|_| after.ends_with(')')) {
        let guid = &after[at + 7..after.len() - 1];
        return (format!("{kind} guid {guid}"), format!("{word} spawn {after}"));
    }
    let id = if kind == "display" {
        after.split(' ').next().unwrap_or("")
    } else {
        match (after.rfind('('), after.ends_with(')')) {
            (Some(at), true) => &after[at + 1..after.len() - 1],
            _ => return own(),
        }
    };
    (format!("{kind} {id}"), format!("{word} {after}"))
}

/// One row a change wrote, as the Changes window lists it.
#[derive(Clone, Debug, PartialEq)]
pub struct RowSummary {
    /// Which row ("creature_template 448 / 1"), only when the change wrote several.
    pub head: String,
    /// "added", "changed" or "deleted".
    pub how: &'static str,
    /// A changed row's columns: each its name and "name was → set".
    pub cols: Vec<(String, String)>,
}

/// A value as a line of the Changes window shows it: text in quotes, cut past 32 characters.
pub(crate) fn shown_text(v: &Value) -> String {
    match v {
        Value::NULL => "NULL".into(),
        Value::Int(i) => i.to_string(),
        Value::UInt(u) => u.to_string(),
        Value::Float(f) => f.to_string(),
        Value::Double(d) => d.to_string(),
        Value::Bytes(b) => {
            let s = String::from_utf8_lossy(b);
            let short: String = s.chars().take(32).collect();
            if short.len() < s.len() {
                format!("\"{short}…\"")
            } else {
                format!("\"{short}\"")
            }
        }
        _ => "…".into(),
    }
}
