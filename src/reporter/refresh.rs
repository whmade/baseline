//! Refreshing the check's open PRs: one that holds only the check's own
//! commits follows the baseline as the rendered files change.

use std::collections::BTreeMap;
use std::fmt;

use super::{file_deletion, file_write};
use crate::check_id::CheckId;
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
    /// and those among `dropped` and `lacked`, by path, where they exist.
    pub files: BTreeMap<String, String>,
    /// The files it was opened for that the baseline no longer has, retired
    /// ones included unless they are drift, as the default branch has them.
    pub dropped: Changes,
    /// What its branch lacks of the head of the PR it is stacked on, as a run
    /// leaves it that fails between the two; `None` if it has that head.
    pub lacked: Option<Changes>,
}

/// What a commit changes: each file's new content by path, `None` if it
/// deletes the file.
pub type Changes = BTreeMap<String, Option<String>>;

impl OpenPr<'_> {
    /// Whether it is stacked on `pr`: it merges into the branch of `pr`, an
    /// untouched PR of the check's (another's head may be a fork's `main`).
    pub fn is_on(&self, pr: &OpenPr) -> bool {
        pr.untouched_head.is_some() && self.pull_request.base == pr.pull_request.head
    }
}

/// One commit to an untouched PR whose files no longer fix its drift the
/// way the baseline now renders it, which changes a file the baseline
/// dropped, or whose branch lacks the head of the PR it is stacked on, as
/// after a refresh of that one.
pub struct Refresh<'a> {
    pub number: u64,
    /// The PR's title, if it is the bundle PR.
    bundle_title: Option<String>,
    /// The PR this one is stacked on, if the commit merges its head:
    /// `update.merged`, unless that PR is refreshed first and gets a new one.
    pub below: Option<u64>,
    /// The drift whose fix the refresh updates.
    drifts: Vec<&'a Drift>,
    /// The paths of the files it restores to the default branch's, since the
    /// baseline no longer has them.
    dropped: Vec<String>,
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
/// A PR that lacks the head of the one below is refreshed with those above.
/// A bundle PR that drift waits for (`waiting`) stays as it is:
/// refreshed without it, its CI could call a workflow it lacks.
pub fn refreshes<'a>(
    reported: &'a BTreeMap<u64, Vec<Drift>>,
    waiting: &BTreeMap<u64, Vec<Drift>>,
    prs: &[OpenPr],
) -> Vec<Refresh<'a>> {
    let mut refreshes = Vec::new();
    let stacked = |pr: &&OpenPr| prs.iter().any(|below| pr.is_on(below));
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
    for upper in prs.iter().filter(|upper| upper.is_on(pr)) {
        stack(reported, prs, upper, refresh.as_ref(), &mut above);
    }
    refreshes.extend(refresh);
    refreshes.extend(above);
}

/// The refresh of `pr`, if it needs one: for its outdated or dropped files,
/// or to merge the PR below, whose changes it then writes too: those `pr`
/// lacks, and those of `below`, its refresh.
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
    let dropped = pr.dropped.iter();
    let restored: Changes = dropped
        .filter(|(path, content)| pr.files.get(*path) != content.as_ref())
        .map(|(path, content)| (path.clone(), content.clone()))
        .collect();
    let outdated = !drifts.is_empty() || !restored.is_empty() || pr.lacked.is_some();
    if below.is_none() && !(outdated && untouched(prs, pr)) {
        return None;
    }
    let mut changes = pr.lacked.clone().unwrap_or_default();
    changes.extend(below.map(changes_of).unwrap_or_default());
    changes.extend(drifts.iter().filter_map(|drift| fix(drift)));
    let dropped = restored.keys().cloned().collect();
    changes.extend(restored);
    let merges = below.is_some() || pr.lacked.is_some();
    let below = prs.iter().find(|below| merges && pr.is_on(below));
    let deletions = changes.iter().filter(|(_, content)| content.is_none());
    let deleted = deletions.map(|(path, _)| path.clone()).collect();
    let files = changes.into_iter();
    let files = files.filter_map(|(path, content)| Some((path, content?)));
    let update = BranchUpdate {
        branch: pr.pull_request.head.clone(),
        head,
        merged: below.and_then(|below| below.untouched_head.clone()),
        commit: Commit {
            message: MESSAGE.to_string(),
            files: files.collect(),
        },
        deleted,
    };
    Some(Refresh {
        number: pr.pull_request.number,
        bundle_title: pr.bundle.then(|| pr.pull_request.title.clone()),
        below: below.map(|below| below.pull_request.number),
        drifts,
        dropped,
        update,
    })
}

/// What the commit of `refresh` changes.
fn changes_of(refresh: &Refresh) -> Changes {
    let written = refresh.update.commit.files.iter();
    let written = written.map(|(path, content)| (path.clone(), Some(content.clone())));
    let deleted = refresh.update.deleted.iter();
    written
        .chain(deleted.map(|path| (path.clone(), None)))
        .collect()
}

/// What fixes `drift`, if it is a file's.
fn fix(drift: &Drift) -> Option<(String, Option<String>)> {
    let written = file_write(drift).map(|(path, content)| (path, Some(content)));
    written.or_else(|| Some((file_deletion(drift)?, None)))
}

/// Whether `pr` and every PR stacked above it hold only the check's commits.
fn untouched(prs: &[OpenPr], pr: &OpenPr) -> bool {
    let mut above = prs.iter().filter(|upper| upper.is_on(pr));
    pr.untouched_head.is_some() && above.all(|upper| untouched(prs, upper))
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
        let drifts = self.drifts.iter().map(ToString::to_string);
        let dropped = self.dropped.iter();
        let dropped =
            dropped.map(|path| format!("{} (no longer in the baseline)", CheckId::file(path)));
        let files: Vec<String> = drifts.chain(dropped).collect();
        if let (true, Some(below)) = (files.is_empty(), self.below) {
            return write!(f, "PR stacked on #{below}");
        }
        let Some(title) = &self.bundle_title else {
            return write!(f, "PR for {}", files.join(" and "));
        };
        let count = files.len();
        let label = if count == 1 { "file" } else { "files" };
        write!(f, "bundle PR \"{title}\", updating {count} {label}:")?;
        for file in files {
            write!(f, "\n- {file}")?;
        }
        Ok(())
    }
}
