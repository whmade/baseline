//! Keeps the title and body of the check's open PRs in step with the drift
//! they fix, except where someone edited them.

use std::collections::BTreeMap;
use std::fmt;

use super::refresh::{file_drifts, followed};
use super::renamed::without_section;
use super::{BUNDLE_PR_TITLE, BundlePr, FilePr, OpenPr, RequiredChecks, file_prs};
use crate::check_id::CheckId;
use crate::drift::{self, Drift};
use crate::marker::Marker;
use crate::repo_file;

/// New text for an open PR whose drift changed.
pub struct Rewording {
    pub number: u64,
    pub title: Option<String>,
    pub body: Option<String>,
    /// The PR as the output names it, such as `PR for file:X (retired)`.
    pr: String,
}

/// The rewordings of the PRs among `prs`, given the drift each open report
/// covers, by number (`reported`), the drift that waits for one (`waiting`),
/// and the items that differ, ignored ones included (`drifted`). Only a PR
/// the check still refreshes gets one.
pub fn rewordings(
    reported: &BTreeMap<u64, Vec<Drift>>,
    waiting: &BTreeMap<u64, Vec<Drift>>,
    drifted: &[CheckId],
    prs: &[OpenPr],
    required: &RequiredChecks,
) -> Vec<Rewording> {
    let followed = prs.iter().filter(|pr| followed(waiting, prs, pr));
    let reworded = followed.filter_map(|pr| {
        let drifts = reported.get(&pr.pull_request.number);
        let drifts = file_drifts(drifts.map_or(&[], Vec::as_slice));
        let drifts: Vec<Drift> = drifts.cloned().collect();
        reword(pr, &drifts, drifted, &required.section(&drifts))
    });
    reworded.collect()
}

/// The rewording of `pr`, which now reports `drifts`: a new title and body,
/// each only if the PR still has what the check writes for other drift.
/// `section` is the one about renamed checks it now gets.
fn reword(pr: &OpenPr, drifts: &[Drift], drifted: &[CheckId], section: &str) -> Option<Rewording> {
    let covered = Marker::find(&pr.pull_request.body)?.check_ids;
    let (title, body, named) = if pr.bundle {
        let body = bundle_body(pr, drifts, covered, section);
        (None, body, format!("bundle PR \"{BUNDLE_PR_TITLE}\""))
    } else {
        let reports = |id: &CheckId| drifts.iter().any(|drift| drift.check_id() == *id);
        // No text names a file the PR still changes but doesn't report, say by exception.
        if covered
            .iter()
            .any(|id| drifted.contains(id) && !reports(id))
        {
            return None;
        }
        let mut now = file_prs(drifts.to_vec());
        let now = now.pop().filter(|_| now.is_empty())?;
        let written = written_for(&covered);
        let titles = written.iter().map(FilePr::title);
        let title = follow(&pr.pull_request.title, now.title(), titles);
        let bodies = written.iter().map(|pr| pr.body(covered.clone(), ""));
        let body = follow(
            &pr.pull_request.body,
            now.body(covered.clone(), section),
            bodies,
        );
        (title, body, format!("PR for {now}"))
    };
    (title.is_some() || body.is_some()).then_some(Rewording {
        number: pr.pull_request.number,
        title,
        body,
        pr: named,
    })
}

/// The new body of the bundle PR `pr`, opened for the files `covered`, if it
/// has one: without those that are no drift anymore, and with the `section`
/// about renamed checks. The kind of drift each file had, and whether it took
/// additions, is read back from its body.
fn bundle_body(
    pr: &OpenPr,
    drifts: &[Drift],
    covered: Vec<CheckId>,
    section: &str,
) -> Option<String> {
    let body = pr.pull_request.body.replace("\r\n", "\n");
    let listed = |id: &CheckId| {
        let path = id.path()?;
        let took_additions = body.contains(&repo_file::additions_entry(path));
        let mut kinds = kinds(path, took_additions).into_iter();
        kinds.find(|drift| body.contains(&format!("\n- {drift}\n")))
    };
    let settled = |id: &CheckId| id.path().is_some_and(|path| pr.settled.contains_key(path));
    let now = |id: &CheckId| {
        let reported = drifts.iter().find(|drift| drift.check_id() == *id);
        reported
            .cloned()
            .or_else(|| listed(id).filter(|_| !settled(id)))
    };
    let written = covered.iter().filter_map(listed).collect();
    let now = covered.iter().filter_map(now).collect();
    let [written, now] = [(written, ""), (now, section)]
        .map(|(drifts, section)| BundlePr { drifts }.body(covered.clone(), section));
    follow(&body, now, [written].into_iter())
}

/// `now`, if `current` is another text and one of those `written` by the check.
/// Those have no section about renamed checks, which depends on more than the
/// drift, so it doesn't count.
fn follow(current: &str, now: String, mut written: impl Iterator<Item = String>) -> Option<String> {
    let bare = without_section(current);
    let unedited = written.any(|text| same(&text, &bare));
    (unedited && !same(&now, current)).then_some(now)
}

/// Whether two texts are the same but for line endings, which GitHub's UI
/// writes as CRLF, and blank space at the end.
fn same(one: &str, other: &str) -> bool {
    drift::same_text(one.trim_end(), other.trim_end())
}

/// Every PR the check may write a text for that was opened for the files
/// `covered`: for one of them, or for one that another replaces.
fn written_for(covered: &[CheckId]) -> Vec<FilePr> {
    let paths: Vec<&str> = covered.iter().filter_map(CheckId::path).collect();
    let single = |drift| FilePr {
        drift,
        replacement: None,
    };
    // A file may take additions now, but not when the PR was opened, or the reverse.
    let either = |path: &&str| [true, false].map(|takes| kinds(path, takes));
    let drifts = paths.iter().flat_map(either).flatten();
    let mut prs: Vec<FilePr> = drifts.map(single).collect();
    for old in &paths {
        for new in paths.iter().filter(|new| *new != old) {
            let [missing, _, _] = kinds(new, false);
            prs.push(FilePr {
                drift: Drift::RetiredFile {
                    path: old.to_string(),
                    replaced_by: Some(new.to_string()),
                },
                replacement: Some(missing),
            });
        }
    }
    prs
}

/// Each kind of drift the file at `path` can have: missing, changed, retired.
/// Without its content, which no title or body shows.
fn kinds(path: &str, takes_additions: bool) -> [Drift; 3] {
    let (path, expected) = (path.to_string(), String::new());
    [
        Drift::MissingFile {
            path: path.clone(),
            expected: expected.clone(),
        },
        Drift::ChangedFile {
            path: path.clone(),
            expected,
            takes_additions,
        },
        Drift::RetiredFile {
            path,
            replaced_by: None,
        },
    ]
}

/// The text after "Would update " or "Updated ".
impl fmt::Display for Rewording {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let what = match (&self.title, &self.body) {
            (Some(_), Some(_)) => "title and body",
            (Some(_), None) => "title",
            _ => "body",
        };
        write!(f, "the {what} of #{}: {}", self.number, self.pr)
    }
}
