//! Rows and their values: read typed from the database, compared as the database would
//! compare them, and written as JSON exactly (a FLOAT as its bits), so what forge puts back
//! is what was there.

use super::*;

/// A value as JSON, keeping its MySQL type: floats as their bits, bytes as text when they are
/// UTF-8, else hex.
pub fn cell_to_json(v: &Value) -> J {
    match v {
        Value::NULL => J::Null,
        Value::Int(i) => json!({ "i": i }),
        Value::UInt(u) => json!({ "u": u }),
        Value::Float(f) => json!({ "f": f.to_bits() }),
        Value::Double(d) => json!({ "d": d.to_bits() }),
        Value::Bytes(b) => match std::str::from_utf8(b) {
            Ok(s) => json!({ "s": s }),
            Err(_) => json!({ "x": hex_encode(b) }),
        },
        Value::Date(y, mo, d, h, mi, s, us) => json!({ "date": [y, mo, d, h, mi, s, us] }),
        Value::Time(neg, d, h, mi, s, us) => json!({ "time": [neg, d, h, mi, s, us] }),
    }
}

pub fn json_to_cell(j: &J) -> HResult<Value> {
    let bad = || HistoryError::Other(format!("unreadable stored value {j}"));
    if j.is_null() {
        return Ok(Value::NULL);
    }
    let obj = j.as_object().ok_or_else(bad)?;
    let (tag, v) = obj.iter().next().ok_or_else(bad)?;
    let n = |v: &J| v.as_u64().ok_or_else(bad);
    Ok(match tag.as_str() {
        "i" => Value::Int(v.as_i64().ok_or_else(bad)?),
        "u" => Value::UInt(n(v)?),
        "f" => Value::Float(f32::from_bits(n(v)? as u32)),
        "d" => Value::Double(f64::from_bits(n(v)?)),
        "s" => Value::Bytes(v.as_str().ok_or_else(bad)?.as_bytes().to_vec()),
        "x" => Value::Bytes(hex_decode(v.as_str().ok_or_else(bad)?).ok_or_else(bad)?),
        "date" => {
            let a = v.as_array().filter(|a| a.len() == 7).ok_or_else(bad)?;
            let g = |i: usize| a[i].as_u64().ok_or_else(bad);
            Value::Date(
                g(0)? as u16,
                g(1)? as u8,
                g(2)? as u8,
                g(3)? as u8,
                g(4)? as u8,
                g(5)? as u8,
                g(6)? as u32,
            )
        }
        "time" => {
            let a = v.as_array().filter(|a| a.len() == 6).ok_or_else(bad)?;
            let g = |i: usize| a[i].as_u64().ok_or_else(bad);
            Value::Time(
                a[0].as_bool().ok_or_else(bad)?,
                g(1)? as u32,
                g(2)? as u8,
                g(3)? as u8,
                g(4)? as u8,
                g(5)? as u32,
            )
        }
        _ => return Err(bad()),
    })
}

fn hex_encode(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn hex_decode(s: &str) -> Option<Vec<u8>> {
    if !s.len().is_multiple_of(2) {
        return None;
    }
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(s.get(i..i + 2)?, 16).ok())
        .collect()
}

pub fn row_to_json(row: &Row) -> String {
    let arr: Vec<J> = row
        .iter()
        .map(|(c, v)| json!([c, cell_to_json(v)]))
        .collect();
    J::Array(arr).to_string()
}

pub fn row_from_json(text: &str) -> HResult<Row> {
    let j: J = serde_json::from_str(text).map_err(|e| HistoryError::Other(e.to_string()))?;
    let arr = j
        .as_array()
        .ok_or_else(|| HistoryError::Other("stored row is not a list".into()))?;
    arr.iter()
        .map(|pair| {
            let name = pair
                .get(0)
                .and_then(J::as_str)
                .ok_or_else(|| HistoryError::Other("stored row has no column name".into()))?;
            let v = json_to_cell(pair.get(1).unwrap_or(&J::Null))?;
            Ok((name.to_string(), v))
        })
        .collect()
}

/// Two values the database would call the same: a number is the same number whether it was
/// read as signed or unsigned, a FLOAT the same whether a file gave it back as an f32 or f64.
pub(crate) fn same_cell(a: &Value, b: &Value) -> bool {
    use Value::{Double, Float, Int, UInt};
    match (a, b) {
        (Int(x), UInt(y)) | (UInt(y), Int(x)) => u64::try_from(*x).is_ok_and(|x| x == *y),
        (Float(x), Float(y)) => x == y || x.to_bits() == y.to_bits(),
        (Double(x), Double(y)) => x == y || x.to_bits() == y.to_bits(),
        (Float(x), Double(y)) | (Double(y), Float(x)) => f64::from(*x) == *y || (*y as f32).to_bits() == x.to_bits(),
        _ => a == b,
    }
}

/// Rows equal column by column, whatever their column order.
pub(crate) fn same_row(a: &Row, b: &Row) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let m: HashMap<&str, &Value> = a.iter().map(|(c, v)| (c.as_str(), v)).collect();
    b.iter().all(|(c, v)| m.get(c.as_str()).is_some_and(|x| same_cell(x, v)))
}

/// Read rows with the binary protocol, so values come back typed (a FLOAT as an f32, not text).
pub fn read_rows(conn: &mut Conn, query: &str, params: Vec<Value>) -> HResult<Vec<Row>> {
    let params = if params.is_empty() {
        Params::Empty
    } else {
        Params::Positional(params)
    };
    let rows: Vec<mysql::Row> = conn.exec(query, params)?;
    Ok(rows
        .into_iter()
        .map(|r| {
            let names: Vec<String> = r
                .columns_ref()
                .iter()
                .map(|c| c.name_str().into_owned())
                .collect();
            names.into_iter().zip(r.unwrap()).collect()
        })
        .collect())
}
