//! The PR that moves a repo to the latest release: it raises the release in
//! the baseline file.

use std::collections::BTreeMap;
use std::fmt;

use crate::check_id::CheckId;
use crate::github::{Commit, NewPullRequest};
use crate::marker::{Marker, Scope};
use crate::release;
use crate::repo_file;

pub struct UpdatePr {
    from: String,
    to: String,
    /// The baseline file naming `to`.
    baseline_file: String,
}

/// Whether a repo following the release `from` is to be offered `latest`.
pub fn is_outdated(from: &str, latest: &str) -> bool {
    release::version(latest) > release::version(from)
}

impl UpdatePr {
    /// The update of a repo from one release to another, given its baseline
    /// file. `None` if that doesn't spell out the release it names.
    pub fn new(from: &str, to: &str, baseline_file: &str) -> Option<Self> {
        Some(Self {
            from: from.to_string(),
            to: to.to_string(),
            baseline_file: repo_file::with_release(baseline_file, from, to)?,
        })
    }

    pub fn check_id(&self) -> CheckId {
        CheckId::release(&self.to)
    }

    /// The branch to open the PR from, unless an earlier report took it.
    pub fn branch(&self) -> String {
        format!("baseline/{}", self.to.replace('.', "-"))
    }

    pub fn commit(&self) -> Commit {
        Commit {
            message: self.title(),
            files: BTreeMap::from([(repo_file::PATH.to_string(), self.baseline_file.clone())]),
        }
    }

    /// The PR to open from `head`, a branch holding `commit()`.
    pub fn pull_request(&self, head: String) -> NewPullRequest {
        NewPullRequest {
            head,
            title: self.title(),
            body: self.body(),
        }
    }

    /// Also the subject of the squash commit, so imperative.
    fn title(&self) -> String {
        format!("Update baseline to {}", self.to)
    }

    fn body(&self) -> String {
        let Self { from, to, .. } = self;
        let marker = Marker {
            scope: Scope::Item,
            check_ids: vec![self.check_id()],
        };
        format!(
            "This repo follows the baseline release {from}, and {to} is out: \
             [release notes](https://github.com/whmade/baseline/releases/tag/{to}).\n\
             \n\
             - Check id: `{id}`\n\
             - Expected: `release: {to}` in `{file}`\n\
             - Actual: {from}\n\
             \n\
             Once this is merged, the check compares the repo with {to} and \
             reports whatever else that release changes.\n\
             \n\
             ## Comply\n\
             \n\
             Merge this PR.\n\
             \n\
             ## Diverge\n\
             \n\
             To stay on {from}, leave this PR open. The check offers no other \
             update until the next release.\n\
             \n\
             {marker}",
            id = self.check_id(),
            file = repo_file::PATH,
        )
    }
}

/// The text after "Would open " or "Opened #<n>: ".
impl fmt::Display for UpdatePr {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "PR to update baseline from {} to {}", self.from, self.to)
    }
}
