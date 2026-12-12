//! The GitHub port: the only interface to GitHub.

pub mod fake;

use std::collections::BTreeMap;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Repo {
    pub owner: String,
    pub name: String,
    pub visibility: Visibility,
    pub archived: bool,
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
}

/// A PR to open into a repo's default branch.
pub struct NewPullRequest {
    /// The branch it merges from.
    pub head: String,
    pub title: String,
    pub body: String,
}

/// One commit, given as the files it writes.
pub struct Commit {
    pub message: String,
    /// Each file's new content, by path.
    pub files: BTreeMap<String, String>,
}

pub trait GitHub {
    /// Every repo of the org, archived ones included.
    fn list_repos(&self) -> anyhow::Result<Vec<Repo>>;

    /// The content of `path` on `repo`'s default branch, `None` if there is
    /// no such file.
    fn read_file(&self, repo: &Repo, path: &str) -> anyhow::Result<Option<String>>;

    /// Every open PR of `repo`.
    fn list_open_pull_requests(&self, repo: &Repo) -> anyhow::Result<Vec<PullRequest>>;

    /// Whether `repo` has a branch called `name`.
    fn branch_exists(&self, repo: &Repo, name: &str) -> anyhow::Result<bool>;

    /// Creates the branch `name` from the head of `repo`'s default branch,
    /// plus `commit` on top. Fails if the branch exists, so it never moves
    /// an existing branch.
    fn create_branch(&mut self, repo: &Repo, name: &str, commit: &Commit) -> anyhow::Result<()>;

    /// Opens `pr` into `repo`'s default branch and returns its number.
    fn open_pull_request(&mut self, repo: &Repo, pr: &NewPullRequest) -> anyhow::Result<u64>;
}
