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

/// Deliberately removed automatic gait input, not an unknown option.
pub fn removed_support_schedule(name: &str) -> Diagnostic {
    Diagnostic::error("motion.removedSupportSchedule", name, format!("/motion/clips/{}/supportSchedule", pointer(name)),
        format!("motion.clips.{name}.supportSchedule was removed; automatic gait generation is not supported"),
        "Author timed tracks, hold ops and rootMotion instead; see globberator describe --field motion.clips.rootMotion")
}
pub fn removed_gait_control(id: &str, path: &str, dotted: &str) -> Diagnostic {
    Diagnostic::error("motion.removedGaitControl", id, path, format!("{dotted} was removed with automatic gait generation"),
        "Author timed tracks, hold ops and rootMotion instead; see globberator describe --field motion.clips.rootMotion")
}
