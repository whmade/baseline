//! Check ids: the stable identifier of one file or setting, or of the update
//! to a release.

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

    /// The check id of the repo's branch ruleset `name` besides the standard one.
    pub fn extra_ruleset(name: &str) -> Self {
        Self(format!("ruleset:extra:{name}"))
    }

    /// The check id of the update to the baseline release `tag`.
    pub fn release(tag: &str) -> Self {
        Self(format!("release:{tag}"))
    }

    /// A check id read back from text the check wrote, such as a report
    /// marker. Not validated.
    pub fn from_text(text: &str) -> Self {
        Self(text.to_string())
    }

    /// Whether the id names a branch ruleset besides the standard one.
    pub fn is_extra_ruleset(&self) -> bool {
        self.0.starts_with("ruleset:extra:")
    }

    /// Whether the id names an update to a release.
    pub fn is_release(&self) -> bool {
        self.0.starts_with("release:")
    }

    /// Whether the id names a file.
    pub fn is_file(&self) -> bool {
        self.path().is_some()
    }

    /// The path of the file the id names, if it names one.
    pub fn path(&self) -> Option<&str> {
        self.0.strip_prefix("file:")
    }
}

impl fmt::Display for CheckId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}
