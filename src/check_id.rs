//! Check ids: the stable identifier of one file or setting.

use std::fmt;

use serde::Deserialize;

use crate::github::Setting;

#[derive(Clone, PartialEq, Deserialize)]
pub struct CheckId(String);

impl CheckId {
    pub fn file(path: &str) -> Self {
        Self(format!("file:{path}"))
    }

    pub fn setting(setting: Setting) -> Self {
        Self(format!("setting:{}", setting.name()))
    }

    /// The check id of the ruleset item `item`, such as `deletion`.
    pub fn ruleset(item: &str) -> Self {
        Self(format!("ruleset:{item}"))
    }

    /// A check id read back from text the check wrote, such as a report
    /// marker. Not validated.
    pub fn from_text(text: &str) -> Self {
        Self(text.to_string())
    }

    /// Whether the id names a file.
    pub fn is_file(&self) -> bool {
        self.0.starts_with("file:")
    }
}

impl fmt::Display for CheckId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}
