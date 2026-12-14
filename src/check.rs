//! `baseline check`: compares repos with the baseline and reports the drift.

use std::collections::BTreeMap;
use std::io::Write;

use anyhow::{Context, bail};

use crate::check_id::CheckId;
use crate::definition::{Definition, ExpectedFile};
use crate::drift::{self, Drift, RepoState};
use crate::github::{
    Commit, GitHub, NewPullRequest, Opened, PullRequest, PullRequestCommit, RefusedByPlan, Repo,
    Setting, SettingValue, StackedPullRequest, Visibility, numbered,
};
use crate::marker::{Kind, Marker, OpenReports, Scope};
use crate::release::{BASELINE_REPO, Releases};
use crate::repo_file::{RepoBaselineFile, RepoStatus};
use crate::reporter::{Action, Changes, OpenPr, RequiredChecks, Settled, UpdatePr};
use crate::summary::{HIDDEN, PRIVATE_REPO, RepoSummary, RunSummary};
use crate::{monitoring, repo_file, reporter, ruleset};

/// Shown as the layers of a repo that opts out by declaring none.
const OPTED_OUT: &str = "none (opted out)";

/// Shown as the layers of a new repo in a run for updates only.
const NOT_ADOPTED: &str = "none (new repo)";

#[derive(Debug, clap::Args)]
pub struct Options {
    /// Only check this repo.
    #[arg(long, value_name = "NAME")]
    pub repo: Option<String>,
    /// Print the drift and the reports that would be opened, without
    /// writing anything.
    #[arg(long)]
    pub dry_run: bool,
    /// Only move adopted repos to the latest release: report no drift and
    /// offer no new repo the baseline.
    #[arg(long)]
    pub updates_only: bool,
    #[command(flatten)]
    pub releases: Releases,
}

pub fn run(
    definition: &Definition,
    options: &Options,
    hide_private: bool,
    github: &mut impl GitHub,
    out: &mut impl Write,
) -> anyhow::Result<()> {
    let repos = github.list_repos()?;
    let selected: Vec<&Repo> = match &options.repo {
        Some(name) => match repos.iter().find(|repo| repo.name == *name) {
            None => bail!("--repo names no repo of the org"),
            Some(repo) if repo.archived => bail!("--repo names an archived repo"),
            Some(repo) => vec![repo],
        },
        None => repos.iter().filter(|repo| !repo.archived).collect(),
    };
    let latest = github.latest_release(BASELINE_REPO)?;
    if latest.is_none() && definition.has_callers() {
        bail!("the org's repo {BASELINE_REPO} has no release for the callers to pin");
    }
    let latest = latest.as_deref();
    let mut rows = Vec::new();
    for repo in selected {
        let hidden = hide_private && repo.visibility == Visibility::Private;
        let row = monitoring::on_repo("checking", repo, hidden, out, |mut out| {
            check_repo(definition, latest, options, github, repo, &mut out)
        });
        match row {
            Ok(row) if hidden => rows.push(RepoSummary {
                repo: PRIVATE_REPO.to_string(),
                layers: HIDDEN.to_string(),
                ..row
            }),
            Ok(row) => rows.push(row),
            Err(error) => {
                // Best effort: a failed write mustn't replace the error of the repo.
                let _ = write!(out, "{}", RunSummary(rows));
                return Err(error);
            }
        }
    }
    write!(out, "{}", RunSummary(rows))?;
    Ok(())
}

/// An adopted repo, as far as its update to the latest release goes.
struct Adopted<'a> {
    /// Its baseline file, as it stands and parsed.
    text: &'a str,
    file: &'a RepoBaselineFile,
    /// The files as the release it follows has them.
    expected: &'a [ExpectedFile],
    /// The files it has, by path.
    files: &'a BTreeMap<String, String>,
}

