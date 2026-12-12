//! `baseline check`: compares repos with the baseline and reports the drift.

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
