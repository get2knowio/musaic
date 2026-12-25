//! One form for both stores' answers, so they can be compared before any time
//! counts, and a name for the first difference.

use serde_json::Value;

/// The text of `value` with object keys sorted.
pub fn to_text(value: &Value) -> String {
    let mut out = String::new();
    write(value, &mut out);
    out
}

fn write(value: &Value, out: &mut String) {
    match value {
        Value::Object(map) => {
            let mut keys: Vec<&String> = map.keys().collect();
            keys.sort();
            out.push('{');
            for key in keys {
                out.push_str(&Value::from(key.as_str()).to_string());
                out.push(':');
                write(&map[key], out);
                out.push(',');
            }
            out.push('}');
        }
        Value::Array(items) => {
            out.push('[');
            for item in items {
                write(item, out);
                out.push(',');
            }
            out.push(']');
        }
        other => out.push_str(&other.to_string()),
    }
}

/// For answers whose call promises no order.
pub fn sorted(mut items: Vec<Value>) -> Vec<Value> {
    items.sort_by_cached_key(to_text);
    items
}

/// FNV-1a, 64 bits: enough to tell two contents apart, stable across builds.
pub fn digest<'a>(parts: impl IntoIterator<Item = &'a str>) -> String {
    let mut hash = 0xcbf2_9ce4_8422_2325_u64;
    for part in parts {
        for byte in part.bytes().chain([0]) {
            hash ^= u64::from(byte);
            hash = hash.wrapping_mul(0x0100_0000_01b3);
        }
    }
    format!("{hash:016x}")
}

/// `None` when equal, else where they first differ.
pub fn difference(expected: &Value, actual: &Value) -> Option<String> {
    differ("answer", expected, actual)
}

fn differ(at: &str, a: &Value, b: &Value) -> Option<String> {
    match (a, b) {
        (Value::Object(x), Value::Object(y)) => {
            let mut keys: Vec<&String> = x.keys().chain(y.keys()).collect();
            keys.sort();
            keys.dedup();
            keys.into_iter().find_map(|k| match (x.get(k), y.get(k)) {
                (Some(a), Some(b)) => differ(&format!("{at}.{k}"), a, b),
                (Some(_), None) => Some(format!("{at}.{k} is missing")),
                _ => Some(format!("{at}.{k} is not expected")),
            })
        }
        (Value::Array(x), Value::Array(y)) => {
            if x.len() != y.len() {
                return Some(format!("{at}: {} items expected, {}", x.len(), y.len()));
            }
            x.iter()
                .zip(y)
                .enumerate()
                .find_map(|(i, (a, b))| differ(&format!("{at}[{i}]"), a, b))
        }
        _ if a == b => None,
        _ => {
            let short = |v: &Value| v.to_string().chars().take(80).collect::<String>();
            Some(format!("{at}: expected {}, found {}", short(a), short(b)))
        }
    }
}

/// Table name to rows, reduced to a row count and a digest per table, with what
/// is random in every catalog (the library epoch, the id of a scan's record)
/// left out. Empty tables are dropped.
pub fn summarize(tables: Vec<(String, Vec<Value>)>, epoch: &str) -> Value {
    let mut out = serde_json::Map::new();
    for (name, rows) in tables {
        if rows.is_empty() {
            continue;
        }
        let count = rows.len();
        let mut texts: Vec<String> = rows
            .into_iter()
            .map(|mut row| {
                if let Value::Object(map) = &mut row {
                    let id = match name.as_str() {
                        "scan_commits" => "id",
                        _ => "scan_id",
                    };
                    if let Some(value) = map.get_mut(id) {
                        *value = Value::from("<scan>");
                    }
                    for value in map.values_mut() {
                        // Also inside stored JSON, as a saved replay holds it.
                        if let Some(held) = value.as_str()
                            && held.contains(epoch)
                        {
                            *value = Value::from(held.replace(epoch, "<epoch>"));
                        }
                    }
                }
                to_text(&row)
            })
            .collect();
        texts.sort();
        out.insert(
            name,
            serde_json::json!({
                "rows": count,
                "digest": digest(texts.iter().map(String::as_str)),
            }),
        );
    }
    Value::Object(out)
}
