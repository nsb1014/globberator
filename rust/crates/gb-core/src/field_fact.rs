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

/// Derive the parser's existing ordered key array from its facts.
pub const fn keys<const N: usize>(fields: &[FieldFact; N]) -> [&'static str; N] {
    let mut out = [""; N];
    let mut i = 0;
    while i < N {
        out[i] = fields[i].key;
        i += 1;
    }
    out
}

/// Exact children of a schema path. An empty parent is the recipe root, not
/// a synthetic prefix. Dynamic recipe names and array indices are omitted;
/// actual variant selectors and literal channel keys remain visible.
#[derive(Clone, Copy, Debug)]
pub struct FieldGroup {
    pub parent: &'static str,
    pub fields: &'static [FieldFact],
    pub rows: u8,
    pub optional_rows: bool,
    pub named: bool,
    pub variants: bool,
}

impl FieldGroup {
    pub const fn new(parent: &'static str, fields: &'static [FieldFact]) -> Self {
        Self { parent, fields, rows: 0, optional_rows: false, named: false, variants: false }
    }

    /// The value is an array of objects; its row index is omitted in the schema.
    pub const fn rows(mut self) -> Self { self.rows = 1; self }
    /// Either an object or an array of objects (e.g. connect).
    pub const fn optional_rows(mut self) -> Self { self.rows = 1; self.optional_rows = true; self }
    /// Exact number of nested array indices before the object row.
    pub const fn row_depth(mut self, depth: u8) -> Self { self.rows = depth; self }
    /// The value is a dynamic map; its author-chosen name is omitted.
    pub const fn named(mut self) -> Self { self.named = true; self }
    /// This contribution contains actual discriminator choices, not fields
    /// of the value. Their separate groups contain any variant-specific keys.
    pub const fn variants(mut self) -> Self { self.variants = true; self }
}

/// Another actual field whose child schema is the same as a registered
/// canonical group. The source field retains its own fact; descendants use
/// the target facts, including further aliases (e.g. recursive masks).
#[derive(Clone, Copy, Debug)]
pub struct FieldAlias {
    pub path: &'static str,
    pub target: &'static str,
    pub rows: u8,
    pub optional_rows: bool,
    pub named: bool,
}

impl FieldAlias {
    pub const fn new(path: &'static str, target: &'static str) -> Self {
        Self { path, target, rows: 0, optional_rows: false, named: false }
    }
    pub const fn rows(mut self) -> Self { self.rows = 1; self }
    /// Either an object or an array of objects (e.g. connect).
    pub const fn optional_rows(mut self) -> Self { self.rows = 1; self.optional_rows = true; self }
    /// Exact number of nested array indices before the object row.
    pub const fn row_depth(mut self, depth: u8) -> Self { self.rows = depth; self }
    pub const fn named(mut self) -> Self { self.named = true; self }
}
