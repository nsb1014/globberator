use serde::Serialize;

#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Side {
    Center,
    Left,
    Right,
}

impl Side {
    pub fn from_suffix(suffix: &str) -> Self {
        match suffix {
            "_L" => Self::Left,
            "_R" => Self::Right,
            _ => Self::Center,
        }
    }

    pub fn suffix(self) -> &'static str {
        match self {
            Self::Center => "",
            Self::Left => "_L",
            Self::Right => "_R",
        }
    }
}

#[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize)]
pub struct InstanceId {
    pub uid: String,
    pub side: Side,
}
