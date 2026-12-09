//! Records on the wire: a [`Record`] as JSON for the page and back, every value keeping its
//! MySQL type so an untouched row comes back exactly as it was read (and Save's diff sees no
//! change in it).
//!
//! A cell: `null`, `{"i": -3}`, `{"u": 3}`, `{"f": 1.5}`, `{"d": 1.5}`, `{"s": "text"}`; any
//! other value (bytes that aren't text, dates) as `{"raw": …}` in the history's own form.
//! A FLOAT (`f`) goes as the shortest number that reads back as the same one ([`plain`]): 1.02,
//! where its 32 bits widened to the page's 64 would show 1.0199999809265137.
//! A row: `[["column", cell], …]` (pairs, so the columns keep their order).
//! A record: `{"parts": [{"table": "…", "rows": [row, …]}], "defaults": [["table", row], …],
//! "limits": [["table", "column", min, max], …]}`.

use mysql::Value;
use serde_json::{json, Value as J};

use crate::changes::history::{cell_to_json, json_to_cell, Row};
use crate::records::record::{plain, Part, Record};

pub fn cell(v: &Value) -> J {
    match v {
        Value::NULL => J::Null,
        Value::Int(i) => json!({ "i": i }),
        Value::UInt(u) => json!({ "u": u }),
        Value::Float(f) if f.is_finite() => json!({ "f": plain(*f) }),
        Value::Double(d) if d.is_finite() => json!({ "d": d }),
        Value::Bytes(b) => match std::str::from_utf8(b) {
            Ok(s) => json!({ "s": s }),
            Err(_) => json!({ "raw": cell_to_json(v) }),
        },
        other => json!({ "raw": cell_to_json(other) }),
    }
}

pub fn to_cell(j: &J) -> Result<Value, String> {
    if j.is_null() {
        return Ok(Value::NULL);
    }
    let bad = || format!("an unreadable value: {j}");
    let (tag, v) = j.as_object().and_then(|o| o.iter().next()).ok_or_else(bad)?;
    Ok(match tag.as_str() {
        "i" => Value::Int(v.as_i64().or_else(|| v.as_f64().map(|f| f as i64)).ok_or_else(bad)?),
        "u" => Value::UInt(v.as_u64().or_else(|| v.as_f64().map(|f| f.max(0.0) as u64)).ok_or_else(bad)?),
        "f" => Value::Float(v.as_f64().ok_or_else(bad)? as f32),
        "d" => Value::Double(v.as_f64().ok_or_else(bad)?),
        "s" => Value::Bytes(v.as_str().ok_or_else(bad)?.as_bytes().to_vec()),
        "raw" => json_to_cell(v).map_err(|e| e.to_string())?,
        _ => return Err(bad()),
    })
}

pub fn row(r: &Row) -> J {
    J::Array(r.iter().map(|(c, v)| json!([c, cell(v)])).collect())
}

pub fn to_row(j: &J) -> Result<Row, String> {
    j.as_array()
        .ok_or("a row that isn't a list")?
        .iter()
        .map(|pair| {
            let name = pair[0].as_str().ok_or("a column without a name")?;
            Ok((name.to_string(), to_cell(&pair[1])?))
        })
        .collect()
}

pub fn record(r: &Record) -> J {
    let parts: Vec<J> = r
        .parts
        .iter()
        .map(|p| json!({"table": p.table, "rows": p.rows.iter().map(row).collect::<Vec<_>>()}))
        .collect();
    let mut defaults: Vec<(&String, &Row)> = r.defaults.iter().collect();
    defaults.sort_by_key(|(t, _)| *t);
    let defaults: Vec<J> = defaults.into_iter().map(|(t, d)| json!([t, row(d)])).collect();
    // Past what a page's numbers hold exactly, a limit is as good as none.
    const SAFE: i64 = 9_007_199_254_740_991;
    let mut limits: Vec<J> = r
        .limits
        .iter()
        .map(|((t, c), (lo, hi))| json!([t, c, (*lo).max(-SAFE), (*hi).min(SAFE)]))
        .collect();
    limits.sort_by_key(|l| l.to_string());
    json!({"parts": parts, "defaults": defaults, "limits": limits})
}

/// The page's edited record: its parts as sent, the defaults and limits of the record it was
/// loaded as (the page never changes those).
pub fn to_record(j: &J, loaded: &Record) -> Result<Record, String> {
    let mut parts = Vec::new();
    for p in j["parts"].as_array().ok_or("a record without parts")? {
        let table = p["table"].as_str().ok_or("a part without a table")?.to_string();
        let rows = p["rows"]
            .as_array()
            .ok_or("a part without rows")?
            .iter()
            .map(to_row)
            .collect::<Result<Vec<Row>, String>>()?;
        parts.push(Part { table, rows });
    }
    Ok(Record {
        parts,
        defaults: loaded.defaults.clone(),
        limits: loaded.limits.clone(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every kind of value comes back exactly as it went, in the same column order.
    #[test]
    fn a_record_comes_back_as_it_went() {
        let mut r = Record::default();
        r.rows_mut("t").push(vec![
            ("b".to_string(), Value::UInt(7)),
            ("a".to_string(), Value::Int(-7)),
            ("f".to_string(), Value::Float(1.2)),
            ("d".to_string(), Value::Double(0.1)),
            ("s".to_string(), Value::Bytes(b"h\xc3\xa9llo".to_vec())),
            ("x".to_string(), Value::Bytes(vec![0xff, 0x00])),
            ("n".to_string(), Value::NULL),
            ("when".to_string(), Value::Date(2026, 12, 4, 1, 2, 3, 4)),
        ]);
        // Through text, as it travels.
        let text = record(&r).to_string();
        let back = to_record(&serde_json::from_str(&text).unwrap(), &r).unwrap();
        assert_eq!(back.parts, r.parts);
    }

    /// A FLOAT reads on the page as it was typed, and comes back the same 32 bits.
    #[test]
    fn a_float_is_sent_as_typed() {
        assert_eq!(cell(&Value::Float(1.02)).to_string(), r#"{"f":1.02}"#);
        assert_eq!(cell(&Value::Float(0.14)).to_string(), r#"{"f":0.14}"#);
        for f in [1.02_f32, 1.8, 0.9, 0.14, 300.0, 20.05, 1e-6, 16_777_217.0, f32::MAX, f32::MIN_POSITIVE, -3.3] {
            let sent: J = serde_json::from_str(&cell(&Value::Float(f)).to_string()).unwrap();
            assert_eq!(to_cell(&sent).unwrap(), Value::Float(f), "{f}");
        }
    }
}