fn check_repo(
    definition: &Definition,
    latest: Option<&str>,
    options: &Options,
    github: &mut impl GitHub,
    repo: &Repo,
    out: &mut impl Write,
) -> anyhow::Result<RepoSummary> {
    writeln!(out, "## {}/{}\n", repo.owner, repo.name)?;
    let own_file = github.read_file(repo, repo_file::PATH)?;
    let (status, file) = match &own_file {
        Some(text) => {
            let file = match repo_file::parse(text) {
                Ok(file) => file,
                Err(problem) => return report_invalid_file(options, github, repo, &[problem], out),
            };
            if file.layers.is_empty() {
                writeln!(out, "{}, layers: {OPTED_OUT}\n", RepoStatus::Adopted)?;
                return Ok(RepoSummary {
                    repo: repo.name.clone(),
                    layers: OPTED_OUT.to_string(),
                    ..RepoSummary::default()
                });
            }
            let exists = |release: &str| options.releases.may_have(release);
            if let Some(problem) = file.release_problem(repo, exists) {
                return report_invalid_file(options, github, repo, &[problem], out);
            }
            (RepoStatus::Adopted, file)
        }
        None if options.updates_only => {
            writeln!(out, "{}, so no update to offer\n", RepoStatus::New)?;
            return Ok(RepoSummary {
                repo: repo.name.clone(),
                layers: NOT_ADOPTED.to_string(),
                ..RepoSummary::default()
            });
        }
        None => {
            let has_rust_marker = github.read_file(repo, repo_file::RUST_MARKER)?.is_some();
            let file = RepoBaselineFile {
                release: latest.map(str::to_string),
                layers: repo_file::detect_layers(has_rust_marker),
                targets: None,
                cargo_flags: None,
                archive: None,
                release_notes: None,
                additions: BTreeMap::new(),
                exceptions: Vec::new(),
            };
            (RepoStatus::New, file)
        }
    };
    let release = file.release.as_deref().or(latest);
    let released = options.releases.definition(repo, release)?;
    let definition = released.as_ref().unwrap_or(definition);
    let layers = &file.layers;
    let problems = file.layer_problems(|layer| definition.has_layer(layer));
    if status == RepoStatus::Adopted && !problems.is_empty() {
        return report_invalid_file(options, github, repo, &problems, out);
    }
    let expected = definition.render(repo, layers, release, &file.additions)?;
    let mut expected_settings = definition.settings(layers);
    let file_ids = expected.iter().map(|item| CheckId::file(&item.path));
    let setting_ids = expected_settings.keys().copied().map(CheckId::setting);
    let retired = definition.retired(layers);
    let retired_ids = retired.iter().map(|item| CheckId::file(&item.path));
    let mut standard = definition.ruleset(layers).cloned();
    let mut ruleset_items = standard.as_ref().map(ruleset::items).unwrap_or_default();
    let ruleset_ids = ruleset_items.iter().map(|(item, _)| CheckId::ruleset(item));
    let known: Vec<CheckId> = file_ids
        .chain(setting_ids)
        .chain(retired_ids)
        .chain(ruleset_ids)
        .collect();
    // Every branch ruleset besides the standard one is an item, whatever its name.
    let extra = |id: &CheckId| standard.is_some() && id.is_extra_ruleset();
    let mut problems =
        file.exception_problems(|id| known.contains(id) || extra(id) || id.is_release());
    let takes_additions = |path: &str| {
        let mut files = expected.iter();
        files.any(|file| file.path == path && file.takes_additions)
    };
    problems.extend(file.addition_problems(takes_additions));
    let settings = expected_settings.iter_mut();
    problems.extend(file.apply_expected(settings.map(|(&s, value)| (CheckId::setting(s), value))));
    let items = ruleset_items
        .iter_mut()
        .map(|(item, value)| (CheckId::ruleset(item), value));
    problems.extend(file.apply_expected(items));
    if let Some(standard) = &mut standard {
        for (item, value) in &ruleset_items {
            let check_id = CheckId::ruleset(item);
            if file.expects(&check_id) && !ruleset::set_item(standard, item, value) {
                problems.push(format!(
                    "the exception for `{check_id}` expects a value this item can't have"
                ));
            }
        }
    }
    if !problems.is_empty() {
        return report_invalid_file(options, github, repo, &problems, out);
    }
    let mut actual = RepoState::default();
    for file in &expected {
        if let Some(content) = github.read_file(repo, &file.path)? {
            actual.files.insert(file.path.clone(), content);
        }
    }
    for file in &retired {
        if let Some(content) = github.read_file(repo, &file.path)? {
            actual.files.insert(file.path.clone(), content);
        }
    }
    let adopted = own_file.as_deref().map(|text| Adopted {
        text,
        file: &file,
        expected: &expected,
        files: &actual.files,
    });
    if let (true, Some(adopted)) = (options.updates_only, &adopted) {
        writeln!(out, "{status}, layers: {}\n", layers.join(", "))?;
        let mut open_prs = github.list_open_pull_requests(repo)?;
        open_prs.retain(|pr| reporter::update_id(pr).is_some());
        let prs = inspect(github, repo, &open_prs, &BTreeMap::new(), &[], &[])?;
        offer_update(options, github, repo, adopted, latest, &prs, out)?;
        return Ok(RepoSummary {
            repo: repo.name.clone(),
            layers: layers.join(", "),
            ..RepoSummary::default()
        });
    }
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
    let (mut drifts, mut warnings) = drift::detect(&expected, &expected_settings, &actual);
    drifts.extend(drift::detect_retired(&retired, &actual));
    let mut rulesets = Vec::new();
    if let Some(standard) = &standard {
        match github.read_rulesets(repo) {
            Ok(read) => {
                rulesets = read;
                let ignored = |check_id: &CheckId| file.ignores(check_id);
                drifts.extend(drift::detect_extra_rulesets(standard, &rulesets));
                drifts.extend(drift::detect_ruleset(standard, &rulesets, ignored));
            }
            Err(error) if actual.private && error.is::<RefusedByPlan>() => {
                warnings.extend(drift::refused_ruleset(standard));
            }
            Err(error) => return Err(error.context("reading the rulesets")),
        }
    }
    let drifted: Vec<CheckId> = drifts.iter().map(Drift::check_id).collect();
    let rendered: Vec<CheckId> = expected.iter().map(|it| CheckId::file(&it.path)).collect();
    let (ignored, drifts): (Vec<Drift>, Vec<Drift>) = drifts.into_iter().partition(|drift| {
        // Deleting the old name of an ignored file would leave the repo with neither.
        let replacement = drift.replaced_by().map(CheckId::file);
        file.ignores(&drift.check_id()) || replacement.is_some_and(|id| file.ignores(&id))
    });
    warnings.retain(|warning| !file.ignores(&warning.check_id));
    // So the squash message command sends the repo's own title if it is ignored.
    expected_settings.retain(|&setting, _| !file.ignores(&CheckId::setting(setting)));
    let baseline = definition.ruleset(layers);
    let check_id = CheckId::ruleset(ruleset::REQUIRED_STATUS_CHECKS);
    let excepted = standard.as_ref().filter(|_| file.expects(&check_id));
    let files = &actual.files;
    let required = RequiredChecks::new(repo, files, &rulesets, baseline, excepted, &drifts);
    let open_prs = github.list_open_pull_requests(repo)?;
    let open_issues = github.list_open_issues(repo)?;
    let prs = open_prs
        .iter()
        .map(|pr| (Kind::PullRequest, pr.number, pr.body.as_str()));
    let baseline_file = CheckId::file(repo_file::PATH);
    let issues = open_issues
        .iter()
        // An issue about the baseline file says it is invalid, not missing.
        .filter(|issue| {
            Marker::find(&issue.body)
                .is_none_or(|marker| !marker.check_ids.contains(&baseline_file))
        })
        .map(|issue| (Kind::Issue, issue.number, issue.body.as_str()));
    let open = OpenReports::new(prs.chain(issues));

    writeln!(out, "{status}, layers: {}\n", layers.join(", "))?;
    for warning in &warnings {
        writeln!(out, "{warning}\n")?;
    }
    if !ignored.is_empty() {
        writeln!(out, "Ignored by exception:")?;
        for drift in &ignored {
            writeln!(out, "- {drift}")?;
        }
        writeln!(out)?;
    }
    let mut summary = RepoSummary {
        repo: repo.name.clone(),
        layers: layers.join(", "),
        drift_found: drifts.len(),
        ignored_by_exception: ignored.len(),
        warnings: warnings.len(),
        ..RepoSummary::default()
    };
    let plan = reporter::plan(status, drifts, &open, &definition.groups(layers)?);
    let reported = &plan.already_reported;
    let prs = inspect(github, repo, &open_prs, reported, &rendered, &drifted)?;
    let refreshes = reporter::refreshes(reported, &plan.waiting, &prs);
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
    // Refreshed drift stays counted as already reported.
    let mut new_heads: BTreeMap<u64, String> = BTreeMap::new();
    for mut refresh in refreshes {
        let number = refresh.number;
        // First: the next run wouldn't comment on a PR it finds refreshed.
        if let Some(comment) = &refresh.comment {
            if options.dry_run {
                writeln!(out, "Would comment on #{number}: {comment}\n")?;
            } else {
                github.comment_on_pull_request(repo, number, comment)?;
                writeln!(out, "Commented on #{number}: {comment}\n")?;
            }
        }
        if options.dry_run {
            writeln!(out, "Would refresh #{number}: {refresh}\n")?;
        } else {
            // Bottom first: a refresh of the PR below is written already.
            if let Some(head) = refresh.below.and_then(|below| new_heads.get(&below)) {
                refresh.update.merged = Some(head.clone());
            }
            new_heads.insert(number, github.update_branch(repo, &refresh.update)?);
            writeln!(out, "Refreshed #{number}: {refresh}\n")?;
        }
    }
    let waiting = &plan.waiting;
    for rewording in reporter::rewordings(reported, waiting, &drifted, &prs, &required) {
        if options.dry_run {
            writeln!(out, "Would update {rewording}\n")?;
        } else {
            let (title, body) = (rewording.title.as_deref(), rewording.body.as_deref());
            github.edit_pull_request(repo, rewording.number, title, body)?;
            writeln!(out, "Updated {rewording}\n")?;
        }
    }
    for closing in reporter::closings(&prs) {
        let number = closing.number;
        if options.dry_run {
            writeln!(out, "Would close #{number}: {closing}\n")?;
        } else {
            github.comment_on_pull_request(repo, number, &closing.comment)?;
            github.close_pull_request(repo, number)?;
            writeln!(out, "Closed #{number}: {closing}\n")?;
        }
    }
    for action in plan.actions {
        if options.dry_run {
            writeln!(out, "Would open {action}\n")?;
        } else {
            let opened = execute(github, repo, &action, &expected_settings, &file, &required)?;
            let listed = numbered(&opened.numbers);
            writeln!(out, "Opened {listed}: {action}\n")?;
            if opened.chained {
                writeln!(
                    out,
                    "Warning: {listed} opened chained, without a native stack: GitHub answered \
                     404 to linking them, so the repo seems to have no stacked PRs\n"
                )?;
                summary.warnings += 1;
            }
        }
        summary.newly_reported += action.drift_count();
    }
    if let Some(adopted) = &adopted {
        offer_update(options, github, repo, adopted, latest, &prs, out)?;
    }
    Ok(summary)
}

