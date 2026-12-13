//! The GitHub port: the only interface to GitHub.

pub mod fake;
pub mod rest;

use std::collections::BTreeMap;
use std::fmt;

use serde::Deserialize;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Repo {
    pub owner: String,
    pub name: String,
    pub visibility: Visibility,
    pub archived: bool,
    /// The branch PRs merge into unless they name another.
    pub default_branch: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Visibility {
    Public,
    Private,
}

/// A PR of a repo.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PullRequest {
    pub number: u64,
    /// The branch it merges from.
    pub head: String,
    /// The branch it merges into.
    pub base: String,
    pub title: String,
    pub body: String,
    /// The login of the account that opened it: `dependabot[bot]` for
    /// Dependabot (`.user.login`).
    pub author: String,
    pub draft: bool,
    /// The names of its labels.
    pub labels: Vec<String>,
    /// The commit its head branch points at (`.head.sha`).
    pub head_sha: String,
    /// Whether its head branch lives in another repo than its base:
    /// `.head.repo.full_name` differs from `.base.repo.full_name`, or
    /// `.head.repo` is null (a deleted fork).
    pub from_fork: bool,
}

/// The most commits `GET pulls/{number}/commits` lists of a PR.
pub const MOST_LISTED_COMMITS: usize = 250;

/// The most files `GET compare/{base}...{head}` lists.
pub const MOST_LISTED_FILES: usize = 300;

/// Fails unless `prs` fit in one stack. GitHub's stacks docs give no limit;
/// earlier research says 2 to 100.
pub fn check_stack_size(prs: &[StackedPullRequest]) -> anyhow::Result<()> {
    let size = prs.len();
    anyhow::ensure!(
        (2..=100).contains(&size),
        "a stack holds 2 to 100 PRs, not {size}"
    );
    Ok(())
}

/// `numbers` as `#1, #2`.
pub fn numbered(numbers: &[u64]) -> String {
    let numbers: Vec<String> = numbers.iter().map(|number| format!("#{number}")).collect();
    numbers.join(", ")
}

/// `error`, which ended opening a stack of `prs`, with what is left on
/// GitHub: the `opened` PRs, by number, and the branches of the first
/// `branches` PRs.
pub fn partway(
    error: anyhow::Error,
    prs: &[StackedPullRequest],
    opened: &[u64],
    branches: usize,
) -> anyhow::Error {
    let heads = prs[..branches].iter().map(|pr| &pr.pull_request.head);
    let heads: Vec<String> = heads.map(|head| format!("`{head}`")).collect();
    let label = match branches {
        0 => return error,
        1 => "branch",
        _ => "branches",
    };
    let opened = match opened {
        [] => "none".to_string(),
        opened => numbered(opened),
    };
    error.context(format!(
        "opened {opened} of the stack's {} PRs and created the {label} {}; finish the stack by \
         hand or delete the branches without a PR",
        prs.len(),
        heads.join(", "),
    ))
}

/// What the check opened: a PR, an issue, or a stack's PRs bottom first.
#[derive(Debug)]
pub struct Opened {
    pub numbers: Vec<u64>,
    /// Whether they are a stack left chained, each PR into the one below,
    /// without a native stack.
    pub chained: bool,
}

impl Opened {
    pub fn one(number: u64) -> Self {
        Self {
            numbers: vec![number],
            chained: false,
        }
    }
}

/// A commit to add to an existing branch, on top of the head the check
/// inspected.
pub struct BranchUpdate {
    pub branch: String,
    /// The commit the check found at the head of `branch`, which becomes the
    /// new commit's parent.
    pub head: String,
    /// The commit the new one merges, its second parent: in a stack, the
    /// refreshed head of the branch below. No files are merged: the new tree
    /// is `head`'s with `commit` and `deleted` applied, so these must also
    /// make each change `merged` has over `head`, or the merge reverts it.
    pub merged: Option<String>,
    pub commit: Commit,
    /// The files `commit` deletes, each of which must exist at `head`.
    pub deleted: Vec<String>,
}

/// A commit of a PR, as `GET pulls/{number}/commits` lists it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PullRequestCommit {
    pub sha: String,
    /// The login of the account GitHub matched the git author to
    /// (`.author.login`), `None` if it matched none.
    pub author: Option<String>,
    /// The login of the account GitHub matched the git committer to
    /// (`.committer.login`): `web-flow` for commits GitHub makes and signs,
    /// such as Dependabot's.
    pub committer: Option<String>,
    /// Whether GitHub verified its signature, against the committer
    /// (`.commit.verification.verified`).
    pub verified: bool,
    /// `.commit.message`.
    pub message: String,
    /// The sha of its tree (`.commit.tree.sha`).
    pub tree: String,
}

