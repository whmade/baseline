//! Refreshing the check's open PRs: one that holds only the check's own
//! commits follows the baseline as the rendered files change.

use std::collections::BTreeMap;
use std::fmt;

use super::{file_deletion, file_write};
use crate::drift::{self, Drift};
use crate::github::{BranchUpdate, Commit, PullRequest};

/// The message of a commit that refreshes a PR.
const MESSAGE: &str = "Refresh to the current baseline";

/// An open PR, as far as refreshing it goes.
pub struct OpenPr<'a> {
    pub pull_request: &'a PullRequest,
    /// Whether it is a new repo's bundle PR.
    pub bundle: bool,
    /// Its head commit, if every commit on it is the check's own; `None`
    /// once anyone else committed to it, and for a PR not reporting drift.
    pub untouched_head: Option<String>,
    /// The files at its head that the fix of its drift writes or deletes,
    /// by path, where they exist.
    pub files: BTreeMap<String, String>,
}

/// One commit to an untouched PR whose files no longer fix its drift the
/// way the baseline now renders it.
pub struct Refresh<'a> {
    pub number: u64,
    /// The PR's title, if it is the bundle PR.
    bundle_title: Option<String>,
    /// The drift whose fix the refresh updates.
    drifts: Vec<&'a Drift>,
    pub update: BranchUpdate,
}

/// The paths whose content at a PR's head tells whether it still fixes
/// `drifts` as the baseline renders them.
pub fn paths(drifts: &[Drift]) -> Vec<String> {
    let path = |drift| file_write(drift).map(|(path, _)| path);
    file_drifts(drifts)
        .filter_map(|drift| path(drift).or(file_deletion(drift)))
        .collect()
}

/// The refreshes of the untouched PRs among `prs`, given the drift each
/// open report covers, by number (`reported`). A PR that another open PR
/// is stacked on stays as it is, since refreshing it alone would leave the
/// PR above behind. So does a bundle PR that drift waits for (`waiting`):
/// refreshed without it, its CI could call a workflow it lacks.
pub fn refreshes<'a>(
    reported: &'a BTreeMap<u64, Vec<Drift>>,
    waiting: &BTreeMap<u64, Vec<Drift>>,
    prs: &[OpenPr],
) -> Vec<Refresh<'a>> {
    prs.iter()
        .filter_map(|pr| {
            let head = pr.untouched_head.clone()?;
            let drifts = file_drifts(reported.get(&pr.pull_request.number)?);
            let drifts: Vec<&Drift> = drifts.filter(|drift| outdated(drift, &pr.files)).collect();
            let stacked_on_it = |above: &OpenPr| above.pull_request.base == pr.pull_request.head;
            let number = pr.pull_request.number;
            if drifts.is_empty() || prs.iter().any(stacked_on_it) || waiting.contains_key(&number) {
                return None;
            }
            let files = drifts.iter().filter_map(|drift| file_write(drift));
            let deleted = drifts.iter().filter_map(|drift| file_deletion(drift));
            let update = BranchUpdate {
                branch: pr.pull_request.head.clone(),
                head,
                merged: None,
                commit: Commit {
                    message: MESSAGE.to_string(),
                    files: files.collect(),
                },
                deleted: deleted.collect(),
            };
            Some(Refresh {
                number,
                bundle_title: pr.bundle.then(|| pr.pull_request.title.clone()),
                drifts,
                update,
            })
        })
        .collect()
}

/// The file drift among `drifts`. A PR reports nothing else, but the
/// marker of one opened by hand could name a setting.
fn file_drifts(drifts: &[Drift]) -> impl Iterator<Item = &Drift> {
    drifts.iter().filter(|drift| !drift.is_setting())
}

/// Whether `files`, a PR's at its head, no longer fix `drift` the way the
/// baseline renders it now.
fn outdated(drift: &Drift, files: &BTreeMap<String, String>) -> bool {
    match (file_write(drift), file_deletion(drift)) {
        (Some((path, expected)), _) => !files
            .get(&path)
            .is_some_and(|content| drift::same_text(content, &expected)),
        (None, Some(path)) => files.contains_key(&path),
        (None, None) => false,
    }
}

/// The text after "Would refresh #<n>: " or "Refreshed #<n>: ".
impl fmt::Display for Refresh<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Some(title) = &self.bundle_title else {
            let drifts: Vec<String> = self.drifts.iter().map(ToString::to_string).collect();
            return write!(f, "PR for {}", drifts.join(" and "));
        };
        let count = self.drifts.len();
        let files = if count == 1 { "file" } else { "files" };
        write!(f, "bundle PR \"{title}\", updating {count} {files}:")?;
        for drift in &self.drifts {
            write!(f, "\n- {drift}")?;
        }
        Ok(())
    }
}
