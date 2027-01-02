use serde::Serialize;
use serde_json::{json, Value};
use std::fmt::{Display, Formatter};

/// A machine-readable finding with a JSON Pointer into the source recipe.
#[derive(Clone, Debug, Serialize)]
pub struct Diagnostic {
    pub code: &'static str,
    pub severity: &'static str,
    pub id: String,
    pub path: String,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub received: Option<Value>,
    pub allowed: Value,
}

impl Diagnostic {
    pub fn error(
        code: &'static str,
        id: impl Into<String>,
        path: impl Into<String>,
        message: impl Into<String>,
        received: Option<Value>,
        allowed: Value,
    ) -> Self {
        Self {
            code,
            severity: "error",
            id: id.into(),
            path: path.into(),
            message: message.into(),
            received,
            allowed,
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
        received: Option<Value>,
        allowed: Value,
    ) -> Self {
        Self { severity: "warning", ..Self::error(code, id, path, message, received, allowed) }
    }
}

impl Display for Diagnostic {
    fn fmt(&self, out: &mut Formatter<'_>) -> std::fmt::Result {
        write!(
            out,
            "{} {}: {}",
            self.code, self.path, self.message
        )
    }
}

impl std::error::Error for Diagnostic {}

pub fn pointer(token: &str) -> String {
    token.replace('~', "~0").replace('/', "~1")
}

/// Deliberately removed automatic gait input, not an unknown option.
pub fn removed_support_schedule(name: &str, received: Option<Value>) -> Diagnostic {
    Diagnostic::error("motion.removedSupportSchedule", name, format!("/motion/clips/{}/supportSchedule", pointer(name)),
        format!("motion.clips.{name}.supportSchedule was removed; automatic gait generation is not supported"),
        received, json!({"not":{}}))
}
pub fn removed_gait_control(id: &str, path: &str, dotted: &str, received: Option<Value>) -> Diagnostic {
    Diagnostic::error("motion.removedGaitControl", id, path, format!("{dotted} was removed with automatic gait generation"),
        received, json!({"not":{}}))
}