/// The trailer that ends the message of every commit the check writes.
const TREE_TRAILER: &str = "Baseline-Tree";

/// The message the port gives a commit of `message` whose tree is `tree`:
/// `message`, then a trailer naming that tree, `Baseline-Tree: <sha>`. The
/// port builds the tree before the commit, so it can name it.
pub fn marked_message(message: &str, tree: &str) -> String {
    format!("{message}\n\n{TREE_TRAILER}: {tree}")
}

impl PullRequestCommit {
    /// Whether the check wrote this commit as it is: its message ends in the
    /// trailer of [`marked_message`] naming the commit's own tree. The author
    /// can't tell: run locally, the check commits as the maintainer. Amending
    /// or rebasing one of the check's commits to other content changes its
    /// tree, so the trailer names another one.
    pub fn is_the_checks(&self) -> bool {
        let trailer = format!("{TREE_TRAILER}: {}", self.tree);
        self.message.trim_end().lines().last() == Some(trailer.as_str())
    }
}

/// A check run on a commit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CheckRun {
    pub name: String,
    /// The id of the app that reported it (`.app.id`): 15368 for GitHub
    /// Actions.
    pub app_id: u64,
    /// How it ended (`success`, `failure`, `skipped`, `neutral`,
    /// `cancelled`, ...); `None` while it is queued or running.
    pub conclusion: Option<String>,
}

/// A commit status, the older way to report a check on a commit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommitStatus {
    /// The name of the check it reports.
    pub context: String,
    /// `success`, `pending`, `failure` or `error`.
    pub state: String,
}

/// A PR to open: into a repo's default branch, or in a stack into the
/// branch of the PR below it.
pub struct NewPullRequest {
    /// The branch it merges from.
    pub head: String,
    pub title: String,
    pub body: String,
}

/// One PR of a stack to open, from a new branch that holds `commit` on top
/// of the PR below it.
pub struct StackedPullRequest {
    pub pull_request: NewPullRequest,
    pub commit: Commit,
    /// The files `commit` deletes.
    pub deleted: Vec<String>,
}

/// One commit, given as the files it writes. The port must end its message
/// as [`marked_message`] does, so that later runs know the commit as the
/// check's own.
pub struct Commit {
    pub message: String,
    /// Each file's new content, by path.
    pub files: BTreeMap<String, String>,
}

/// A repo setting the baseline can prescribe, in the order the GitHub UI
/// shows them. Its name is the check id without `setting:`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Setting {
    HasWiki,
    HasProjects,
    AllowMergeCommit,
    AllowSquashMerge,
    SquashMergeCommitTitle,
    SquashMergeCommitMessage,
    AllowRebaseMerge,
    AllowUpdateBranch,
    AllowAutoMerge,
    DeleteBranchOnMerge,
    DefaultWorkflowPermissions,
    PrivateVulnerabilityReporting,
    DependabotAlerts,
    DependabotSecurityUpdates,
    SecretScanning,
    SecretScanningPushProtection,
}

/// A setting's value as the GitHub REST API reads and writes it: `true`,
/// `PR_TITLE`, `read`, `enabled`.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(untagged, expecting = "a setting is true, false or a text")]
pub enum SettingValue {
    Bool(bool),
    Text(String),
}

/// The error of a call GitHub refuses because of the org's plan. On GitHub
/// Free: 403 "Upgrade to GitHub Pro or make this repository public to
/// enable this feature." Observed only; GitHub's REST docs don't list it.
#[derive(Debug)]
pub struct RefusedByPlan;

impl fmt::Display for RefusedByPlan {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("GitHub refused the call: the org's plan doesn't offer it on this repo")
    }
}

impl std::error::Error for RefusedByPlan {}

/// The error of a merge GitHub refuses because the PR's head is no longer
/// the commit the merge was asked for: 409 "Head branch was modified.
/// Review and try the merge again."
#[derive(Debug)]
pub struct HeadMoved;

impl fmt::Display for HeadMoved {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("GitHub refused the merge: the PR's head moved")
    }
}

impl std::error::Error for HeadMoved {}

/// The error of a merge GitHub refuses for another reason than a moved
/// head: 405 "Method Not Allowed if merge cannot be performed", as for a
/// conflict or a ruleset GitHub enforces.
#[derive(Debug)]
pub struct MergeRefused {
    /// GitHub's message (`.message`), which may span lines.
    pub reason: String,
}

