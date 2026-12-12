//! `baseline check`: compares repos with the baseline and reports the drift.

use std::io::Write;

use crate::github::{GitHub, Repo};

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

pub fn run(github: &mut impl GitHub, out: &mut impl Write) -> anyhow::Result<()> {
    let repos = github.list_repos()?;
    let selected = repos.iter().filter(|repo| !repo.archived);
    for repo in selected {
        check_repo(repo, out)?;
    }
    Ok(())
}

fn check_repo(repo: &Repo, out: &mut impl Write) -> anyhow::Result<()> {
    writeln!(out, "## {}/{}\n", repo.owner, repo.name)?;
    Ok(())
}
