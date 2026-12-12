//! `baseline`: keeps every repo of an org in line with the baseline.

mod check;

use std::path::PathBuf;

use clap::{Parser, Subcommand};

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
    /// Merge green Dependabot PRs (not implemented yet).
    Automerge,
}
