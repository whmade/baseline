//! `baseline`: keeps every repo of an org in line with the baseline.

mod check;
mod check_id;
mod definition;
mod drift;
pub mod github;
mod marker;
mod merger;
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
    #[command(subcommand)]
    pub command: Command,
}

#[derive(Debug, Subcommand)]
pub enum Command {
    /// Compare repos with the baseline and report the drift.
    Check(check::Options),
    /// Merge green Dependabot PRs (so far: show the checks each repo
    /// requires).
    Automerge(merger::Options),
}

/// Runs `cli` against the org behind `github`, writing everything the user
/// sees to `out`.
pub fn run(cli: Cli, github: &mut impl GitHub, out: &mut impl Write) -> anyhow::Result<()> {
    match cli.command {
        Command::Check(options) => {
            let definition = Definition::load(&cli.definition)?;
            check::run(&definition, &options, github, out)
        }
        Command::Automerge(options) => {
            let definition = Definition::load(&cli.definition)?;
            merger::run(&definition, &options, github, out)
        }
    }
}
