use serde::Serialize;
use std::fmt::{Display, Formatter};

/// A machine-readable finding with a JSON Pointer into the source recipe.
#[derive(Clone, Debug, Serialize)]
pub struct Diagnostic {
    pub code: &'static str,
    pub severity: &'static str,
    pub id: String,
    pub path: String,
    pub message: String,
    pub fix: String,
}

impl Diagnostic {
    pub fn error(
        code: &'static str,
        id: impl Into<String>,
        path: impl Into<String>,
        message: impl Into<String>,
        fix: impl Into<String>,
    ) -> Self {
        Self {
            code,
            severity: "error",
            id: id.into(),
            path: path.into(),
            message: message.into(),
            fix: fix.into(),
        }
    }
}

impl Diagnostic {
    /// A finding that is reported but never fails the command.
    pub fn warning(
        code: &'static str,
        id: impl Into<String>,
        path: impl Into<String>,
        message: impl Into<String>,
        fix: impl Into<String>,
    ) -> Self {
        Self { severity: "warning", ..Self::error(code, id, path, message, fix) }
    }
}

impl Display for Diagnostic {
    fn fmt(&self, out: &mut Formatter<'_>) -> std::fmt::Result {
        write!(
            out,
            "{} {}: {}. {}",
            self.code, self.path, self.message, self.fix
        )
    }
}

impl std::error::Error for Diagnostic {}

pub fn pointer(token: &str) -> String {
    token.replace('~', "~0").replace('/', "~1")
}
