//! Run summary: one row of counts per repo, printed as a Markdown table.

use std::fmt;

/// Stands for the name of a repo whose row must not identify it.
pub const PRIVATE_REPO: &str = "private repo";

/// Stands for the details of such a repo.
pub const HIDDEN: &str = "hidden";

#[derive(Default)]
pub struct RepoSummary {
    pub repo: String,
    /// The layers column: the active layers, or why the repo has none.
    pub layers: String,
    pub drift_found: usize,
    pub newly_reported: usize,
    pub already_reported: usize,
    pub ignored_by_exception: usize,
    pub warnings: usize,
}

pub struct RunSummary(pub Vec<RepoSummary>);

impl fmt::Display for RunSummary {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        writeln!(f, "## Summary\n")?;
        writeln!(
            f,
            "| repo | layers | drift found | newly reported | already reported | ignored by exception | warnings |"
        )?;
        writeln!(f, "| --- | --- | ---: | ---: | ---: | ---: | ---: |")?;
        for row in &self.0 {
            writeln!(
                f,
                "| {} | {} | {} | {} | {} | {} | {} |",
                row.repo,
                row.layers,
                row.drift_found,
                row.newly_reported,
                row.already_reported,
                row.ignored_by_exception,
                row.warnings,
            )?;
        }
        Ok(())
    }
}
