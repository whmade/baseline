//! `baseline check`: compares repos with the baseline and reports the drift.

use std::io::Write;

use anyhow::Context;

use crate::definition::Definition;
use crate::drift::{self, RepoState};
use crate::github::{GitHub, Repo};
use crate::repo_file::{self, RepoStatus};

#[derive(Debug, clap::Args)]
pub struct Options {
    /// Only check this repo.
    #[arg(long, value_name = "NAME")]
    pub repo: Option<String>,
    /// Print the drift and the reports that would be opened, without
    /// writing anything.
    #[arg(long)]
    pub dry_run: bool,
}

pub fn run(
    definition: &Definition,
    github: &mut impl GitHub,
    out: &mut impl Write,
) -> anyhow::Result<()> {
    let repos = github.list_repos()?;
    let selected = repos.iter().filter(|repo| !repo.archived);
    for repo in selected {
        check_repo(definition, github, repo, out)
            .with_context(|| format!("checking {}/{}", repo.owner, repo.name))?;
    }
    Ok(())
}

fn check_repo(
    definition: &Definition,
    github: &mut impl GitHub,
    repo: &Repo,
    out: &mut impl Write,
) -> anyhow::Result<()> {
    let (status, layers) = match github.read_file(repo, repo_file::PATH)? {
        Some(text) => (RepoStatus::Adopted, repo_file::parse(&text)?.layers),
        None => {
            let has_rust_marker = github.read_file(repo, repo_file::RUST_MARKER)?.is_some();
            (RepoStatus::New, repo_file::detect_layers(has_rust_marker))
        }
    };
    let expected = definition.render(&layers)?;
    let mut actual = RepoState::default();
    for file in &expected {
        if let Some(content) = github.read_file(repo, &file.path)? {
            actual.files.insert(file.path.clone(), content);
        }
    }
    let drifts = drift::detect(&expected, &actual);

    writeln!(out, "## {}/{}\n", repo.owner, repo.name)?;
    writeln!(out, "{status}, layers: {}\n", layers.join(", "))?;
    for drift in drifts {
        writeln!(out, "- {drift}")?;
    }
    Ok(())
}