impl fmt::Display for MergeRefused {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "GitHub refused the merge: {}", self.reason)
    }
}

impl std::error::Error for MergeRefused {}

/// A ruleset of a repo.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ruleset {
    pub id: u64,
    /// The ruleset as GitHub's REST API returns it: `name`, `target`,
    /// `enforcement`, `conditions`, `rules`, `bypass_actors`, ...
    pub body: serde_json::Value,
}

/// An issue of a repo.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Issue {
    pub number: u64,
    pub title: String,
    pub body: String,
    pub open: bool,
}

pub trait GitHub {
    /// Every repo of the org, archived ones included.
    fn list_repos(&self) -> anyhow::Result<Vec<Repo>>;

    /// The content of `path` on `repo`'s default branch, `None` if there is
    /// no such file.
    fn read_file(&self, repo: &Repo, path: &str) -> anyhow::Result<Option<String>>;

    /// The content of `path` at `git_ref` of `repo`, a branch or a commit sha
    /// (`GET contents/{path}?ref=<git_ref>`), `None` if there is no such file.
    fn read_file_at(
        &self,
        repo: &Repo,
        git_ref: &str,
        path: &str,
    ) -> anyhow::Result<Option<String>>;

    /// The tag of the latest release of the org's repo named `repo`, `None`
    /// if it has none.
    fn latest_release(&self, repo: &str) -> anyhow::Result<Option<String>>;

    /// The value of `setting` on `repo`, `None` if GitHub returns none.
    fn read_setting(&self, repo: &Repo, setting: Setting) -> anyhow::Result<Option<SettingValue>>;

    /// Every ruleset of `repo`, with its rules. GitHub's list holds only
    /// summaries, so this is `GET rulesets/{id}` for each; GitHub returns
    /// `bypass_actors` only to callers that may change the ruleset. Fails
    /// with [`RefusedByPlan`] when the org's plan refuses the read.
    fn read_rulesets(&self, repo: &Repo) -> anyhow::Result<Vec<Ruleset>>;

    /// Every open PR of `repo`.
    fn list_open_pull_requests(&self, repo: &Repo) -> anyhow::Result<Vec<PullRequest>>;

    /// The open issues of `repo`, without PRs.
    fn list_open_issues(&self, repo: &Repo) -> anyhow::Result<Vec<Issue>>;

    /// The commits of PR `number` of `repo`, oldest first: `GET
    /// pulls/{number}/commits`, which lists at most [`MOST_LISTED_COMMITS`].
    fn list_pull_request_commits(
        &self,
        repo: &Repo,
        number: u64,
    ) -> anyhow::Result<Vec<PullRequestCommit>>;

    /// What commit `own` of `repo` lacks of commit `other`: the paths of the
    /// files `other` added, changed or deleted since the last commit both
    /// share; `None` if `own` has every commit of `other`. `GET
    /// compare/{own}...{other}`. Fails if that lists [`MOST_LISTED_FILES`],
    /// since some may be missing.
    fn changes_lacked(
        &self,
        repo: &Repo,
        own: &str,
        other: &str,
    ) -> anyhow::Result<Option<Vec<String>>>;

    /// The check runs on commit `sha` of `repo`: `GET
    /// commits/{sha}/check-runs`, whose default `filter=latest` leaves out
    /// the runs a rerun replaced.
    fn list_check_runs(&self, repo: &Repo, sha: &str) -> anyhow::Result<Vec<CheckRun>>;

    /// The statuses of commit `sha` of `repo`, newest first: `GET
    /// commits/{sha}/statuses`, which keeps a context's earlier statuses.
    fn list_statuses(&self, repo: &Repo, sha: &str) -> anyhow::Result<Vec<CommitStatus>>;

    /// Whether `repo` has a branch called `name`.
    fn branch_exists(&self, repo: &Repo, name: &str) -> anyhow::Result<bool>;

    /// Creates the branch `name` from the head of `repo`'s default branch,
    /// plus `commit` on top, which also deletes the files at `deleted`, each
    /// of which must exist on the default branch. In the Git Data API, each
    /// is a tree entry with `"sha": null`. Fails if the branch exists, so it
    /// never moves an existing branch.
    fn create_branch_deleting(
        &mut self,
        repo: &Repo,
        name: &str,
        commit: &Commit,
        deleted: &[String],
    ) -> anyhow::Result<()>;

