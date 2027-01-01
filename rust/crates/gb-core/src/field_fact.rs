//! Small technical facts owned by the parsers that accept these keys.

/// One accepted key, channel or discriminator value. Examples are optional
/// JSON values, not whole recipes or workflow directions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FieldFact {
    pub key: &'static str,
    pub fact: &'static str,
    pub example: Option<&'static str>,
}

impl FieldFact {
    pub const fn new(key: &'static str, fact: &'static str) -> Self {
        Self { key, fact, example: None }
    }
    pub const fn with_example(key: &'static str, fact: &'static str, example: &'static str) -> Self {
        Self { key, fact, example: Some(example) }
    }
}

/// Exact children of a schema path. Dynamic recipe names and array indices
/// are omitted; variant selectors and literal channel keys remain visible.
#[derive(Clone, Copy, Debug)]
pub struct FieldGroup {
    pub parent: &'static str,
    pub fields: &'static [FieldFact],
}

impl FieldGroup {
    pub const fn new(parent: &'static str, fields: &'static [FieldFact]) -> Self {
        Self { parent, fields }
    }
}
