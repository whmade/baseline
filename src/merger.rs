//! Merger: selects green Dependabot PRs and decides which to merge. So far
//! it shows the checks each repo requires.

use std::io::Write;

use anyhow::Context;

use crate::check_id::CheckId;
use crate::definition::Definition;
use crate::github::{GitHub, Repo};
use crate::repo_file::{self, RepoBaselineFile};
use crate::ruleset::{self, REQUIRED_STATUS_CHECKS};

#[derive(Debug, clap::Args)]
pub struct Options {}

pub fn run(
    definition: &Definition,
    _options: &Options,
    github: &mut impl GitHub,
    out: &mut impl Write,
) -> anyhow::Result<()> {
    for repo in github.list_repos()?.iter().filter(|repo| !repo.archived) {
        merge_repo(definition, github, repo, out)
            .with_context(|| format!("merging the PRs of {}/{}", repo.owner, repo.name))?;
    }
    Ok(())
}

/// Shows the checks `repo` requires.
fn merge_repo(
    definition: &Definition,
    github: &impl GitHub,
    repo: &Repo,
    out: &mut impl Write,
) -> anyhow::Result<()> {
    writeln!(out, "## {}/{}\n", repo.owner, repo.name)?;
    let required = match required_checks(definition, github, repo)? {
        None => "unknown, the baseline file is invalid".to_string(),
        Some(checks) if checks.is_empty() => "none".to_string(),
        Some(checks) => checks.join(", "),
    };
    writeln!(out, "Required checks: {required}\n")?;
    Ok(())
}

/// The names of the checks a PR of `repo` must pass, `None` if its
/// baseline file is invalid: the required status checks of the standard
/// ruleset of its layers, or the ones its exception for them expects. A
/// repo that ignores them requires none.
fn required_checks(
    definition: &Definition,
    github: &impl GitHub,
    repo: &Repo,
) -> anyhow::Result<Option<Vec<String>>> {
    let file = match github.read_file(repo, repo_file::PATH)? {
        Some(text) => {
            let Ok(file) = repo_file::parse(&text) else {
                return Ok(None);
            };
            let layer_problems = file.layer_problems(|layer| definition.has_layer(layer));
            // An unknown check id can't loosen the required checks.
            let exception_problems = file.exception_problems(|_| true);
            if !layer_problems.is_empty() || !exception_problems.is_empty() {
                return Ok(None);
            }
            file
        }
        None => {
            let has_rust_marker = github.read_file(repo, repo_file::RUST_MARKER)?.is_some();
            RepoBaselineFile {
                layers: repo_file::detect_layers(has_rust_marker),
                exceptions: Vec::new(),
            }
        }
    };
    let check_id = CheckId::ruleset(REQUIRED_STATUS_CHECKS);
    let Some(mut standard) = definition.ruleset(&file.layers).cloned() else {
        return Ok(Some(Vec::new()));
    };
    let checks = ruleset::item(&standard, REQUIRED_STATUS_CHECKS);
    let Some(mut checks) = checks.filter(|_| !file.ignores(&check_id)) else {
        return Ok(Some(Vec::new()));
    };
    // As in the check, a value the item can't have makes the file invalid.
    if !file.apply_expected([(check_id, &mut checks)]).is_empty()
        || !ruleset::set_item(&mut standard, REQUIRED_STATUS_CHECKS, &checks)
    {
        return Ok(None);
    }
    Ok(serde_json::from_value(checks).ok())
}
