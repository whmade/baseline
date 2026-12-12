//! Reporter: turns drift items into actions and renders their text.

use std::fmt;

use crate::drift::Drift;
use crate::repo_file::RepoStatus;

const BUNDLE_PR_TITLE: &str = "Adopt the baseline";

pub enum Action {
    /// The single PR a new repo gets, with every drifted file.
    OpenBundlePr { drifts: Vec<Drift> },
    /// The PR an adopted repo gets for one drifted file.
    OpenPr { drift: Drift },
}

/// The actions that report the `drifts` of a repo.
pub fn plan(status: RepoStatus, drifts: Vec<Drift>) -> Vec<Action> {
    match status {
        RepoStatus::New if drifts.is_empty() => Vec::new(),
        RepoStatus::New => vec![Action::OpenBundlePr { drifts }],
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
            Action::OpenBundlePr { drifts } => {
                let count = drifts.len();
                let files = if count == 1 { "file" } else { "files" };
                write!(
                    f,
                    "open bundle PR \"{BUNDLE_PR_TITLE}\" with {count} {files}:"
                )?;
                for drift in drifts {
                    write!(f, "\n- {drift}")?;
                }
                Ok(())
            }
            Action::OpenPr { drift } => write!(f, "open PR for {drift}"),
        }
    }
}
