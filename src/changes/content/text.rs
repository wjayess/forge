//! A file's text: a changed record as TOML, written and read back exactly (a FLOAT that
//! prints short reads as the same bits, bytes that aren't text as hex).

use super::*;

pub(super) fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

pub(super) fn unhex(s: &str) -> Option<Vec<u8>> {
    if !s.len().is_multiple_of(2) {
        return None;
    }
    (0..s.len()).step_by(2).map(|i| u8::from_str_radix(s.get(i..i + 2)?, 16).ok()).collect()
}

pub(super) fn quoted(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 || c as u32 == 0x7f => out.push_str(&format!("\\u{:04X}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

pub(super) fn name(s: &str) -> String {
    let bare = !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-');
    if bare {
        s.to_string()
    } else {
        quoted(s)
    }
}

pub(super) fn float_text(f: f64, short: String) -> String {
    if f.is_nan() {
        "nan".into()
    } else if f.is_infinite() {
        if f > 0.0 { "inf".into() } else { "-inf".into() }
    } else {
        short
    }
}

/// A value as TOML. A NULL has no spelling: callers leave it out.
pub(super) fn value_text(v: &Value) -> String {
    match v {
        Value::NULL => "\"\"".into(),
        Value::Int(i) => i.to_string(),
        Value::UInt(u) if i64::try_from(*u).is_ok() => u.to_string(),
        Value::UInt(u) => quoted(&u.to_string()),
        Value::Float(f) => float_text(f64::from(*f), format!("{f:?}")),
        Value::Double(d) => float_text(*d, format!("{d:?}")),
        Value::Bytes(b) => match std::str::from_utf8(b) {
            Ok(s) => quoted(s),
            Err(_) => format!("{{ hex = \"{}\" }}", hex(b)),
        },
        Value::Date(y, mo, d, h, mi, s, us) => format!("{{ date = [{y}, {mo}, {d}, {h}, {mi}, {s}, {us}] }}"),
        Value::Time(neg, d, h, mi, s, us) => {
            format!("{{ time = [{}, {d}, {h}, {mi}, {s}, {us}] }}", u8::from(*neg))
        }
    }
}

/// The f32 a file's number stands for. A file holds the shortest text that reads back as the
/// f32; TOML reads it as an f64, and rounding that again could land one step off.
pub(super) fn nearest_f32(y: f64) -> f32 {
    let c = y as f32;
    let fits = |c: f32| format!("{c:?}").parse::<f64>().ok() == Some(y);
    if fits(c) {
        return c;
    }
    [c.next_up(), c.next_down()].into_iter().find(|n| fits(*n)).unwrap_or(c)
}

pub(super) fn read_value(v: &toml::Value, kind: Kind) -> Result<Value, String> {
    let bad = || format!("unreadable value {v}");
    Ok(match v {
        toml::Value::Integer(i) => match kind {
            Kind::Float => Value::Float(*i as f32),
            Kind::Double => Value::Double(*i as f64),
            Kind::UInt if *i >= 0 => Value::UInt(*i as u64),
            Kind::Text => Value::Bytes(i.to_string().into_bytes()),
            _ => Value::Int(*i),
        },
        toml::Value::Float(f) => match kind {
            Kind::Float => Value::Float(nearest_f32(*f)),
            Kind::Int | Kind::UInt => Value::Int(*f as i64),
            Kind::Text => Value::Bytes(format!("{f:?}").into_bytes()),
            _ => Value::Double(*f),
        },
        toml::Value::String(s) => match kind {
            Kind::UInt => Value::UInt(s.parse().map_err(|_| bad())?),
            Kind::Int => Value::Int(s.parse().map_err(|_| bad())?),
            Kind::Float => Value::Float(s.parse().map_err(|_| bad())?),
            Kind::Double => Value::Double(s.parse().map_err(|_| bad())?),
            _ => Value::Bytes(s.clone().into_bytes()),
        },
        toml::Value::Boolean(b) => Value::Int(i64::from(*b)),
        toml::Value::Table(t) => {
            let nums = |key: &str, n: usize| -> Option<Vec<u64>> {
                let a = t.get(key)?.as_array()?;
                (a.len() == n).then(|| a.iter().filter_map(|x| x.as_integer().map(|i| i as u64)).collect::<Vec<_>>()).filter(|v| v.len() == n)
            };
            if let Some(h) = t.get("hex").and_then(|h| h.as_str()) {
                Value::Bytes(unhex(h).ok_or_else(bad)?)
            } else if let Some(a) = nums("date", 7) {
                Value::Date(a[0] as u16, a[1] as u8, a[2] as u8, a[3] as u8, a[4] as u8, a[5] as u8, a[6] as u32)
            } else if let Some(a) = nums("time", 6) {
                Value::Time(a[0] != 0, a[1] as u32, a[2] as u8, a[3] as u8, a[4] as u8, a[5] as u32)
            } else {
                return Err(bad());
            }
        }
        _ => return Err(bad()),
    })
}

/// A whole row's lines, and its NULL columns.
pub(super) fn row_lines(row: &Row, out: &mut String) -> Vec<String> {
    let mut nulls = Vec::new();
    for (c, v) in row {
        if matches!(v, Value::NULL) {
            nulls.push(c.clone());
        } else {
            out.push_str(&format!("{} = {}\n", name(c), value_text(v)));
        }
    }
    nulls
}

/// One file's text: the rows in order, under a comment saying what last changed them; each
/// row followed by its steps (`logs`), oldest first.
pub fn file_text(label: &str, entries: &[&Entry], logs: &BTreeMap<Id, Vec<Logged>>) -> String {
    let mut out = String::new();
    let label = label.replace(['\n', '\r'], " ");
    if !label.trim().is_empty() {
        out.push_str(&format!("# {}\n", label.trim()));
    }
    for e in entries {
        if !out.is_empty() {
            out.push('\n');
        }
        out.push_str(&format!("[[row]]\ntable = {}\n", quoted(&e.id.table)));
        change_text("row", &e.key, &e.change, true, &mut out);
        for step in logs.get(&e.id).map_or(&[][..], |l| l.as_slice()) {
            let label = step.label.replace(['\n', '\r'], " ");
            out.push_str(&format!("\n[[row.log]]\nid = {}\ntime = {}\nlabel = {}\n", quoted(&step.id), step.time, quoted(label.trim())));
            change_text("row.log", &e.key, &step.change, false, &mut out);
        }
    }
    out
}

/// A change's lines under `[[<prefix>]]`: what kind, then its columns or its whole row (a
/// changed row's key only where `key` asks for it).
pub(super) fn change_text(prefix: &str, key: &[(String, Value)], change: &Change, with_key: bool, out: &mut String) {
    let whole = |word: &str, side: &str, row: &Row, out: &mut String| {
        let mut body = String::new();
        let nulls = row_lines(row, &mut body);
        out.push_str(&format!("change = \"{word}\"\n"));
        if !nulls.is_empty() {
            let list: Vec<String> = nulls.iter().map(|n| quoted(n)).collect();
            out.push_str(&format!("null = [{}]\n", list.join(", ")));
        }
        out.push_str(&format!("[{prefix}.{side}]\n{body}"));
    };
    match change {
        Change::New(row) => whole("new", "set", row, out),
        Change::Deleted(row) => whole("deleted", "was", row, out),
        Change::Changed(cols) => {
            out.push_str("change = \"changed\"\n");
            if with_key {
                let key: Vec<String> = key.iter().map(|(c, v)| format!("{} = {}", name(c), value_text(v))).collect();
                out.push_str(&format!("key = {{ {} }}\n", key.join(", ")));
            }
            out.push_str(&format!("[{prefix}.columns]\n"));
            for c in cols {
                let mut sides = Vec::new();
                if !matches!(c.was, Value::NULL) {
                    sides.push(format!("was = {}", value_text(&c.was)));
                }
                if !matches!(c.set, Value::NULL) {
                    sides.push(format!("set = {}", value_text(&c.set)));
                }
                out.push_str(&format!("{} = {{ {} }}\n", name(&c.name), sides.join(", ")));
            }
        }
    }
}

/// A file's rows, each with its steps.
pub type FileRows = Vec<(Entry, Vec<Logged>)>;

/// A file's label (its first comment line), rows, and each row's steps.
pub fn read_file(text: &str, shape: &dyn Shape) -> Result<(String, FileRows), String> {
    let label = text.lines().next().and_then(|l| l.strip_prefix('#')).map_or(String::new(), |l| l.trim().to_string());
    let doc: toml::Table = toml::from_str(text).map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    let rows = match doc.get("row") {
        None => return Ok((label, out)),
        Some(r) => r.as_array().ok_or("`row` isn't a list")?,
    };
    for r in rows {
        let r = r.as_table().ok_or("a row isn't a table")?;
        let table = r.get("table").and_then(|t| t.as_str()).ok_or("a row has no table")?;
        let (key, change) = read_change(r, table, None, shape)?;
        let mut steps = Vec::new();
        if let Some(log) = r.get("log") {
            for l in log.as_array().ok_or(format!("a {table} row's `log` isn't a list"))? {
                let l = l.as_table().ok_or(format!("a {table} row's step isn't a table"))?;
                let id = l.get("id").and_then(|v| v.as_str()).ok_or(format!("a {table} row's step has no id"))?;
                let time = l.get("time").and_then(|v| v.as_integer()).unwrap_or(0).max(0) as u64;
                let label = l.get("label").and_then(|v| v.as_str()).unwrap_or("").to_string();
                let (_, change) = read_change(l, table, Some(&key), shape)?;
                steps.push(Logged { id: id.to_string(), time, label, change });
            }
        }
        out.push((Entry { id: Id::of(table, &key), key, change }, steps));
    }
    Ok((label, out))
}

/// A change written by [`change_text`]: its row's key (`key` when it is known, as for a step)
/// and the change.
pub(super) fn read_change(r: &toml::Table, table: &str, key: Option<&[(String, Value)]>, shape: &dyn Shape) -> Result<(Vec<(String, Value)>, Change), String> {
    let pk = shape.key(table);
    // TOML hands a table's names back sorted: put them in the table's own order.
    let order = shape.columns(table);
    let place = |c: &str| order.iter().position(|o| o == c).unwrap_or(usize::MAX);
    let nulls: Vec<&str> = r.get("null").and_then(|n| n.as_array()).map(|a| a.iter().filter_map(|x| x.as_str()).collect()).unwrap_or_default();
    let whole = |side: &str| -> Result<Row, String> {
        let t = r.get(side).and_then(|t| t.as_table()).ok_or(format!("a {table} row has no [{side}]"))?;
        let mut row: Row = Vec::new();
        for (c, v) in t {
            row.push((c.clone(), read_value(v, shape.kind(table, c)).map_err(|e| format!("{table}.{c}: {e}"))?));
        }
        row.extend(nulls.iter().map(|c| (c.to_string(), Value::NULL)));
        row.sort_by_key(|(c, _)| place(c));
        Ok(row)
    };
    Ok(match r.get("change").and_then(|c| c.as_str()) {
        Some("new") => {
            let row = whole("set")?;
            (key.map_or_else(|| History::key_of(&pk, &row), <[_]>::to_vec), Change::New(row))
        }
        Some("deleted") => {
            let row = whole("was")?;
            (key.map_or_else(|| History::key_of(&pk, &row), <[_]>::to_vec), Change::Deleted(row))
        }
        Some("changed") => {
            let key = match key {
                Some(k) => k.to_vec(),
                None => {
                    let k = r.get("key").and_then(|k| k.as_table()).ok_or(format!("a changed {table} row has no key"))?;
                    // In the table's own key order when the file's names are that key.
                    let order: Vec<String> =
                        if pk.iter().all(|c| k.contains_key(c)) && pk.len() == k.len() { pk.clone() } else { k.keys().cloned().collect() };
                    let mut key: Vec<(String, Value)> = Vec::new();
                    for c in order {
                        key.push((c.clone(), read_value(&k[&c], shape.kind(table, &c)).map_err(|e| format!("{table}.{c}: {e}"))?));
                    }
                    key
                }
            };
            let cols = r.get("columns").and_then(|c| c.as_table()).ok_or(format!("a changed {table} row has no columns"))?;
            let mut list = Vec::new();
            for (c, sides) in cols {
                let sides = sides.as_table().ok_or(format!("{table}.{c} isn't {{ was, set }}"))?;
                let side = |s: &str| -> Result<Value, String> {
                    match sides.get(s) {
                        None => Ok(Value::NULL),
                        Some(v) => read_value(v, shape.kind(table, c)).map_err(|e| format!("{table}.{c}: {e}")),
                    }
                };
                list.push(Col { name: c.clone(), was: side("was")?, set: side("set")? });
            }
            list.sort_by_key(|c| place(&c.name));
            (key, Change::Changed(list))
        }
        other => return Err(format!("a {table} row's change is {other:?}, not new, changed or deleted")),
    })
}