/// Opens the PR that moves `repo` to the `latest` release, unless it is on it,
/// has that PR already (among `prs`) or ignores that release. Closes the
/// update PRs that one replaces; one someone else committed to holds it back.
fn offer_update(
    options: &Options,
    github: &mut impl GitHub,
    repo: &Repo,
    adopted: &Adopted,
    latest: Option<&str>,
    prs: &[OpenPr],
    out: &mut impl Write,
) -> anyhow::Result<()> {
    let Adopted {
        text,
        file,
        expected,
        files,
    } = adopted;
    let (Some(from), Some(to)) = (file.release.as_deref(), latest) else {
        return Ok(());
    };
    if !reporter::is_outdated(from, to) {
        return Ok(());
    }
    let Some(newest) = options.releases.definition(repo, Some(to))? else {
        return Ok(());
    };
    let new = newest.render(repo, &file.layers, Some(to), &file.additions)?;
    let update = UpdatePr::new((from, expected), (to, &new), text, files)
        .with_context(|| format!("raising the release in {}", repo_file::PATH))?;
    if file.ignores(&update.check_id()) {
        writeln!(out, "Ignored by exception: {update}\n")?;
        return Ok(());
    }
    let mut current = None;
    let mut others = Vec::new();
    // Not a fork's: anyone could open one that looks like the check's.
    for pr in prs.iter().filter(|pr| !pr.pull_request.from_fork) {
        match reporter::update_id(pr.pull_request) {
            Some(id) if id == update.check_id() && makes(github, repo, pr, &update)? => {
                current = Some(pr.pull_request.number);
            }
            Some(_) => others.push(pr),
            None => {}
        }
    }
    let touched = others.iter().find(|pr| pr.untouched_head.is_none());
    if let Some(number) = current {
        writeln!(out, "Already open as #{number}: {update}\n")?;
    } else if let Some(touched) = touched {
        let number = touched.pull_request.number;
        writeln!(
            out,
            "Waits for #{number}, which someone else committed to: {update}\n"
        )?;
        return Ok(());
    } else if options.dry_run {
        writeln!(out, "Would open {update}\n")?;
    } else {
        let number = open_update(github, repo, &update)?;
        writeln!(out, "Opened #{number}: {update}\n")?;
        current = Some(number);
    }
    // Last, so that a run failing before leaves one of them open.
    for pr in others.iter().filter(|pr| pr.untouched_head.is_some()) {
        let number = pr.pull_request.number;
        match current {
            Some(update) if !options.dry_run => {
                supersede(github, repo, pr.pull_request, update)?;
                writeln!(out, "Closed #{number}: superseded by #{update}\n")?;
            }
            _ => writeln!(
                out,
                "Would close #{number}: superseded by the update above\n"
            )?,
        }
    }
    Ok(())
}

