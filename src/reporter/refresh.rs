//! Refreshing the check's open PRs: one that holds only the check's own
//! commits follows the baseline as the rendered files change, and is closed
//! once none of its files is drift anymore.

use std::collections::BTreeMap;
use std::fmt;

use super::{file_deletion, file_write};
use crate::check_id::CheckId;
use crate::drift::{self, Drift};
use crate::github::{BranchUpdate, Commit, PullRequest};

/// The message of a commit that refreshes a PR.
const MESSAGE: &str = "Refresh to the current baseline";

/// An open PR, as far as refreshing or closing it goes.
pub struct OpenPr<'a> {
    pub pull_request: &'a PullRequest,
    /// Whether it is a new repo's bundle PR.
    pub bundle: bool,
    /// Its head commit, if every commit on it is the check's own; `None`
    /// once anyone else committed to it, and for a PR the check didn't open.
    pub untouched_head: Option<String>,
    /// The files at its head that the fix of its drift writes or deletes,
    /// and those among `settled` and `lacked`, by path, where they exist.
    pub files: BTreeMap<String, String>,
    /// The files it was opened for that are no drift anymore, by path.
    pub settled: BTreeMap<String, Settled>,
    /// Whether all files it was opened for are `settled`.
    pub nothing_left: bool,
    /// What its branch lacks of the head of the PR it is stacked on, as a run
    /// leaves it that fails between the two; `None` if it has that head.
    pub lacked: Option<Changes>,
}

/// A file that is no drift, not even one an exception ignores.
pub struct Settled {
    /// Its content on the default branch, if that has it.
    pub content: Option<String>,
    /// Whether the baseline has the file, or else dropped or retired it.
    pub in_baseline: bool,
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
/// way the baseline now renders it, which changes a file that is no drift
/// anymore, or whose branch lacks the head of the PR it is stacked on, as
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
    /// The files it restores to the default branch's, since they are no drift
    /// anymore, as the output lists them.
    restored: Vec<String>,
    pub update: BranchUpdate,
    /// What to comment on the PR before the commit, if anything.
    pub comment: Option<String>,
}

/// An untouched PR to close with a comment: none of its files is drift
/// anymore.
pub struct Closing {
    pub number: u64,
    /// The PR as the output names it, such as `PR for file:X (no drift anymore)`.
    pr: String,
    pub comment: String,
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
/// A bundle PR that drift waits for (`waiting`) isn't refreshed: without
/// that drift, its CI could call a workflow it lacks.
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

/// The PRs among `prs` to close instead of refreshing them.
pub fn closings(prs: &[OpenPr]) -> Vec<Closing> {
    let closed = prs.iter().filter(|pr| closes(prs, pr));
    let named = |pr: &OpenPr| {
        if pr.bundle {
            return format!("bundle PR \"{}\"", pr.pull_request.title);
        }
        let files: Vec<String> = pr.settled.iter().map(listed).collect();
        format!("PR for {}", files.join(" and "))
    };
    let closing = |pr: &OpenPr| Closing {
        number: pr.pull_request.number,
        pr: named(pr),
        comment: format!(
            "{} The check closes it and keeps its branch `{}`, which you can delete.",
            reason(pr),
            pr.pull_request.head
        ),
    };
    closed.map(closing).collect()
}

/// Whether to close `pr`, which the check alone committed to and which has
/// nothing left to change. Not while a PR that stays open is stacked on it:
/// that one merges into its branch.
fn closes(prs: &[OpenPr], pr: &OpenPr) -> bool {
    let mut above = prs.iter().filter(|upper| upper.is_on(pr));
    pr.untouched_head.is_some() && pr.nothing_left && above.all(|upper| closes(prs, upper))
}

/// Why `pr` has nothing left to change, as its comment says it.
fn reason(pr: &OpenPr) -> String {
    let files = |in_baseline| {
        let files = pr.settled.iter();
        let files = files.filter(move |(_, file)| file.in_baseline == in_baseline);
        let files: Vec<String> = files.map(|(path, _)| format!("`{path}`")).collect();
        let (last, others) = files.split_last()?;
        Some(match others {
            [] => last.clone(),
            _ => format!("{} and {last}", others.join(", ")),
        })
    };
    let dropped = files(false).map(|files| format!("no longer has {files} for this repo"));
    let accepted = files(true).map(|files| format!("accepts the default branch's {files}"));
    let reasons: Vec<String> = dropped.into_iter().chain(accepted).collect();
    format!(
        "The baseline {}, so this PR has nothing left to change.",
        reasons.join(" and ")
    )
}

/// Whether the check keeps `pr` open and in step with the baseline: no drift
/// waits for it (`waiting`), and nobody else committed to it or to a PR
/// stacked above it.
pub fn followed(waiting: &BTreeMap<u64, Vec<Drift>>, prs: &[OpenPr], pr: &OpenPr) -> bool {
    !waiting.contains_key(&pr.pull_request.number) && untouched(prs, pr) && !closes(prs, pr)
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
    if closes(prs, pr) {
        return;
    }
    let refresh = refresh(reported, prs, pr, below);
    let mut above = Vec::new();
    for upper in prs.iter().filter(|upper| upper.is_on(pr)) {
        stack(reported, prs, upper, refresh.as_ref(), &mut above);
    }
    refreshes.extend(refresh);
    refreshes.extend(above);
}

/// The refresh of `pr`, if it needs one: for its outdated or settled files,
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
    let restored = pr.settled.iter();
    let restored: Vec<_> = restored
        .filter(|(path, file)| pr.files.get(*path) != file.content.as_ref())
        .collect();
    let outdated = !drifts.is_empty() || !restored.is_empty() || pr.lacked.is_some();
    if below.is_none() && !(outdated && untouched(prs, pr)) {
        return None;
    }
    let mut changes = pr.lacked.clone().unwrap_or_default();
    changes.extend(below.map(changes_of).unwrap_or_default());
    if let Some(lacked) = &pr.lacked {
        // A file `pr` never got from the PR below can't be deleted from it.
        let absent = |path: &String| lacked.contains_key(path) && !pr.files.contains_key(path);
        changes.retain(|path, content| content.is_some() || !absent(path));
    }
    changes.extend(drifts.iter().filter_map(|drift| fix(drift)));
    let emptied = pr.nothing_left && !restored.is_empty();
    let stays = "It stays open because other PRs are stacked on it: merge it together with them.";
    let comment = emptied.then(|| format!("{} {stays}", reason(pr)));
    let contents = restored.iter();
    changes.extend(contents.map(|(path, file)| (path.to_string(), file.content.clone())));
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
        restored: restored.into_iter().map(listed).collect(),
        update,
        comment,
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
pub fn file_drifts(drifts: &[Drift]) -> impl Iterator<Item = &Drift> {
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
        let files: Vec<String> = drifts.chain(self.restored.iter().cloned()).collect();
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

/// The text after "Would close #<n>: " or "Closed #<n>: ".
impl fmt::Display for Closing {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.pr)
    }
}

/// How the output lists the settled file at `path`.
fn listed((path, file): (&String, &Settled)) -> String {
    let state = if file.in_baseline {
        "no drift anymore"
    } else {
        "no longer in the baseline"
    };
    format!("{} ({state})", CheckId::file(path))
}
