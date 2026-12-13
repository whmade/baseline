//! `baseline`: keeps every repo of an org in line with the baseline.

mod check;
mod check_id;
mod definition;
mod drift;
pub mod github;
mod marker;
mod merger;
pub mod monitoring;
mod release;
mod repo_file;
mod reporter;
mod ruleset;
mod setting;
mod summary;

use std::io::Write;
use std::path::PathBuf;

use clap::{Parser, Subcommand};

use crate::definition::Definition;
use crate::github::GitHub;

#[derive(Debug, Parser)]
#[command(version, about)]
pub struct Cli {
    /// Directory holding the baseline definition (`layers/<layer>/...`).
    #[arg(long, global = true, default_value = ".")]
    pub definition: PathBuf,
    /// Show private repos without their names and details, for a run whose
    /// output is public.
    #[arg(long, global = true)]
    pub hide_private: bool,
    #[command(subcommand)]
    pub command: Command,
}

#[derive(Debug, Subcommand)]
pub enum Command {
    /// Compare repos with the baseline and report the drift.
    Check(check::Options),
    /// Merge the update PRs whose required checks passed: Dependabot's and the
    /// check's, which move a repo to another release of the baseline.
    Automerge(merger::Options),
}

impl Cli {
    /// Whether the run must leave GitHub as it is.
    pub fn dry_run(&self) -> bool {
        match &self.command {
            Command::Check(options) => options.dry_run,
            Command::Automerge(options) => options.dry_run,
        }
    }
}

/// Runs `cli` against the org behind `github`, writing everything the user
/// sees to `out`.
pub fn run(cli: Cli, github: &mut impl GitHub, out: &mut impl Write) -> anyhow::Result<()> {
    match cli.command {
        Command::Check(options) => {
            let definition = Definition::load(&cli.definition)?;
            check::run(&definition, &options, cli.hide_private, github, out)
        }
        Command::Automerge(options) => {
            let definition = Definition::load(&cli.definition)?;
            merger::run(&definition, &options, cli.hide_private, github, out)
        }
    }
}

#[cfg(test)]
mod tests {
    use clap::Parser;

    use super::Cli;

    #[test]
    fn only_a_run_with_dry_run_is_a_dry_run() {
        let dry_run = |args: &[&str]| Cli::parse_from(args).dry_run();

        assert!(dry_run(&["baseline", "check", "--dry-run"]));
        assert!(dry_run(&["baseline", "check", "--repo", "x", "--dry-run"]));
        assert!(dry_run(&["baseline", "automerge", "--dry-run"]));
        assert!(!dry_run(&["baseline", "check", "--releases", "x"]));
        assert!(!dry_run(&["baseline", "automerge", "--releases", "x"]));
    }

    #[test]
    fn a_run_that_writes_needs_the_releases() {
        for command in ["check", "automerge"] {
            let error = Cli::try_parse_from(["baseline", command]).expect_err("parsing fails");

            assert!(error.to_string().contains("--releases <DIR>"), "{error}");
        }
    }
}