/// Opens the PR of `update` and returns its number.
fn open_update(github: &mut impl GitHub, repo: &Repo, update: &UpdatePr) -> anyhow::Result<u64> {
    let branch = free_branch(github, repo, &update.branch())?;
    let pull_request = update.pull_request(branch);
    let opened = open_pr(github, repo, &pull_request, &update.commit(), &[])?;
    label(github, repo, &opened)?;
    Ok(opened.numbers[0])
}

/// Whether the update PR `pr` still makes `update`, so it can be merged and
/// moves every caller. Once someone else committed to it, that is up to them.
fn makes(
    github: &impl GitHub,
    repo: &Repo,
    pr: &OpenPr,
    update: &UpdatePr,
) -> anyhow::Result<bool> {
    let Some(head) = &pr.untouched_head else {
        return Ok(true);
    };
    for (path, content) in update.commit().files {
        if github.read_file_at(repo, head, &path)? != Some(content) {
            return Ok(false);
        }
    }
    Ok(true)
}

/// Closes the update PR `pr`, naming `update`, the number of the newer one.
fn supersede(
    github: &mut impl GitHub,
    repo: &Repo,
    pr: &PullRequest,
    update: u64,
) -> anyhow::Result<()> {
    let comment = format!(
        "Superseded by #{update}. The check closes this PR and keeps its branch `{}`, \
         which you can delete.",
        pr.head
    );
    github.comment_on_pull_request(repo, pr.number, &comment)?;
    github.close_pull_request(repo, pr.number)
}

