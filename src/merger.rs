//! Merger: selects green update PRs, Dependabot's and the check's for the
//! baseline release, and decides which to merge.

use std::collections::BTreeMap;
use std::fmt;
use std::io::Write;

use serde::Deserialize;

use crate::check_id::CheckId;
use crate::definition::Definition;
use crate::github::{
    CheckRun, CommitStatus, GitHub, HeadMoved, MOST_LISTED_COMMITS, MergeRefused, PullRequest,
    PullRequestCommit, Repo, Visibility,
};
use crate::monitoring;
use crate::release::{BASELINE_REPO, Releases};
use crate::repo_file::{self, RepoBaselineFile};
use crate::reporter;
use crate::ruleset::{self, REQUIRED_STATUS_CHECKS};
use crate::summary::{HIDDEN, PRIVATE_REPO};

/// The login Dependabot opens its PRs as.
const DEPENDABOT: &str = "dependabot[bot]";

/// The login of the baseline App, as which the check opens its PRs in CI.
const APP: &str = "whmade-baseline[bot]";

/// The login GitHub commits and signs as, for every App that commits by API.
const WEB_FLOW: &str = "web-flow";

/// The label Dependabot gives its PRs.
const DEPENDENCIES: &str = "dependencies";

/// The conclusions that pass a required check, as GitHub counts them.
const PASSING: [&str; 3] = ["success", "skipped", "neutral"];

/// A check PRs must pass, an entry of the required status checks of a
/// ruleset.
#[derive(Deserialize)]
struct RequiredCheck {
    context: String,
    /// The app whose check run alone may pass it; without one, any app's
    /// check run or a status may.
    integration_id: Option<u64>,
}

/// Who opens the PRs the merger merges.
#[derive(Clone, Copy, PartialEq)]
enum Updater {
    Dependabot,
    /// The check, for the PR that moves a repo to another baseline release.
    Check,
}

// The statuses of an update PR in the run summary.
const MERGED: &str = "merged";
const WOULD_MERGE: &str = "would merge";
const NOT_READY: &str = "skipped: not ready";
const MERGE_FAILED: &str = "skipped: error trying to merge";

/// An update PR and what the merger did with it: a row of the run summary.
struct SummaryRow {
    repo: String,
    /// The PR as a Markdown link to it.
    pr: String,
    status: &'static str,
}

/// The run summary: a Markdown table with one row per update PR.
struct RunSummary(Vec<SummaryRow>);

impl fmt::Display for RunSummary {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        writeln!(f, "## Summary\n")?;
        if self.0.is_empty() {
            return writeln!(f, "No open update PRs.");
        }
        writeln!(f, "| repo | PR | status |")?;
        writeln!(f, "| --- | --- | --- |")?;
        for row in &self.0 {
            writeln!(f, "| {} | {} | {} |", row.repo, row.pr, row.status)?;
        }
        Ok(())
    }
}

impl Updater {
    /// Whose update `pr` is, `None` if it is none.
    fn of(pr: &PullRequest) -> Option<Self> {
        match pr.author.as_str() {
            DEPENDABOT => Some(Self::Dependabot),
            APP if reporter::update_id(pr).is_some() => Some(Self::Check),
            _ => None,
        }
    }

    fn login(self) -> &'static str {
        match self {
            Self::Dependabot => DEPENDABOT,
            Self::Check => APP,
        }
    }
}

#[derive(Debug, clap::Args)]
pub struct Options {
    /// Print the PRs that would be merged and why the others are skipped,
    /// without merging anything.
    #[arg(long)]
    pub dry_run: bool,
    #[command(flatten)]
    pub releases: Releases,
}

