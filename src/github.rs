//! The GitHub port: the only interface to GitHub.

pub mod fake;

/// A repo of the org.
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

pub trait GitHub {
    /// Every repo of the org, archived ones included.
    fn list_repos(&self) -> anyhow::Result<Vec<Repo>>;

    /// The content of `path` on `repo`'s default branch, `None` if there is
    /// no such file.
    fn read_file(&self, repo: &Repo, path: &str) -> anyhow::Result<Option<String>>;
}
