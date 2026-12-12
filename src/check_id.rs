//! Check ids: the stable identifier of one file or setting.

use std::fmt;

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct CheckId(String);

impl CheckId {
    pub fn file(path: &str) -> Self {
        Self(format!("file:{path}"))
    }
}

impl fmt::Display for CheckId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}
