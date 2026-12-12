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
    /// once anyone else committed to it, and for a PR the check didn't open.
    pub untouched_head: Option<String>,
    /// The files at its head that the fix of its drift writes or deletes,
    /// by path, where they exist.
    pub files: BTreeMap<String, String>,
}

/// One commit to an untouched PR whose files no longer fix its drift the
/// way the baseline now renders it, or which is stacked on a PR refreshed.
pub struct Refresh<'a> {
    pub number: u64,
    /// The PR's title, if it is the bundle PR.
    bundle_title: Option<String>,
    /// The refreshed PR this one is stacked on, whose new head the commit
    /// merges (`update.merged`, known once that refresh is written).
    pub below: Option<u64>,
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

/// The refreshes of the PRs among `prs`, given the drift each open report
/// covers, by number (`reported`); in a stack, bottom first, so that each
/// PR above a refreshed one can merge it and still show only its own files.
/// A bundle PR that drift waits for (`waiting`) stays as it is:
/// refreshed without it, its CI could call a workflow it lacks.
pub fn refreshes<'a>(
    reported: &'a BTreeMap<u64, Vec<Drift>>,
    waiting: &BTreeMap<u64, Vec<Drift>>,
    prs: &[OpenPr],
) -> Vec<Refresh<'a>> {
    let mut refreshes = Vec::new();
    let stacked = |pr: &&OpenPr| prs.iter().any(|below| on(pr, below));
    let waits = |pr: &&OpenPr| waiting.contains_key(&pr.pull_request.number);
    for bottom in prs.iter().filter(|pr| !stacked(pr) && !waits(pr)) {
        stack(reported, prs, bottom, None, &mut refreshes);
    }
    refreshes
}

/// Adds the refresh of `pr`, if it needs one, then those of the PRs stacked
/// on it; `below` is the refresh of the PR `pr` is stacked on.
fn stack<'a>(
    reported: &'a BTreeMap<u64, Vec<Drift>>,
    prs: &[OpenPr],
    pr: &OpenPr,
    below: Option<&Refresh>,
    refreshes: &mut Vec<Refresh<'a>>,
) {
    let refresh = refresh(reported, prs, pr, below);
    let mut above = Vec::new();
    for upper in prs.iter().filter(|upper| on(upper, pr)) {
        stack(reported, prs, upper, refresh.as_ref(), &mut above);
    }
    refreshes.extend(refresh);
    refreshes.extend(above);
}

/// The refresh of `pr`, if it needs one: for its outdated files, or to
/// merge `below`, the refresh of the PR below, whose files it writes too.
fn refresh<'a>(
    reported: &'a BTreeMap<u64, Vec<Drift>>,
    prs: &[OpenPr],
    pr: &OpenPr,
    below: Option<&Refresh>,
) -> Option<Refresh<'a>> {
    let head = pr.untouched_head.clone()?;
    let drifts = reported
        .get(&pr.pull_request.number)
        .map_or(&[][..], Vec::as_slice);
    let drifts: Vec<&Drift> = file_drifts(drifts)
        .filter(|d| outdated(d, &pr.files))
        .collect();
    if below.is_none() && (drifts.is_empty() || !untouched(prs, pr)) {
        return None;
    }
    let mut files = below.map_or_else(BTreeMap::new, |below| below.update.commit.files.clone());
    files.extend(drifts.iter().filter_map(|drift| file_write(drift)));
    let mut deleted = below.map_or_else(Vec::new, |below| below.update.deleted.clone());
    deleted.extend(drifts.iter().filter_map(|drift| file_deletion(drift)));
    let update = BranchUpdate {
        branch: pr.pull_request.head.clone(),
        head,
        merged: None,
        commit: Commit {
            message: MESSAGE.to_string(),
            files,
        },
        deleted,
    };
    Some(Refresh {
        number: pr.pull_request.number,
        bundle_title: pr.bundle.then(|| pr.pull_request.title.clone()),
        below: below.map(|below| below.number),
        drifts,
        update,
    })
}

/// Whether `pr` and every PR stacked above it hold only the check's commits.
fn untouched(prs: &[OpenPr], pr: &OpenPr) -> bool {
    let mut above = prs.iter().filter(|upper| on(upper, pr));
    pr.untouched_head.is_some() && above.all(|upper| untouched(prs, upper))
}

/// Whether `upper` is stacked on `pr`: it merges into the branch of `pr`,
/// an untouched PR of the check's (another's head may be a fork's `main`).
fn on(upper: &OpenPr, pr: &OpenPr) -> bool {
    pr.untouched_head.is_some() && upper.pull_request.base == pr.pull_request.head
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
        if let (true, Some(below)) = (self.drifts.is_empty(), self.below) {
            return write!(f, "PR stacked on #{below}");
        }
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
