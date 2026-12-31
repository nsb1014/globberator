//! JSON output in the same shape as the JS tools: integral floats print as
//! integers (JS has one number type), with compact lines and one-space indentation.
use serde_json::{Number, Value};

pub fn normalize(v: Value) -> Value {
    match v {
        Value::Number(n) => {
            if let Some(f) = n.as_f64() {
                if n.is_f64() && f.fract() == 0.0 && f.abs() < 9.0e15 { return Value::Number(Number::from(f as i64)); }
                if f == 0.0 { return Value::Number(Number::from(0)); }
            }
            Value::Number(n)
        }
        Value::Array(a) => Value::Array(a.into_iter().map(normalize).collect()),
        Value::Object(o) => Value::Object(o.into_iter().map(|(k, v)| (k, normalize(v))).collect()),
        other => other,
    }
}

const WIDTH: usize = 110;

// Only try as much of a single line as would fit. A long array can fail this
// attempt after a few elements rather than serializing its entire subtree.
fn fit(out: &mut String, room: &mut usize, text: &str) -> bool {
    let width = text.chars().count();
    if width > *room { return false; }
    *room -= width;
    out.push_str(text);
    true
}

fn flat(v: &Value, out: &mut String, room: &mut usize) -> bool {
    match v {
        Value::Array(a) => {
            if !fit(out, room, "[") { return false; }
            for (i, v) in a.iter().enumerate() {
                if i > 0 && !fit(out, room, ", ") { return false; }
                if !flat(v, out, room) { return false; }
            }
            fit(out, room, "]")
        }
        Value::Object(o) => {
            if !fit(out, room, "{") { return false; }
            for (i, (k, v)) in o.iter().enumerate() {
                if i > 0 && !fit(out, room, ", ") { return false; }
                if !fit(out, room, &serde_json::to_string(k).unwrap()) || !fit(out, room, ": ") || !flat(v, out, room) { return false; }
            }
            fit(out, room, "}")
        }
        _ => fit(out, room, &serde_json::to_string(v).unwrap()),
    }
}

// A long string or key cannot be wrapped without changing its JSON value.
// Count the key, indentation and any following comma in the line's budget.
fn lines(v: &Value, out: &mut String, indent: usize, column: usize, comma: bool) {
    if v.is_array() || v.is_object() {
        let mut one = String::new();
        let mut room = WIDTH.saturating_sub(column + usize::from(comma));
        if flat(v, &mut one, &mut room) { out.push_str(&one); return; }
    }
    match v {
        Value::Array(a) if !a.is_empty() => {
            out.push_str("[\n");
            for (i, item) in a.iter().enumerate() {
                let comma = i + 1 < a.len();
                out.extend(std::iter::repeat(' ').take(indent + 1));
                lines(item, out, indent + 1, indent + 1, comma);
                if comma { out.push(','); }
                out.push('\n');
            }
            out.extend(std::iter::repeat(' ').take(indent));
            out.push(']');
        }
        Value::Object(o) if !o.is_empty() => {
            out.push_str("{\n");
            for (i, (k, item)) in o.iter().enumerate() {
                let comma = i + 1 < o.len();
                let key = serde_json::to_string(k).unwrap();
                out.extend(std::iter::repeat(' ').take(indent + 1));
                out.push_str(&key);
                out.push_str(": ");
                lines(item, out, indent + 1, indent + 1 + key.chars().count() + 2, comma);
                if comma { out.push(','); }
                out.push('\n');
            }
            out.extend(std::iter::repeat(' ').take(indent));
            out.push('}');
        }
        _ => out.push_str(&serde_json::to_string(v).unwrap()),
    }
}

pub fn pretty(v: &Value) -> String {
    let mut out = String::new();
    lines(&normalize(v.clone()), &mut out, 0, 0, false);
    out
}

/// JS `Number(x.toPrecision(10))`.
pub fn to_precision(x: f64, digits: usize) -> f64 {
    if x == 0.0 || !x.is_finite() { return x; }
    format!("{:.*e}", digits - 1, x).parse().unwrap()
}


#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn nested_containers_fit_with_indent_key_and_comma() {
        let v = json!({"z": [1.0, [2, 3], {"b": true}], "a": {}});
        assert_eq!(pretty(&v), r#"{"z": [1, [2, 3], {"b": true}], "a": {}}"#);
        let v = json!({"wide": ["x".repeat(95)], "small": [1, 2, 3], "tail": null});
        let text = pretty(&v);
        assert!(text.lines().all(|line| line.chars().count() <= WIDTH), "{text}");
        assert!(text.contains("\n \"small\": [1, 2, 3],\n"));
        let v = json!({"k": ["x".repeat(101)], "a": 1});
        let text = pretty(&v);
        // The array only fits on its own; the preceding key and trailing
        // comma force it onto multiple lines.
        assert!(text.contains("\n \"k\": [\n"));
        assert!(text.lines().all(|line| line.chars().count() <= WIDTH), "{text}");
    }

    #[test]
    fn same_json_values_order_escaping_and_no_trailing_newline() {
        let v = json!({"z\\\"\n": "é\t\\\"\n", "a": [0.0, -0.0, 6.0, -7.0, 1.25, 1.0e16, null, false, [], {}],
            "long": "quoted \"line\"\\\n".repeat(30)});
        let old = serde_json::to_string_pretty(&normalize(v.clone())).unwrap();
        let text = pretty(&v);
        assert_eq!(serde_json::from_str::<Value>(&text).unwrap(), serde_json::from_str::<Value>(&old).unwrap());
        assert_eq!(text.lines().next(), Some("{"));
        assert!(text.contains(r#""a": [0, 0, 6, -7, 1.25,"#));
        assert!(text.find(r#"z\\\"\n"#).unwrap() < text.find(r#""a":"#).unwrap());
        assert!(!text.ends_with('\n'));
    }

    #[test]
    fn compact_output_reduces_coordinate_heavy_reports() {
        let rows: Vec<_> = (0..200).map(|i| json!({"id": i, "position": [0.1, 0.2, 0.3], "normal": [0, 1, 0]})).collect();
        let v = json!({"rows": rows});
        let old = serde_json::to_string_pretty(&normalize(v.clone())).unwrap();
        let text = pretty(&v);
        assert!(text.len() * 2 < old.len(), "{} vs {}", text.len(), old.len());
        assert_eq!(serde_json::from_str::<Value>(&text).unwrap(), serde_json::from_str::<Value>(&old).unwrap());
    }
}