/// The `open_prs` of `repo` as refreshing and closing need them. Of each of the
/// check's not from a fork, it lists the commits, since one stacked on a
/// PR to refresh must be untouched too. If all are the check's own and the
/// PR reports drift (`reported`, by number), it reads the files the drift's
/// fix writes or deletes at the head, the last commit listed. It also reads
/// the PR's files that aren't `drifted`, there and on the default branch,
/// whether the baseline still has them (`rendered`) or not. Then it finds
/// what the PR lacks of the one it is stacked on.
fn inspect<'a>(
    github: &impl GitHub,
    repo: &Repo,
    open_prs: &'a [PullRequest],
    reported: &BTreeMap<u64, Vec<Drift>>,
    rendered: &[CheckId],
    drifted: &[CheckId],
) -> anyhow::Result<Vec<OpenPr<'a>>> {
    let mut prs = Vec::new();
    for pull_request in open_prs {
        let marker = Marker::find(&pull_request.body);
        let scope = marker.as_ref().map(|marker| marker.scope);
        let mut pr = OpenPr {
            pull_request,
            bundle: scope == Some(Scope::Bundle),
            untouched_head: None,
            files: BTreeMap::new(),
            settled: BTreeMap::new(),
            nothing_left: false,
            lacked: None,
        };
        if scope.is_some() && !pull_request.from_fork {
            let commits = github.list_pull_request_commits(repo, pull_request.number)?;
            if commits.iter().all(PullRequestCommit::is_the_checks) {
                pr.untouched_head = commits.last().map(|commit| commit.sha.clone());
            }
        }
        if let (Some(head), Some(marker)) = (&pr.untouched_head, &marker) {
            for id in marker.check_ids.iter().filter(|id| !drifted.contains(id)) {
                if let Some(path) = id.path() {
                    let content = github.read_file(repo, path)?;
                    let in_baseline = rendered.contains(id);
                    let settled = Settled {
                        content,
                        in_baseline,
                    };
                    pr.settled.insert(path.to_string(), settled);
                }
            }
            let all_settled = pr.settled.len() == marker.check_ids.len();
            pr.nothing_left = all_settled && !pr.settled.is_empty();
            let drifts = reported.get(&pull_request.number);
            let fixed = drifts.map(|drifts| reporter::paths(drifts));
            for path in fixed
                .into_iter()
                .flatten()
                .chain(pr.settled.keys().cloned())
            {
                if let Some(content) = github.read_file_at(repo, head, &path)? {
                    pr.files.insert(path, content);
                }
            }
        }
        prs.push(pr);
    }
    for index in 0..prs.len() {
        let below = prs.iter().find(|below| prs[index].is_on(below));
        let below = below.and_then(|below| below.untouched_head.clone());
        if let (Some(head), Some(below)) = (prs[index].untouched_head.clone(), below) {
            let pr = &mut prs[index];
            pr.lacked = lacked(github, repo, &head, &below, &mut pr.files)?;
        }
    }
    Ok(prs)
}