pub fn run(
    definition: &Definition,
    options: &Options,
    hide_private: bool,
    github: &mut impl GitHub,
    out: &mut impl Write,
) -> anyhow::Result<()> {
    let latest = github.latest_release(BASELINE_REPO)?;
    let latest = latest.as_deref();
    let mut summary = RunSummary(Vec::new());
    for repo in github.list_repos()?.iter().filter(|repo| !repo.archived) {
        let hidden = hide_private && repo.visibility == Visibility::Private;
        let mut rows = Vec::new();
        let merged = monitoring::on_repo("merging the PRs of", repo, hidden, out, |mut out| {
            let rows = &mut rows;
            merge_repo(definition, latest, options, github, repo, rows, &mut out)
        });
        if hidden {
            for row in &mut rows {
                row.repo = PRIVATE_REPO.to_string();
                row.pr = HIDDEN.to_string();
            }
        }
        summary.0.extend(rows);
        if let Err(error) = merged {
            // Best effort: a failed write mustn't replace the error of the repo.
            let _ = write!(out, "\n{summary}");
            return Err(error);
        }
    }
    write!(out, "{summary}")?;
    Ok(())
}

/// Merges the open PRs of `repo` that may be merged and says why it skips
/// the others; adds a row for each update PR to `rows`.
fn merge_repo(
    definition: &Definition,
    latest: Option<&str>,
    options: &Options,
    github: &mut impl GitHub,
    repo: &Repo,
    rows: &mut Vec<SummaryRow>,
    out: &mut impl Write,
) -> anyhow::Result<()> {
    writeln!(out, "## {}/{}\n", repo.owner, repo.name)?;
    let file = baseline_file(latest, &options.releases, github, repo)?;
    let required = match &file {
        Some(file) => required_checks(definition, &options.releases, repo, file)?,
        None => None,
    };
    // As the check offers it.
    let ignored = |id: &CheckId| file.as_ref().is_some_and(|file| file.ignores(id));
    let offered = latest.map(CheckId::release).filter(|id| !ignored(id));
    let shown = match &required {
        None => "unknown, the baseline file is invalid".to_string(),
        Some(checks) if checks.is_empty() => "none".to_string(),
        Some(checks) => {
            let names: Vec<&str> = checks.iter().map(|check| check.context.as_str()).collect();
            names.join(", ")
        }
    };
    writeln!(out, "Required checks: {shown}\n")?;
    let prs = github.list_open_pull_requests(repo)?;
    if prs.is_empty() {
        writeln!(out, "No open PRs.\n")?;
        return Ok(());
    }
    let (required, offered) = (required.as_deref(), offered.as_ref());
    for pr in &prs {
        let (number, title, sha) = (pr.number, &pr.title, &pr.head_sha);
        let skipped = |reason: String| format!("Skipped #{number} \"{title}\": {reason}");
        let (status, line) = match objection(github, repo, pr, required, offered)? {
            Some(reason) => (NOT_READY, skipped(reason)),
            None if options.dry_run => (
                WOULD_MERGE,
                format!("Would merge #{number} \"{title}\" at {sha}"),
            ),
            None => match merge(github, repo, pr) {
                None => (MERGED, format!("Merged #{number} \"{title}\" at {sha}")),
                Some(reason) => {
                    monitoring::report_failed_merge(repo, number, &reason);
                    (MERGE_FAILED, skipped(reason))
                }
            },
        };
        writeln!(out, "- {line}")?;
        // Only updates can be merged, so only they get a row.
        if Updater::of(pr).is_some() {
            let (owner, name) = (&repo.owner, &repo.name);
            let link =
                format!("[#{number} {title}](https://github.com/{owner}/{name}/pull/{number})");
            rows.push(SummaryRow {
                repo: name.clone(),
                pr: link,
                status,
            });
        }
    }
    writeln!(out)?;
    Ok(())
}

/// Squash merges `pr` at the head the merger checked; returns why it
/// failed, `None` if it merged.
fn merge(github: &mut impl GitHub, repo: &Repo, pr: &PullRequest) -> Option<String> {
    let sha = &pr.head_sha;
    let Err(error) = github.squash_merge(repo, pr.number, sha) else {
        return None;
    };
    let reason = if error.is::<HeadMoved>() {
        format!("its head moved after the merger checked {sha}, so GitHub refused the merge")
    } else if let Some(refused) = error.downcast_ref::<MergeRefused>() {
        refused.to_string()
    } else {
        // Such as a 5xx or a network error.
        format!("the merge request failed: {error:#}")
    };
    // One line, so the PR's list item stays whole in Markdown.
    let lines = reason
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty());
    Some(lines.collect::<Vec<_>>().join(": "))
}

