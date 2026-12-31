//! Checked numeric reads for authored recipe fields. The loose `json` helpers
//! still serve generated values and reports. A present wrong type is not a default.
use crate::diagnostic::{pointer, Diagnostic};
use serde_json::Value;

#[derive(Clone, Copy)]
pub enum Kind {
    Other,
    Number,
    /// An array of numbers (the existing reader owns any length/range rule).
    List,
    /// At least this many numeric members, as consumed by the generator.
    Tuple(usize),
    /// A whole null direction deliberately reinstates the automatic frame.
    AutomaticTuple(usize),
    Rows(usize),
    NumberOrList,
    NumberOrRows(usize),
    /// A station bind: names first, an optional numeric fraction third.
    Bind,
    /// The drop ear's numeric clearance, or the documented `false` to disable it.
    Clearance,
}

#[derive(Clone, Copy)]
pub struct Field { pub name: &'static str, pub kind: Kind }
impl Field {
    pub const fn new(name: &'static str, kind: Kind) -> Self { Self { name, kind } }
}

/// Existing unknown-field tables and the numeric validator share field names.
pub const fn names<const N: usize>(fields: &[Field; N]) -> [&'static str; N] {
    let mut out = [""; N];
    let mut i = 0;
    while i < N { out[i] = fields[i].name; i += 1; }
    out
}
fn finite(v: &Value) -> Option<f64> { v.as_f64().filter(|n| n.is_finite()) }
fn invalid(id: &str, path: &str, v: &Value, expected: &str) -> Diagnostic {
    Diagnostic::error("recipe.invalidField", id, path, format!("expected {expected}, got {v}"),
        format!("Set {path} to {expected}; leave an optional field out to use its default"))
}
/// A finite JSON number. A caller can distinguish an absent field with `get`.
pub fn number(v: &Value, id: &str, path: &str) -> Result<f64, Diagnostic> {
    finite(v).ok_or_else(|| invalid(id, path, v, "a finite number without quotes"))
}
/// Only construct a precise JSON Pointer on failure; no allocation per valid member.
struct Wrong<'a> { at: Vec<usize>, v: &'a Value, expected: &'static str }
impl<'a> Wrong<'a> {
    fn new(v: &'a Value, expected: &'static str) -> Self { Self { at: vec![], v, expected } }
    fn within(mut self, i: usize) -> Self { self.at.insert(0, i); self }
}
fn scalar(v: &Value) -> Option<Wrong<'_>> { finite(v).is_none().then(|| Wrong::new(v, "a finite number without quotes")) }
fn list(v: &Value, min: usize) -> Option<Wrong<'_>> {
    let Some(a) = v.as_array().filter(|a| a.len() >= min) else { return Some(Wrong::new(v, "an array of finite numbers with the required members")); };
    a.iter().enumerate().find_map(|(i, v)| scalar(v).map(|w| w.within(i)))
}
fn rows(v: &Value, min: usize) -> Option<Wrong<'_>> {
    let Some(a) = v.as_array() else { return Some(Wrong::new(v, "an array of numeric rows")); };
    a.iter().enumerate().find_map(|(i, v)| list(v, min).map(|w| w.within(i)))
}
fn wrong(v: &Value, kind: Kind) -> Option<Wrong<'_>> {
    match kind {
        Kind::Other => None,
        Kind::Number => scalar(v),
        Kind::List => list(v, 0),
        Kind::Tuple(n) => list(v, n),
        Kind::AutomaticTuple(n) => if v.is_null() { None } else { list(v, n) },
        Kind::Rows(n) => rows(v, n),
        Kind::NumberOrList => if v.is_array() { list(v, 0) } else { scalar(v) },
        Kind::NumberOrRows(n) => if v.is_array() { rows(v, n) } else { scalar(v) },
        Kind::Bind => match v.as_array() {
            None => Some(Wrong::new(v, "a station bind [name, name, fraction]")),
            Some(a) => a.get(2).and_then(scalar).map(|w| w.within(2)),
        },
        Kind::Clearance => if v == false || finite(v).is_some() { None } else { Some(Wrong::new(v, "a finite number without quotes, or false")) },
    }
}
fn diagnostic(w: Wrong<'_>, id: &str, mut path: String) -> Diagnostic {
    for i in w.at { path.push('/'); path.push_str(&i.to_string()); }
    invalid(id, &path, w.v, w.expected)
}
pub fn check(v: &Value, id: &str, path: &str, kind: Kind) -> Result<(), Diagnostic> {
    match wrong(v, kind) { None => Ok(()), Some(w) => Err(diagnostic(w, id, path.into())) }
}
pub fn field(v: &Value, id: &str, path: &str, key: &str, kind: Kind) -> Result<(), Diagnostic> {
    match v.get(key).and_then(|v| wrong(v, kind)) {
        None => Ok(()),
        Some(w) => Err(diagnostic(w, id, format!("{path}/{}", pointer(key)))),
    }
}
pub fn fields(v: &Value, id: &str, path: &str, fields: &[Field]) -> Result<(), Diagnostic> {
    for f in fields { if !matches!(f.kind, Kind::Other) { field(v, id, path, f.name, f.kind)?; } }
    Ok(())
}
/// Numeric field groups without an existing key table; other readers keep domain/range checks.
pub fn numbers(v: &Value, id: &str, path: &str, keys: &[&str]) -> Result<(), Diagnostic> {
    for key in keys { field(v, id, path, key, Kind::Number)?; }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn precise_member_paths_and_missing_defaults() {
        let v=json!({"odd~/field":[[1.,2.],[3.,"4"]],"number":null});
        let d=field(&v,"probe","/part","odd~/field",Kind::Rows(2)).unwrap_err();
        assert_eq!(d.path,"/part/odd~0~1field/1/1");
        assert!(field(&v,"probe","/part","missing",Kind::Number).is_ok());
        assert!(field(&v,"probe","/part","number",Kind::Number).is_err());
        for good in [json!(0),json!(-1.25),json!(0.1)] { assert!(number(&good,"probe","/n").is_ok()); }
        for bad in [json!("0"),Value::Null,json!(true),json!([0])] { assert!(number(&bad,"probe","/n").is_err()); }
    }
    #[test]
    fn deliberate_unions() {
        for good in [json!(0.2),json!([0.2]),json!([0.2,0.3])] { check(&good,"probe","/r",Kind::NumberOrList).unwrap(); }
        check(&json!(false),"probe","/clearance",Kind::Clearance).unwrap();
        check(&Value::Null,"probe","/direction",Kind::AutomaticTuple(3)).unwrap();
        assert_eq!(check(&json!([0,null,1]),"probe","/direction",Kind::AutomaticTuple(3)).unwrap_err().path,"/direction/1");
        check(&json!(["a","b"]),"probe","/bind",Kind::Bind).unwrap();
        assert_eq!(check(&json!(["a","b","0.5"]),"probe","/bind",Kind::Bind).unwrap_err().path,"/bind/2");
    }
}
