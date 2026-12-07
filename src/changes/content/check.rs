//! The check that decides what may be written ([`step`]): a row is written only from a state
//! forge knows (what it was, or what forge last made it); anything else was changed outside
//! forge. And how one change of a row is folded into the next ([`merge`]).

use super::*;

pub(super) fn cell<'a>(row: &'a Row, name: &str) -> Option<&'a Value> {
    row.iter().find(|(c, _)| c == name).map(|(_, v)| v)
}

pub(crate) fn put_cell(row: &mut Row, name: &str, v: &Value) {
    if let Some((_, old)) = row.iter_mut().find(|(c, _)| c == name) {
        *old = v.clone();
    }
}

/// The columns where `after` differs from `before`.
pub(crate) fn diff_cols(before: &Row, after: &Row) -> Vec<Col> {
    after
        .iter()
        .filter_map(|(name, set)| {
            let was = cell(before, name).cloned().unwrap_or(Value::NULL);
            (!same_cell(&was, set)).then(|| Col { name: name.clone(), was, set: set.clone() })
        })
        .collect()
}

pub(crate) fn changed(cols: Vec<Col>) -> Option<Change> {
    (!cols.is_empty()).then_some(Change::Changed(cols))
}

/// What is tracked for a row after one more write to it (`before` → `after`, `None` = no row).
/// A row back to what it was isn't tracked any more.
pub fn merge(old: Option<&Change>, before: Option<&Row>, after: Option<&Row>) -> Option<Change> {
    match (old, before, after) {
        (None, None, None) => None,
        (None, None, Some(a)) => Some(Change::New(a.clone())),
        (None, Some(b), None) => Some(Change::Deleted(b.clone())),
        (None, Some(b), Some(a)) => changed(diff_cols(b, a)),
        (Some(Change::New(_)), _, Some(a)) => Some(Change::New(a.clone())),
        (Some(Change::New(_)), _, None) => None,
        (Some(Change::Changed(cols)), Some(b), Some(a)) => {
            let mut cols = cols.clone();
            // Every column the file names holds what the row holds now, written or not: one
            // put back outside forge before this write leaves the file with it.
            for c in cols.iter_mut() {
                if let Some(v) = cell(a, &c.name) {
                    c.set = v.clone();
                }
            }
            for d in diff_cols(b, a) {
                if !cols.iter().any(|c| c.name == d.name) {
                    cols.push(d);
                }
            }
            cols.retain(|c| !same_cell(&c.was, &c.set));
            changed(cols)
        }
        (Some(Change::Changed(cols)), Some(b), None) => {
            // The row as it was before forge's changes.
            let mut was = b.clone();
            for c in cols {
                put_cell(&mut was, &c.name, &c.was);
            }
            Some(Change::Deleted(was))
        }
        (Some(Change::Changed(_)), None, a) => a.map(|a| Change::New(a.clone())),
        (Some(Change::Deleted(was)), _, Some(a)) => changed(diff_cols(was, a)),
        (Some(Change::Deleted(_)), _, None) => old.cloned(),
    }
}

/// What to do with one row so the game matches the changes folder.
#[derive(Clone, Debug, PartialEq)]
pub enum Step {
    /// It is as the changes folder wants it.
    Fine,
    /// Make it this (`None` = remove it).
    Write(Option<Row>),
    /// It is something forge doesn't know: changed by something else. Why, as a sentence.
    Conflict(String),
}

/// The row the changes folder wants, given what is there. `Err` = it can't be made.
pub(super) fn goal(now: Option<&Change>, applied: Option<&Change>, actual: Option<&Row>) -> Result<Option<Row>, String> {
    // What forge made of it before and no longer wants goes back first.
    let revert = |row: &mut Row| {
        if let Some(Change::Changed(old)) = applied {
            for c in old {
                put_cell(row, &c.name, &c.was);
            }
        }
    };
    Ok(match now {
        Some(Change::New(set)) => Some(set.clone()),
        Some(Change::Deleted(_)) => None,
        Some(Change::Changed(cols)) => {
            let Some(a) = actual else {
                return Err("the row is gone".into());
            };
            let mut g = a.clone();
            revert(&mut g);
            for c in cols {
                put_cell(&mut g, &c.name, &c.set);
            }
            Some(g)
        }
        None => match (applied, actual) {
            (None, a) => a.cloned(),
            (Some(Change::New(_)), _) => None,
            (Some(Change::Deleted(was)), _) => Some(was.clone()),
            (Some(Change::Changed(_)), None) => None,
            (Some(Change::Changed(_)), Some(a)) => {
                let mut g = a.clone();
                revert(&mut g);
                Some(g)
            }
        },
    })
}

/// Whether what is there is a state forge knows: column by column, what the row was before
/// forge or what forge made it (now, or when it was last applied). A column neither change
/// names may hold anything.
pub(super) fn known(now: Option<&Change>, applied: Option<&Change>, actual: Option<&Row>) -> bool {
    let both = || [now, applied].into_iter().flatten();
    match actual {
        None => both().any(|c| matches!(c, Change::New(_) | Change::Deleted(_))),
        Some(a) => a.iter().all(|(name, v)| {
            let (mut named, mut hit) = (false, false);
            for c in both() {
                match c {
                    Change::New(r) | Change::Deleted(r) => {
                        if let Some(x) = cell(r, name) {
                            named = true;
                            hit |= same_cell(x, v);
                        }
                    }
                    Change::Changed(cols) => {
                        if let Some(col) = cols.iter().find(|c| c.name == *name) {
                            named = true;
                            hit |= same_cell(&col.was, v) || same_cell(&col.set, v);
                        }
                    }
                }
            }
            !named || hit
        }),
    }
}

/// The three-way check: `now` is what the changes folder says, `applied` what forge last made of the
/// row here (`None` = never touched), `actual` the row as it is.
pub fn step(now: Option<&Change>, applied: Option<&Change>, actual: Option<&Row>) -> Step {
    let goal = match goal(now, applied, actual) {
        Ok(g) => g,
        Err(why) => return Step::Conflict(why),
    };
    let fine = match (&goal, actual) {
        (None, None) => true,
        (Some(g), Some(a)) => same_row(g, a),
        _ => false,
    };
    if fine {
        Step::Fine
    } else if known(now, applied, actual) {
        Step::Write(goal)
    } else if actual.is_some() && matches!(now, Some(Change::New(_))) && applied.is_none() {
        Step::Conflict("another row already has this id".into())
    } else if actual.is_none() {
        Step::Conflict("the row is gone".into())
    } else {
        Step::Conflict("it was changed outside forge".into())
    }
}

/// The row forge would write over a conflict ("use the folder's"): `Err` when there is
/// nothing to write it on.
pub fn forced(now: Option<&Change>, applied: Option<&Change>, actual: Option<&Row>) -> Result<Option<Row>, String> {
    goal(now, applied, actual)
}

/// What stays tracked when a conflict is settled the other way ("keep what's there"): a
/// changed row keeps the columns that still differ from what they were, anything else is let
/// go (the row stays as it is and forge no longer follows it).
pub fn adopted(now: Option<&Change>, actual: Option<&Row>) -> Option<Change> {
    match (now, actual) {
        (Some(Change::Changed(cols)), Some(a)) => changed(
            cols.iter()
                .filter_map(|c| {
                    let set = cell(a, &c.name)?.clone();
                    (!same_cell(&c.was, &set)).then(|| Col { name: c.name.clone(), was: c.was.clone(), set })
                })
                .collect(),
        ),
        _ => None,
    }
}