/// What commit `head` of `repo` lacks of commit `below`, `None` if it has
/// that commit. Adds the files at `head` it would change to `files`.
fn lacked(
    github: &impl GitHub,
    repo: &Repo,
    head: &str,
    below: &str,
    files: &mut BTreeMap<String, String>,
) -> anyhow::Result<Option<Changes>> {
    let Some(paths) = github.changes_lacked(repo, head, below)? else {
        return Ok(None);
    };
    let mut changes = Changes::new();
    for path in paths {
        let content = github.read_file_at(repo, below, &path)?;
        let current = github.read_file_at(repo, head, &path)?;
        if content != current {
            changes.insert(path.clone(), content);
        }
        files.extend(current.map(|current| (path, current)));
    }
    Ok(Some(changes))
}

/// Reports the `problems` of `repo`'s baseline file in an issue of its own, unless one
/// is open. Checks nothing else: without a valid file, which items apply is unknown.
fn report_invalid_file(
    options: &Options,
    github: &mut impl GitHub,
    repo: &Repo,
    problems: &[String],
    out: &mut impl Write,
) -> anyhow::Result<RepoSummary> {
    writeln!(out, "Invalid baseline file:")?;
    for problem in problems {
        writeln!(out, "- {problem}")?;
    }
    writeln!(out)?;
    let mut summary = RepoSummary {
        repo: repo.name.clone(),
        layers: "invalid baseline file".to_string(),
        drift_found: 1,
        ..RepoSummary::default()
    };
    if options.updates_only {
        return Ok(summary);
    }
    let check_id = CheckId::file(repo_file::PATH);
    let item = format!("{check_id} (invalid)");
    // Only an issue: a new repo's bundle PR also carries the file's check id.
    let issues = github.list_open_issues(repo)?;
    let open = OpenReports::new(
        issues
            .iter()
            .map(|issue| (Kind::Issue, issue.number, issue.body.as_str())),
    );
    if let Some(number) = open.covering(&check_id) {
        writeln!(out, "Already reported in #{number}:\n- {item}\n")?;
        summary.already_reported = 1;
        return Ok(summary);
    }
    let issue = reporter::InvalidFileIssue { problems };
    if options.dry_run {
        writeln!(out, "Would open issue for {item}\n")?;
    } else {
        let number = github.create_issue(repo, &issue.title(), &issue.body(repo))?;
        writeln!(out, "Opened #{number}: issue for {item}\n")?;
    }
    summary.newly_reported = 1;
    Ok(summary)
}

