//! A stateful in memory org implementing the GitHub port, for tests.

use std::collections::BTreeMap;

use anyhow::Context;

use super::{GitHub, Repo, Visibility};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FakeOrg {
    owner: String,
    repos: BTreeMap<String, FakeRepo>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FakeRepo {
    name: String,
    visibility: Visibility,
    archived: bool,
    /// Files on the default branch, by path.
    files: BTreeMap<String, String>,
}

impl FakeOrg {
    pub fn new(owner: &str) -> Self {
        Self {
            owner: owner.to_string(),
            repos: BTreeMap::new(),
        }
    }

    pub fn with_repo(mut self, repo: FakeRepo) -> Self {
        self.repos.insert(repo.name.clone(), repo);
        self
    }

    fn repo(&self, repo: &Repo) -> anyhow::Result<&FakeRepo> {
        self.repos
            .get(&repo.name)
            .with_context(|| format!("no repo {} in the fake org", repo.name))
    }
}

impl FakeRepo {
    /// A public, not archived repo with no files.
    pub fn new(name: &str) -> Self {
        Self {
            name: name.to_string(),
            visibility: Visibility::Public,
            archived: false,
            files: BTreeMap::new(),
        }
    }

    pub fn with_file(mut self, path: &str, content: &str) -> Self {
        self.files.insert(path.to_string(), content.to_string());
        self
    }

    pub fn private(mut self) -> Self {
        self.visibility = Visibility::Private;
        self
    }

    pub fn archived(mut self) -> Self {
        self.archived = true;
        self
    }
}

impl GitHub for FakeOrg {
    fn list_repos(&self) -> anyhow::Result<Vec<Repo>> {
        Ok(self
            .repos
            .values()
            .map(|repo| Repo {
                owner: self.owner.clone(),
                name: repo.name.clone(),
                visibility: repo.visibility,
                archived: repo.archived,
            })
            .collect())
    }

    fn read_file(&self, repo: &Repo, path: &str) -> anyhow::Result<Option<String>> {
        Ok(self.repo(repo)?.files.get(path).cloned())
    }
}