    /// Adds `update.commit` to its branch on top of `update.head`, merging
    /// `update.merged` if given, and returns the new commit's sha. Moves the
    /// branch without force (`PATCH git/refs/heads/<branch>` with `"force":
    /// false`), which GitHub refuses unless the move is a fast forward: if
    /// anyone pushed commits to the branch since the check found
    /// `update.head` there, the update fails instead of dropping them. The
    /// only write that moves an existing branch.
    fn update_branch(&mut self, repo: &Repo, update: &BranchUpdate) -> anyhow::Result<String>;

    /// Opens `pr` into `repo`'s default branch and returns its number.
    fn open_pull_request(&mut self, repo: &Repo, pr: &NewPullRequest) -> anyhow::Result<u64>;

    /// Opens `prs`, 2 to 100, bottom first, and returns their numbers in that
    /// order. Each comes from a new branch, its `head`, built on the branch
    /// below (the default branch for the bottom one), and merges into it.
    /// Then links them (`POST /repos/{owner}/{repo}/stacks`), or leaves them
    /// chained where the repo has no stacked PRs, and says which. Fails if a
    /// head branch exists; an error partway names the PRs it opened and the
    /// branches it created ([`partway`]).
    fn open_stack(&mut self, repo: &Repo, prs: &[StackedPullRequest]) -> anyhow::Result<Opened>;

    /// Adds `labels` to PR `number` of `repo`, keeping the labels it has:
    /// `POST issues/{number}/labels`, since GitHub keeps a PR's labels on the
    /// issue that every PR also is.
    fn add_labels(&mut self, repo: &Repo, number: u64, labels: &[&str]) -> anyhow::Result<()>;

    /// Gives PR `number` of `repo` another `title`, another `body` or both,
    /// `None` keeping the one it has: `PATCH pulls/{number}`.
    fn edit_pull_request(
        &mut self,
        repo: &Repo,
        number: u64,
        title: Option<&str>,
        body: Option<&str>,
    ) -> anyhow::Result<()>;

    /// Comments `text` on PR `number` of `repo`: `POST
    /// issues/{number}/comments`, since every PR also is an issue.
    fn comment_on_pull_request(
        &mut self,
        repo: &Repo,
        number: u64,
        text: &str,
    ) -> anyhow::Result<()>;

    /// Closes PR `number` of `repo` without merging it, keeping its branch:
    /// `PATCH pulls/{number}` with `"state": "closed"`.
    fn close_pull_request(&mut self, repo: &Repo, number: u64) -> anyhow::Result<()>;

    /// Opens an issue on `repo` and returns its number.
    fn create_issue(&mut self, repo: &Repo, title: &str, body: &str) -> anyhow::Result<u64>;

    /// Squash merges PR `number` of `repo` if its head is still the commit
    /// `sha`: `PUT pulls/{number}/merge` with `merge_method: squash` and
    /// `sha`. Fails with [`HeadMoved`] if the head moved, with
    /// [`MergeRefused`] if GitHub refuses the merge for another reason.
    fn squash_merge(&mut self, repo: &Repo, number: u64, sha: &str) -> anyhow::Result<()>;
}

impl Setting {
    /// The setting's name, as `serde` reads it: the REST API's field name
    /// where one exists.
    pub fn name(self) -> &'static str {
        match self {
            Setting::HasWiki => "has_wiki",
            Setting::HasProjects => "has_projects",
            Setting::AllowMergeCommit => "allow_merge_commit",
            Setting::AllowSquashMerge => "allow_squash_merge",
            Setting::SquashMergeCommitTitle => "squash_merge_commit_title",
            Setting::SquashMergeCommitMessage => "squash_merge_commit_message",
            Setting::AllowRebaseMerge => "allow_rebase_merge",
            Setting::AllowUpdateBranch => "allow_update_branch",
            Setting::AllowAutoMerge => "allow_auto_merge",
            Setting::DeleteBranchOnMerge => "delete_branch_on_merge",
            Setting::DefaultWorkflowPermissions => "default_workflow_permissions",
            Setting::PrivateVulnerabilityReporting => "private_vulnerability_reporting",
            Setting::DependabotAlerts => "dependabot_alerts",
            Setting::DependabotSecurityUpdates => "dependabot_security_updates",
            Setting::SecretScanning => "secret_scanning",
            Setting::SecretScanningPushProtection => "secret_scanning_push_protection",
        }
    }
}

impl From<bool> for SettingValue {
    fn from(value: bool) -> Self {
        SettingValue::Bool(value)
    }
}

impl From<&str> for SettingValue {
    fn from(value: &str) -> Self {
        SettingValue::Text(value.to_string())
    }
}

impl fmt::Display for SettingValue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SettingValue::Bool(value) => write!(f, "{value}"),
            SettingValue::Text(value) => f.write_str(value),
        }
    }
}