/// Opens the PR, PRs or issue `action` asks for. Each PR gets the
/// [`reporter::PR_LABEL`].
fn execute(
    github: &mut impl GitHub,
    repo: &Repo,
    action: &Action,
    expected_settings: &BTreeMap<Setting, SettingValue>,
    file: &RepoBaselineFile,
    required: &RequiredChecks,
) -> anyhow::Result<Opened> {
    let prs = match action {
        Action::OpenBundlePr(bundle) => {
            let branch = free_branch(github, repo, reporter::BUNDLE_BRANCH)?;
            let pr = bundle.pull_request(branch, required);
            open_pr(github, repo, &pr, &bundle.commit(), &bundle.deleted())?
        }
        Action::OpenPr(pr) => {
            let branch = free_branch(github, repo, &pr.branch())?;
            let pull_request = pr.pull_request(branch, required);
            open_pr(github, repo, &pull_request, &pr.commit(), &pr.deleted())?
        }
        Action::OpenBundleIssue(bundle) => {
            let body = bundle.body(repo, expected_settings);
            let number = github.create_issue(repo, reporter::BUNDLE_ISSUE_TITLE, &body)?;
            return Ok(Opened::one(number));
        }
        Action::OpenIssue(issue) => {
            let body = issue.body(repo, expected_settings, file);
            let number = github.create_issue(repo, &issue.title(), &body)?;
            return Ok(Opened::one(number));
        }
        Action::OpenStack(prs) => {
            let mut stack = Vec::new();
            for pr in prs {
                let branch = free_branch(github, repo, &pr.branch())?;
                stack.push(StackedPullRequest {
                    pull_request: pr.pull_request(branch, required),
                    commit: pr.commit(),
                    deleted: pr.deleted(),
                });
            }
            github.open_stack(repo, &stack)?
        }
    };
    label(github, repo, &prs)?;
    Ok(prs)
}

/// Gives each of the opened `prs` the [`reporter::PR_LABEL`].
fn label(github: &mut impl GitHub, repo: &Repo, prs: &Opened) -> anyhow::Result<()> {
    for &number in &prs.numbers {
        let labeled = github.add_labels(repo, number, &[reporter::PR_LABEL]);
        labeled.with_context(|| {
            let opened = numbered(&prs.numbers);
            let chained = if prs.chained {
                " chained, without a native stack"
            } else {
                ""
            };
            format!(
                "opened {opened}{chained}, but labeling failed; add `{}` by hand",
                reporter::PR_LABEL
            )
        })?;
    }
    Ok(())
}

/// Opens `pr` from its new branch, which holds `commit` without `deleted`.
/// If only the PR fails, the error names the branch: the check never deletes
/// one.
fn open_pr(
    github: &mut impl GitHub,
    repo: &Repo,
    pr: &NewPullRequest,
    commit: &Commit,
    deleted: &[String],
) -> anyhow::Result<Opened> {
    let branch = &pr.head;
    github.create_branch_deleting(repo, branch, commit, deleted)?;
    let number = github.open_pull_request(repo, pr).with_context(|| {
        format!("created the branch `{branch}`, but opening its PR failed; delete the branch")
    })?;
    Ok(Opened::one(number))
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