/// The baseline file of `repo`, for a new repo what the check takes it for;
/// `None` if it is invalid.
fn baseline_file(
    latest: Option<&str>,
    releases: &Releases,
    github: &impl GitHub,
    repo: &Repo,
) -> anyhow::Result<Option<RepoBaselineFile>> {
    let file = match github.read_file(repo, repo_file::PATH)? {
        Some(text) => {
            let Ok(file) = repo_file::parse(&text) else {
                return Ok(None);
            };
            // Neither an unknown check id nor an addition can loosen the required checks.
            let exception_problems = file.exception_problems(|_| true);
            let release_problem = file.release_problem(repo, |release| releases.may_have(release));
            if release_problem.is_some() || !exception_problems.is_empty() {
                return Ok(None);
            }
            file
        }
        None => {
            let has_rust_marker = github.read_file(repo, repo_file::RUST_MARKER)?.is_some();
            RepoBaselineFile {
                release: latest.map(str::to_string),
                layers: repo_file::detect_layers(has_rust_marker),
                targets: None,
                cargo_flags: None,
                archive: None,
                release_notes: None,
                additions: BTreeMap::new(),
                exceptions: Vec::new(),
            }
        }
    };
    Ok(Some(file))
}

/// The checks a PR of `repo` must pass, `None` if its baseline file, `file`,
/// is invalid: the required status checks of the standard ruleset of its
/// layers in the release it follows, or the ones its exception for them
/// expects. A repo that ignores them requires none.
fn required_checks(
    definition: &Definition,
    releases: &Releases,
    repo: &Repo,
    file: &RepoBaselineFile,
) -> anyhow::Result<Option<Vec<RequiredCheck>>> {
    let released = releases.definition(repo, file.release.as_deref())?;
    let definition = released.as_ref().unwrap_or(definition);
    let layer_problems = file.layer_problems(|layer| definition.has_layer(layer));
    if !layer_problems.is_empty() {
        return Ok(None);
    }
    let check_id = CheckId::ruleset(REQUIRED_STATUS_CHECKS);
    let Some(mut standard) = definition.ruleset(&file.layers).cloned() else {
        return Ok(Some(Vec::new()));
    };
    let checks = ruleset::item(&standard, REQUIRED_STATUS_CHECKS);
    let Some(mut checks) = checks.filter(|_| !file.ignores(&check_id)) else {
        return Ok(Some(Vec::new()));
    };
    // As in the check, a value the item can't have makes the file invalid.
    if !file.apply_expected([(check_id, &mut checks)]).is_empty()
        || !ruleset::set_item(&mut standard, REQUIRED_STATUS_CHECKS, &checks)
    {
        return Ok(None);
    }
    let checks = ruleset::required_status_checks(&standard).cloned();
    Ok(serde_json::from_value(checks.unwrap_or_default()).ok())
}

/// Why `pr` mustn't be merged, `None` if it may. `required` are the checks
/// of its repo, `None` if unknown; `offered` is the check id of the only
/// baseline update it may get, `None` if none.
fn objection(
    github: &impl GitHub,
    repo: &Repo,
    pr: &PullRequest,
    required: Option<&[RequiredCheck]>,
    offered: Option<&CheckId>,
) -> anyhow::Result<Option<String>> {
    let Some(updater) = Updater::of(pr) else {
        let author = &pr.author;
        return Ok(Some(format!("opened by {author} and no update")));
    };
    if let Some(reason) = not_a_candidate(repo, pr, updater) {
        return Ok(Some(reason));
    }
    if pr.from_fork {
        return Ok(Some("its head branch is in a fork".to_string()));
    }
    let commits = github.list_pull_request_commits(repo, pr.number)?;
    if let Some(reason) = tampered(pr, &commits, updater) {
        return Ok(Some(reason));
    }
    let required = match required {
        None => return Ok(Some("the required checks are unknown".to_string())),
        Some([]) => return Ok(Some("no checks are required".to_string())),
        Some(required) => required,
    };
    if updater == Updater::Check && reporter::update_id(pr).as_ref() != offered {
        let reason = "not to the latest release, or an exception ignores it";
        return Ok(Some(reason.to_string()));
    }
    let runs = github.list_check_runs(repo, &pr.head_sha)?;
    let statuses = github.list_statuses(repo, &pr.head_sha)?;
    Ok(unpassed(&runs, &statuses, required))
}

