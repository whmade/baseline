//! Reporter: turns drift items into actions and renders their text.

use std::fmt;

use crate::drift::Drift;
use crate::github::{Commit, NewPullRequest};
use crate::repo_file::{self, RepoStatus};

const BUNDLE_PR_TITLE: &str = "Adopt the baseline";

/// The branch a bundle PR comes from.
pub const BUNDLE_BRANCH: &str = "baseline/adopt";

pub enum Action {
    /// The single PR a new repo gets, with every drifted file.
    OpenBundlePr(BundlePr),
    /// The PR an adopted repo gets for one drifted file.
    OpenPr { drift: Drift },
}

pub struct BundlePr {
    drifts: Vec<Drift>,
}

/// The actions that report the `drifts` of a repo.
pub fn plan(status: RepoStatus, drifts: Vec<Drift>) -> Vec<Action> {
    match status {
        RepoStatus::New if drifts.is_empty() => Vec::new(),
        RepoStatus::New => vec![Action::OpenBundlePr(BundlePr { drifts })],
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
            Action::OpenBundlePr(bundle) => bundle.drifts.len(),
            Action::OpenPr { .. } => 1,
        }
    }
}

impl BundlePr {
    /// The commit that brings every drifted file in line.
    pub fn commit(&self) -> Commit {
        Commit {
            message: BUNDLE_PR_TITLE.to_string(),
            files: self.drifts.iter().map(file_fix).collect(),
        }
    }

    /// The PR to open from `head`, a branch holding `commit()`.
    pub fn pull_request(&self, head: String) -> NewPullRequest {
        NewPullRequest {
            head,
            title: BUNDLE_PR_TITLE.to_string(),
            body: self.body(),
        }
    }

    fn body(&self) -> String {
        let files: String = self
            .drifts
            .iter()
            .map(|drift| format!("- {drift}\n"))
            .collect();
        format!(
            "This PR adopts the org baseline: it adds the files this repo lacks, \
             updates the synced files that differ, and adds `{baseline_file}`, \
             which records the repo's layers and exceptions.\n\
             \n\
             Files by check id:\n\
             \n\
             {files}",
            baseline_file = repo_file::PATH,
        )
    }
}

/// The path and content to write to resolve a file drift.
fn file_fix(drift: &Drift) -> (String, String) {
    match drift {
        Drift::MissingFile { path, expected } | Drift::ChangedFile { path, expected } => {
            (path.clone(), expected.clone())
        }
    }
}

/// The text after "Would open " or "Opened #<n>: ".
impl fmt::Display for Action {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Action::OpenBundlePr(bundle) => {
                let count = bundle.drifts.len();
                let files = if count == 1 { "file" } else { "files" };
                write!(f, "bundle PR \"{BUNDLE_PR_TITLE}\" with {count} {files}:")?;
                for drift in &bundle.drifts {
                    write!(f, "\n- {drift}")?;
                }
                Ok(())
            }
            Action::OpenPr { drift } => write!(f, "PR for {drift}"),
        }
    }
}
