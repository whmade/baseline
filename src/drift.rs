//! Drift engine: compares the rendered baseline with a repo's actual state.

use std::collections::BTreeMap;
use std::fmt;

use crate::check_id::CheckId;
use crate::definition::{ExpectedFile, FileKind};

/// What a repo actually has.
#[derive(Default)]
pub struct RepoState {
    /// Files on the default branch, by path.
    pub files: BTreeMap<String, String>,
}

/// A difference between a repo and the baseline.
pub enum Drift {
    /// A synced or starter file doesn't exist; `expected` is its rendered
    /// content.
    MissingFile { path: String, expected: String },
    /// A synced file's content differs from `expected`, the rendered one.
    ChangedFile { path: String, expected: String },
}

impl Drift {
    pub fn check_id(&self) -> CheckId {
        match self {
            Drift::MissingFile { path, .. } | Drift::ChangedFile { path, .. } => {
                CheckId::file(path)
            }
        }
    }
}

impl fmt::Display for Drift {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let what = match self {
            Drift::MissingFile { .. } => "missing",
            Drift::ChangedFile { .. } => "differs",
        };
        write!(f, "{} ({what})", self.check_id())
    }
}

pub fn detect(expected: &[ExpectedFile], actual: &RepoState) -> Vec<Drift> {
    expected
        .iter()
        .filter_map(|file| {
            let path = file.path.clone();
            let expected = file.content.clone();
            match actual.files.get(&file.path) {
                None => Some(Drift::MissingFile { path, expected }),
                Some(content)
                    if file.kind == FileKind::Synced && !same_text(content, &file.content) =>
                {
                    Some(Drift::ChangedFile { path, expected })
                }
                Some(_) => None,
            }
        })
        .collect()
}

/// Treats CRLF and LF line endings as equal.
fn same_text(actual: &str, expected: &str) -> bool {
    actual.replace("\r\n", "\n") == expected.replace("\r\n", "\n")
}
