//! The PR that moves a repo to the latest release: it raises the release in
//! the baseline file together with the pins of the callers.

use std::collections::BTreeMap;
use std::fmt;

use crate::check_id::CheckId;
use crate::definition::{ExpectedFile, FileKind};
use crate::drift;
use crate::github::{Commit, NewPullRequest, PullRequest};
use crate::marker::{Marker, Scope};
use crate::release::{self, split_pin};
use crate::repo_file;

pub struct UpdatePr {
    from: String,
    to: String,
    /// The baseline file and the callers, by path, as they follow `to`.
    files: BTreeMap<String, String>,
}

/// Whether a repo following the release `from` is to be offered `latest`.
pub fn is_outdated(from: &str, latest: &str) -> bool {
    release::version(latest) > release::version(from)
}

/// The check id of the update `pr` makes, `None` if it isn't one of the
/// check's PRs that move a repo to a release.
pub fn update_id(pr: &PullRequest) -> Option<CheckId> {
    let marker = Marker::find(&pr.body)?;
    let [id] = &marker.check_ids[..] else {
        return None;
    };
    id.is_release().then(|| id.clone())
}

impl UpdatePr {
    /// The update of a repo from one release to another, given its baseline
    /// file, its other files by path (`actual`) and what each of the
    /// releases expects (`old` and `new`). `None` if the baseline file
    /// doesn't spell out the release it names.
    pub fn new(
        (from, old): (&str, &[ExpectedFile]),
        (to, new): (&str, &[ExpectedFile]),
        baseline_file: &str,
        actual: &BTreeMap<String, String>,
    ) -> Option<Self> {
        let raised = repo_file::with_release(baseline_file, from, to)?;
        let mut files = BTreeMap::from([(repo_file::PATH.to_string(), raised)]);
        for caller in old.iter().filter(|file| file.kind == FileKind::Caller) {
            let same_path = |file: &&ExpectedFile| file.path == caller.path;
            // One the new release lacks keeps its pin: its workflow may be gone.
            let (Some(content), Some(newer)) =
                (actual.get(&caller.path), new.iter().find(same_path))
            else {
                continue;
            };
            let updated = if drift::same_text(content, &caller.content) {
                newer.content.clone()
            } else {
                with_pins(content, to)
            };
            files.insert(caller.path.clone(), updated);
        }
        let (from, to) = (from.to_string(), to.to_string());
        Some(Self { from, to, files })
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
            files: self.files.clone(),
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
             - Expected: `release: {to}` in `{file}`, and {to} in every caller\n\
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
             To stay on {from} until the next release, close this PR and add \
             this exception with your reason to `{file}`, under its \
             `exceptions:` key if it already has one:\n\
             \n\
             ```yaml\n\
             {snippet}\
             ```\n\
             \n\
             {marker}",
            id = self.check_id(),
            file = repo_file::PATH,
            snippet = repo_file::exceptions_snippet(&[(self.check_id(), None)]),
        )
    }
}

/// `workflow` with every call of a baseline workflow at a release moved to
/// the release `to`.
fn with_pins(workflow: &str, to: &str) -> String {
    let lines = workflow.split('\n').map(|line| match split_pin(line) {
        Some((call, pinned)) => format!("{call}{to}{}", &line[call.len() + pinned.len()..]),
        None => line.to_string(),
    });
    lines.collect::<Vec<_>>().join("\n")
}

/// The text after "Would open " or "Opened #<n>: ".
impl fmt::Display for UpdatePr {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "PR to update baseline from {} to {}", self.from, self.to)
    }
}