/// Why `pr`, an update of `updater`, isn't ready to be merged by its looks,
/// `None` if it is.
fn not_a_candidate(repo: &Repo, pr: &PullRequest, updater: Updater) -> Option<String> {
    if pr.base != repo.default_branch {
        let (base, default) = (&pr.base, &repo.default_branch);
        return Some(format!("based on {base}, not the default branch {default}"));
    }
    let labeled = pr.labels.iter().any(|label| label == DEPENDENCIES);
    if updater == Updater::Dependabot && !labeled {
        return Some(format!("not labeled {DEPENDENCIES}"));
    }
    if pr.draft {
        return Some("a draft".to_string());
    }
    None
}

/// Why `commits`, those GitHub lists of `pr`, may not be all of its commits
/// up to its head, each made by `updater`; `None` if they are (story 71).
/// GitHub signs a person's web edits too, so the committer must be GitHub.
fn tampered(pr: &PullRequest, commits: &[PullRequestCommit], updater: Updater) -> Option<String> {
    let login = |user: &Option<String>| user.as_deref().unwrap_or("an unknown account").to_string();
    for commit in commits {
        let sha = &commit.sha;
        let expected = updater.login();
        if commit.author.as_deref() != Some(expected) {
            let author = login(&commit.author);
            return Some(format!(
                "commit {sha} is authored by {author}, not {expected}"
            ));
        }
        if commit.committer.as_deref() != Some(WEB_FLOW) {
            let committer = login(&commit.committer);
            return Some(format!(
                "commit {sha} is committed by {committer}, not GitHub"
            ));
        }
        if !commit.verified {
            return Some(format!("commit {sha} has no verified signature"));
        }
    }
    // GitHub doesn't document which commits it lists of a longer PR.
    if commits.len() >= MOST_LISTED_COMMITS {
        return Some(format!(
            "GitHub lists at most {MOST_LISTED_COMMITS} of its commits"
        ));
    }
    let head = &pr.head_sha;
    if commits.last().is_none_or(|last| last.sha != *head) {
        return Some(format!(
            "the commits GitHub listed don't end at its head {head}"
        ));
    }
    None
}

/// Why the `required` checks haven't all passed by the check `runs` and
/// `statuses` (newest first) of a commit, `None` if they have. Like GitHub,
/// a check pinned to an app counts only that app's runs; any other counts
/// every run and the newest status of its name. A check that failed in one
/// of them fails, even if it passed in another; one that none reported is
/// pending.
fn unpassed(
    runs: &[CheckRun],
    statuses: &[CommitStatus],
    required: &[RequiredCheck],
) -> Option<String> {
    let mut failed = Vec::new();
    let mut pending = Vec::new();
    for check in required {
        let name = check.context.as_str();
        let pinned = check.integration_id;
        let runs = runs
            .iter()
            .filter(|run| run.name == name && pinned.is_none_or(|app| run.app_id == app));
        // The REST API doesn't say which app set a status.
        let status = statuses
            .iter()
            .find(|status| status.context == name && pinned.is_none());
        // A pending status is a run that hasn't ended.
        let status =
            status.map(|status| Some(status.state.as_str()).filter(|end| *end != "pending"));
        let ends: Vec<Option<&str>> = runs
            .map(|run| run.conclusion.as_deref())
            .chain(status)
            .collect();
        if ends.iter().flatten().any(|end| !PASSING.contains(end)) {
            failed.push(name);
        } else if ends.is_empty() || ends.contains(&None) {
            pending.push(name);
        }
    }
    [("failed", failed), ("pending", pending)]
        .into_iter()
        .find(|(_, names)| !names.is_empty())
        .map(|(state, names)| format!("required checks {state}: {}", names.join(", ")))
}
