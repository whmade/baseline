//! Reporter: turns drift items into actions and renders their text.

use std::fmt;

use crate::drift::Drift;
use crate::repo_file::RepoStatus;

pub const BUNDLE_PR_TITLE: &str = "Adopt the baseline";

pub enum Action {
    /// The single PR a new repo gets, with every drifted file.
    OpenBundlePr { title: String, drifts: Vec<Drift> },
    /// The PR an adopted repo gets for one drifted file.
    OpenPr { drift: Drift },
}

/// The actions that report the `drifts` of a repo.
pub fn plan(status: RepoStatus, drifts: Vec<Drift>) -> Vec<Action> {
    match status {
        RepoStatus::New if drifts.is_empty() => Vec::new(),
        RepoStatus::New => vec![Action::OpenBundlePr {
            title: BUNDLE_PR_TITLE.to_string(),
            drifts,
        }],
        RepoStatus::Adopted => drifts
            .into_iter()
            .map(|drift| Action::OpenPr { drift })
            .collect(),
    }
}

impl Action {
    /// How many drift items this action reports.
    pub fn drift_count(&self) -> usize {
        match self {
            Action::OpenBundlePr { drifts, .. } => drifts.len(),
            Action::OpenPr { .. } => 1,
        }
    }
}

impl fmt::Display for Action {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Action::OpenBundlePr { title, drifts } => {
                writeln!(f, "open bundle PR \"{title}\" with {} files:", drifts.len())?;
                for drift in drifts {
                    writeln!(f, "- {drift}")?;
                }
                Ok(())
            }
            Action::OpenPr { drift } => write!(f, "open PR for {drift}"),
        }
    }
}
