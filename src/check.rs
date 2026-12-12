//! `baseline check`: compares repos with the baseline and reports the drift.

use std::collections::BTreeMap;
use std::io::Write;

use anyhow::{Context, bail};

use crate::check_id::CheckId;
use crate::definition::Definition;
use crate::drift::{self, Drift, RepoState};
use crate::github::{GitHub, RefusedByPlan, Repo, Setting, SettingValue, Visibility};
use crate::marker::{Kind, OpenReports};
use crate::repo_file::RepoStatus;
use crate::reporter::Action;
use crate::summary::{RepoSummary, RunSummary};
use crate::{repo_file, reporter};

/// The org's repo holding the reusable workflows; callers pin one of its
/// releases.
const BASELINE_REPO: &str = "baseline";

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
    options: &Options,
    github: &mut impl GitHub,
    out: &mut impl Write,
) -> anyhow::Result<()> {
    let repos = github.list_repos()?;
    let selected: Vec<&Repo> = match &options.repo {
        Some(name) => match repos.iter().find(|repo| repo.name == *name) {
            None => bail!("the org has no repo {name}"),
            Some(repo) if repo.archived => bail!("the repo {name} is archived"),
            Some(repo) => vec![repo],
        },
        None => repos.iter().filter(|repo| !repo.archived).collect(),
    };
    let baseline_release = github.latest_release(BASELINE_REPO)?;
    if baseline_release.is_none() && definition.has_callers() {
        bail!("the org's repo {BASELINE_REPO} has no release for the callers to pin");
    }
    let mut rows = Vec::new();
    for repo in selected {
        rows.push(
            check_repo(
                definition,
                baseline_release.as_deref(),
                options,
                github,
                repo,
                out,
            )
            .with_context(|| format!("checking {}/{}", repo.owner, repo.name))?,
        );
    }
    write!(out, "{}", RunSummary(rows))?;
    Ok(())
}

fn check_repo(
    definition: &Definition,
    baseline_release: Option<&str>,
    options: &Options,
    github: &mut impl GitHub,
    repo: &Repo,
    out: &mut impl Write,
) -> anyhow::Result<RepoSummary> {
    let (status, layers) = match github.read_file(repo, repo_file::PATH)? {
        Some(text) => (RepoStatus::Adopted, repo_file::parse(&text)?.layers),
        None => {
            let has_rust_marker = github.read_file(repo, repo_file::RUST_MARKER)?.is_some();
            (RepoStatus::New, repo_file::detect_layers(has_rust_marker))
        }
    };
    let expected = definition.render(repo, &layers, baseline_release)?;
    let mut actual = RepoState::default();
    for file in &expected {
        if let Some(content) = github.read_file(repo, &file.path)? {
            actual.files.insert(file.path.clone(), content);
        }
    }
    let expected_settings = definition.settings(&layers);
    actual.private = repo.visibility == Visibility::Private;
    for &setting in expected_settings.keys() {
        match github.read_setting(repo, setting) {
            Ok(value) => {
                actual.settings.insert(setting, value);
            }
            Err(error) if actual.private && error.is::<RefusedByPlan>() => {
                actual.refused.insert(setting);
            }
            Err(error) => {
                return Err(error.context(format!("reading {}", CheckId::setting(setting))));
            }
        }
    }
    let (drifts, warnings) = drift::detect(&expected, &expected_settings, &actual);
    let open_prs = github.list_open_pull_requests(repo)?;
    let open_issues = github.list_open_issues(repo)?;
    let prs = open_prs
        .iter()
        .map(|pr| (Kind::PullRequest, pr.number, pr.body.as_str()));
    let issues = open_issues
        .iter()
        .map(|issue| (Kind::Issue, issue.number, issue.body.as_str()));
    let open = OpenReports::new(prs.chain(issues));

    writeln!(out, "## {}/{}\n", repo.owner, repo.name)?;
    writeln!(out, "{status}, layers: {}\n", layers.join(", "))?;
    for warning in &warnings {
        writeln!(out, "{warning}\n")?;
    }
    let mut summary = RepoSummary {
        repo: repo.name.clone(),
        layers,
        drift_found: drifts.len(),
        warnings: warnings.len(),
        ..RepoSummary::default()
    };
    let plan = reporter::plan(status, drifts, &open);
    for (number, drifts) in &plan.already_reported {
        writeln!(out, "Already reported in #{number}:")?;
        for drift in drifts {
            writeln!(out, "- {drift}")?;
        }
        writeln!(out)?;
        summary.already_reported += drifts.len();
    }
    for (number, drifts) in &plan.waiting {
        // Only the bundle issue holds back settings, and an issue can't be merged.
        let until = if drifts.iter().all(Drift::is_setting) {
            "closed"
        } else {
            "merged or closed"
        };
        writeln!(out, "Waits for #{number} to be {until}:")?;
        for drift in drifts {
            writeln!(out, "- {drift}")?;
        }
        writeln!(out)?;
    }
    for action in plan.actions {
        if options.dry_run {
            writeln!(out, "Would open {action}\n")?;
        } else {
            let number = execute(github, repo, &action, &expected_settings)?;
            writeln!(out, "Opened #{number}: {action}\n")?;
        }
        summary.newly_reported += action.drift_count();
    }
    Ok(summary)
}

/// Opens the PR or issue `action` asks for and returns its number.
fn execute(
    github: &mut impl GitHub,
    repo: &Repo,
    action: &Action,
    expected_settings: &BTreeMap<Setting, SettingValue>,
) -> anyhow::Result<u64> {
    match action {
        Action::OpenBundlePr(bundle) => {
            let branch = free_branch(github, repo, reporter::BUNDLE_BRANCH)?;
            github.create_branch(repo, &branch, &bundle.commit())?;
            github.open_pull_request(repo, &bundle.pull_request(branch))
        }
        Action::OpenPr(pr) => {
            let branch = free_branch(github, repo, &pr.branch())?;
            github.create_branch(repo, &branch, &pr.commit())?;
            github.open_pull_request(repo, &pr.pull_request(branch))
        }
        Action::OpenBundleIssue(bundle) => {
            let body = bundle.body(repo, expected_settings);
            github.create_issue(repo, reporter::BUNDLE_ISSUE_TITLE, &body)
        }
        Action::OpenIssue(issue) => {
            let body = issue.body(repo, expected_settings);
            github.create_issue(repo, &issue.title(), &body)
        }
    }
}

/// `name`, or `name-2`, `name-3`, ... if taken: the branch of an earlier,
/// closed report stays, and the check never moves or deletes a branch.
fn free_branch(github: &impl GitHub, repo: &Repo, name: &str) -> anyhow::Result<String> {
    let mut candidate = name.to_string();
    for suffix in 2.. {
        if !github.branch_exists(repo, &candidate)? {
            break;
        }
        candidate = format!("{name}-{suffix}");
    }
    Ok(candidate)
}
