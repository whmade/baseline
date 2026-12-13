//! Keeps the title and body of the check's open PRs in step with the drift
//! they fix, except where someone edited them.

use std::collections::BTreeMap;
use std::fmt;

use super::refresh::{file_drifts, followed};
use super::{FilePr, OpenPr, file_prs};
use crate::check_id::CheckId;
use crate::drift::{self, Drift};
use crate::marker::Marker;

/// New text for an open PR whose drift changed kind.
pub struct Rewording {
    pub number: u64,
    pub title: Option<String>,
    pub body: Option<String>,
    /// The PR as the output names it, such as `PR for file:X (retired)`.
    pr: String,
}

/// The rewordings of the PRs among `prs`, given the drift each open report
/// covers, by number (`reported`), and the drift that waits for one
/// (`waiting`). Only a PR the check still refreshes gets one.
pub fn rewordings(
    reported: &BTreeMap<u64, Vec<Drift>>,
    waiting: &BTreeMap<u64, Vec<Drift>>,
    prs: &[OpenPr],
) -> Vec<Rewording> {
    let followed = prs.iter().filter(|pr| followed(waiting, prs, pr));
    let reworded = followed.filter_map(|pr| reword(pr, reported.get(&pr.pull_request.number)?));
    reworded.collect()
}

/// The rewording of `pr`, which now reports `drifts`: a new title and body,
/// each only if the PR still has what the check writes for another kind of
/// drift.
fn reword(pr: &OpenPr, drifts: &[Drift]) -> Option<Rewording> {
    let covered = Marker::find(&pr.pull_request.body)?.check_ids;
    let mut now = file_prs(file_drifts(drifts).cloned().collect());
    let now = now.pop().filter(|_| now.is_empty())?;
    let written = written_for(&covered);
    let titles = written.iter().map(FilePr::title);
    let title = follow(&pr.pull_request.title, now.title(), titles);
    let bodies = written.iter().map(FilePr::body);
    let body = follow(&pr.pull_request.body, now.body(), bodies);
    (title.is_some() || body.is_some()).then(|| Rewording {
        number: pr.pull_request.number,
        title,
        body,
        pr: format!("PR for {now}"),
    })
}

/// `now`, if `current` is another text and one of those `written` by the check.
fn follow(current: &str, now: String, mut written: impl Iterator<Item = String>) -> Option<String> {
    let unedited = written.any(|text| same(&text, current));
    (unedited && !same(&now, current)).then_some(now)
}

/// Whether two texts are the same but for line endings, which GitHub's UI
/// writes as CRLF, and blank space at the end.
fn same(one: &str, other: &str) -> bool {
    drift::same_text(one.trim_end(), other.trim_end())
}

/// Every PR the check may have opened for one of the files `covered`.
fn written_for(covered: &[CheckId]) -> Vec<FilePr> {
    let single = |drift| FilePr {
        drift,
        replacement: None,
    };
    let paths = covered.iter().filter_map(CheckId::path);
    paths.flat_map(kinds).map(single).collect()
}

/// Each kind of drift the file at `path` can have. Without its content, which
/// no title or body shows.
fn kinds(path: &str) -> [Drift; 3] {
    let (path, expected) = (path.to_string(), String::new());
    [
        Drift::MissingFile {
            path: path.clone(),
            expected: expected.clone(),
        },
        Drift::ChangedFile {
            path: path.clone(),
            expected,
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
