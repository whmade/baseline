//! Reporter: turns drift items into actions and renders their text.

use std::collections::BTreeMap;
use std::{fmt, slice};

use crate::check_id::CheckId;
use crate::definition::FileGroup;
use crate::drift::Drift;
use crate::github::{Commit, NewPullRequest, Repo, Setting, SettingValue};
use crate::marker::{Kind, Marker, OpenReports, Scope};
use crate::repo_file::{self, RepoBaselineFile, RepoStatus};
use crate::ruleset;

mod refresh;
mod renamed;
mod update;
mod wording;

pub use refresh::{Changes, OpenPr, Settled, closings, paths, refreshes};
pub use renamed::RequiredChecks;
pub use update::{UpdatePr, is_outdated, update_id};
pub use wording::rewordings;

const BUNDLE_PR_TITLE: &str = "Adopt the baseline";

/// The branch a bundle PR comes from.
pub const BUNDLE_BRANCH: &str = "baseline/adopt";

pub const BUNDLE_ISSUE_TITLE: &str = "Adopt the baseline settings";

/// The label every PR the check opens carries, as Dependabot's do: the news
/// fragment check accepts it instead of a fragment.
pub const PR_LABEL: &str = "no-news-fragment-needed";

#[allow(clippy::enum_variant_names)]
pub enum Action {
    /// The single PR a new repo gets, with every drifted file.
    OpenBundlePr(BundlePr),
    /// The PR an adopted repo gets for one drifted file.
    OpenPr(FilePr),
    /// The PRs an adopted repo gets for the drifted files of one file
    /// group, at least two, as one stack in the group's order.
    OpenStack(Vec<FilePr>),
    /// The single issue a new repo gets, with every drifted setting.
    OpenBundleIssue(BundleIssue),
    /// The issue an adopted repo gets for one drifted setting.
    OpenIssue(SettingIssue),
}

pub struct BundlePr {
    drifts: Vec<Drift>,
}

pub struct FilePr {
    drift: Drift,
    /// The missing replacement of a retired `drift`, fixed by the same PR.
    replacement: Option<Drift>,
}

pub struct BundleIssue {
    drifts: Vec<Drift>,
}

pub struct SettingIssue {
    drift: Drift,
}

pub struct Plan {
    /// Drift an open report already covers, by that report's number.
    pub already_reported: BTreeMap<u64, Vec<Drift>>,
    /// Drift of a new repo that its open bundle PR or bundle issue (by
    /// number) lacks. It waits until the bundle PR is merged (then it is
    /// reported per item) or its own bundle is closed (then it goes into the
    /// next bundle).
    pub waiting: BTreeMap<u64, Vec<Drift>>,
    pub actions: Vec<Action>,
}

/// How to report the `drifts` of a repo, given its `open` reports and the
/// file `groups` that apply to it.
pub fn plan(
    status: RepoStatus,
    drifts: Vec<Drift>,
    open: &OpenReports,
    groups: &[&FileGroup],
) -> Plan {
    let mut already_reported: BTreeMap<u64, Vec<Drift>> = BTreeMap::new();
    let mut unreported = Vec::new();
    let mut settings = Vec::new();
    for drift in drifts {
        match open.covering(&drift.check_id()) {
            Some(number) => already_reported.entry(number).or_default().push(drift),
            None if drift.is_setting() => settings.push(drift),
            None => unreported.push(drift),
        }
    }
    let mut waiting = BTreeMap::new();
    let mut actions = match status {
        RepoStatus::New if unreported.is_empty() => Vec::new(),
        RepoStatus::New => match open.bundle(Kind::PullRequest) {
            Some(number) => {
                waiting.insert(number, unreported);
                Vec::new()
            }
            None => vec![Action::OpenBundlePr(BundlePr { drifts: unreported })],
        },
        RepoStatus::Adopted => file_actions(file_prs(unreported), groups),
    };
    match (status, open.bundle(Kind::Issue)) {
        (RepoStatus::New, _) if settings.is_empty() => {}
        (RepoStatus::New, Some(number)) => {
            waiting.insert(number, settings);
        }
        (RepoStatus::New, None) => {
            actions.push(Action::OpenBundleIssue(BundleIssue { drifts: settings }));
        }
        (RepoStatus::Adopted, _) => {
            actions.extend(
                settings
                    .into_iter()
                    .map(|drift| Action::OpenIssue(SettingIssue { drift })),
            );
        }
    }
    Plan {
        already_reported,
        waiting,
        actions,
    }
}

/// One PR per drifted file, except that a retired file shares its PR with
/// its missing replacement.
fn file_prs(drifts: Vec<Drift>) -> Vec<FilePr> {
    let replacements: Vec<String> = drifts
        .iter()
        .filter_map(|drift| drift.replaced_by().map(String::from))
        .collect();
    let mut missing_replacements = BTreeMap::new();
    let mut others = Vec::new();
    for drift in drifts {
        match &drift {
            Drift::MissingFile { path, .. } if replacements.contains(path) => {
                missing_replacements.insert(path.clone(), drift);
            }
            _ => others.push(drift),
        }
    }
    others
        .into_iter()
        .map(|drift| {
            let replacement = drift
                .replaced_by()
                .and_then(|path| missing_replacements.remove(path));
            FilePr { drift, replacement }
        })
        .collect()
}

/// One action per PR, except that the PRs of a file group stack in the
/// group's order, after the plain PRs. A rename stacks where its
/// replacement does. A stack holds at least two PRs, so a group's only
/// PR stays a plain one.
fn file_actions(mut prs: Vec<FilePr>, groups: &[&FileGroup]) -> Vec<Action> {
    let position = |group: &FileGroup, pr: &FilePr| {
        group.files.iter().position(|path| {
            pr.drifts()
                .any(|drift| drift.check_id() == CheckId::file(path))
        })
    };
    let mut stacks = Vec::new();
    for group in groups {
        let (mut stack, others): (Vec<_>, _) = prs
            .into_iter()
            .partition(|pr| position(group, pr).is_some());
        prs = others;
        if stack.len() < 2 {
            prs.extend(stack);
        } else {
            stack.sort_by_key(|pr| position(group, pr));
            stacks.push(Action::OpenStack(stack));
        }
    }
    prs.into_iter().map(Action::OpenPr).chain(stacks).collect()
}

impl Action {
    /// How many drift items this action reports.
    pub fn drift_count(&self) -> usize {
        match self {
            Action::OpenBundlePr(bundle) => bundle.drifts.len(),
            Action::OpenBundleIssue(bundle) => bundle.drifts.len(),
            Action::OpenPr(pr) => pr.drifts().count(),
            Action::OpenStack(prs) => prs.iter().map(|pr| pr.drifts().count()).sum(),
            Action::OpenIssue(_) => 1,
        }
    }
}

impl BundlePr {
    /// The commit that brings every drifted file in line.
    pub fn commit(&self) -> Commit {
        Commit {
            message: BUNDLE_PR_TITLE.to_string(),
            files: self.drifts.iter().filter_map(file_write).collect(),
        }
    }

    /// The retired files `commit()` deletes.
    pub fn deleted(&self) -> Vec<String> {
        self.drifts.iter().filter_map(file_deletion).collect()
    }

    /// The PR to open from `head`, a branch holding `commit()`.
    pub fn pull_request(&self, head: String, required: &RequiredChecks) -> NewPullRequest {
        let covered = self.drifts.iter().map(Drift::check_id);
        NewPullRequest {
            head,
            title: BUNDLE_PR_TITLE.to_string(),
            body: self.body(covered.collect(), &required.section(&self.drifts)),
        }
    }

    /// The body, with a marker that covers `covered`: the files the PR was
    /// opened for, some of which may be no drift anymore. `section`
    /// is the one about renamed checks, empty if it renames none.
    fn body(&self, covered: Vec<CheckId>, section: &str) -> String {
        let check_ids = self.drifts.iter().map(Drift::check_id);
        let exceptions: Vec<(CheckId, Option<String>)> = check_ids
            .filter(|check_id| *check_id != CheckId::file(repo_file::PATH))
            .map(|check_id| (check_id, None))
            .collect();
        let files: String = self
            .drifts
            .iter()
            .map(|drift| format!("- {drift}\n"))
            .collect();
        let marker = Marker {
            scope: Scope::Bundle,
            check_ids: covered,
        };
        let deletes = if self.deleted().is_empty() {
            ""
        } else {
            "deletes the files the baseline retired, "
        };
        format!(
            "This PR adopts the org baseline: it adds the files this repo lacks, \
             updates the synced files that differ, {deletes}and adds `{baseline_file}`, \
             which records the repo's layers and exceptions.\n\
             \n\
             Files by check id:\n\
             \n\
             {files}\
             \n\
             ## Comply\n\
             \n\
             Merge this PR.\n\
             {section}\
             {keep_additions}\
             {diverge}\
             \n\
             {marker}",
            baseline_file = repo_file::PATH,
            keep_additions = keep_additions(&self.drifts),
            diverge = diverge(&exceptions),
        )
    }
}

/// How to keep what the repo adds to those files of `drifts` that take
/// additions; empty without any.
fn keep_additions(drifts: &[Drift]) -> String {
    let paths: Vec<&str> = drifts
        .iter()
        .filter_map(Drift::path_taking_additions)
        .collect();
    if paths.is_empty() {
        return String::new();
    }
    format!(
        "\n\
         ## Keep additions\n\
         \n\
         If this PR drops something this repo added to `{files}`, put it back into \
         the file and add it to `{baseline_file}`, both in this PR before merging. \
         Extend its `additions:` key or the file's entry there if it already has \
         one, and leave out an entry you don't need:\n\
         \n\
         ```yaml\n\
         {snippet}\
         ```\n\
         \n\
         Indent the text's first line like the placeholder and shift its other \
         lines as far.\n\
         \n\
         The rest of the file then stays in sync. The check has a fixed place for \
         the text in the file: if it is elsewhere, the next check opens a PR that \
         moves it.\n",
        files = paths.join("` or `"),
        baseline_file = repo_file::PATH,
        snippet = repo_file::additions_snippet(&paths),
    )
}

/// How to keep the files of `exceptions` as they are; empty without any.
fn diverge(exceptions: &[(CheckId, Option<String>)]) -> String {
    if exceptions.is_empty() {
        return String::new();
    }
    format!(
        "\n\
         ## Diverge\n\
         \n\
         To keep a file as it is, drop its change from this PR, then add an \
         exception for its check id with your reason to `{baseline_file}` \
         in this PR before merging:\n\
         \n\
         ```yaml\n\
         {snippet}\
         ```\n",
        baseline_file = repo_file::PATH,
        snippet = repo_file::exceptions_snippet(exceptions),
    )
}

impl FilePr {
    /// The branch to open the PR from, unless an earlier report took it:
    /// `baseline/` and the check id. Git refs can't hold `:` and none of
    /// their parts may start with `.`, so each run of characters other than
    /// letters, digits and `_` becomes one `-`: `baseline/file-SECURITY-md`.
    pub fn branch(&self) -> String {
        let mut branch = String::from("baseline/");
        for c in self.drift.check_id().to_string().chars() {
            if c.is_ascii_alphanumeric() || c == '_' {
                branch.push(c);
            } else if !branch.ends_with('-') {
                branch.push('-');
            }
        }
        branch
    }

    /// The commit that brings the file in line.
    pub fn commit(&self) -> Commit {
        Commit {
            message: self.title(),
            files: self.drifts().filter_map(file_write).collect(),
        }
    }

    /// The drift this PR fixes: the file's, then its replacement's.
    fn drifts(&self) -> impl Iterator<Item = &Drift> {
        std::iter::once(&self.drift).chain(&self.replacement)
    }

    /// The retired file this PR deletes, if any.
    pub fn deleted(&self) -> Vec<String> {
        file_deletion(&self.drift).into_iter().collect()
    }

    /// The PR to open from `head`, a branch holding `commit()`.
    pub fn pull_request(&self, head: String, required: &RequiredChecks) -> NewPullRequest {
        let drifts: Vec<Drift> = self.drifts().cloned().collect();
        let covered = drifts.iter().map(Drift::check_id);
        NewPullRequest {
            head,
            title: self.title(),
            body: self.body(covered.collect(), &required.section(&drifts)),
        }
    }

    /// The body, with a marker that covers `covered`: the files the PR was
    /// opened for, some of which may be no drift anymore. `section`
    /// is the one about renamed checks, empty if it renames none.
    fn body(&self, covered: Vec<CheckId>, section: &str) -> String {
        let check_ids: Vec<CheckId> = self.drifts().map(Drift::check_id).collect();
        let (what, expected, actual, keep) = match &self.drift {
            Drift::MissingFile { path, .. } => (
                format!("`{path}` is missing."),
                "the file this PR adds",
                "none",
                format!("To go without `{path}`, drop it from this PR"),
            ),
            Drift::ChangedFile { path, .. } => (
                format!("`{path}` differs from the baseline."),
                "the baseline's version, which this PR writes",
                "another version, as the diff shows",
                format!("To keep `{path}` as it is, drop this PR's change to it"),
            ),
            Drift::RetiredFile {
                path,
                replaced_by: Some(new),
            } if self.replacement.is_some() => (
                format!("`{path}` is retired from the baseline and replaced by `{new}`."),
                "the replacement this PR adds, and no retired file",
                "the retired file this PR deletes, and no replacement",
                format!("To keep `{path}` instead of `{new}`, drop this PR's changes"),
            ),
            Drift::RetiredFile { path, .. } => (
                format!("`{path}` is retired from the baseline and must not exist."),
                "none",
                "the file this PR deletes",
                format!("To keep `{path}`, drop its deletion from this PR"),
            ),
            Drift::ChangedSetting { .. }
            | Drift::ChangedRulesetItem { .. }
            | Drift::ExtraRuleset { .. } => unreachable!("a file PR holds only file drift"),
        };
        let ids_label = match check_ids.len() {
            1 => "Check id",
            _ => "Check ids",
        };
        let ids: Vec<String> = check_ids.iter().map(|id| format!("`{id}`")).collect();
        // An exception for the replacement keeps the retired file too.
        let excepted = self.replacement.as_ref().unwrap_or(&self.drift).check_id();
        let marker = Marker {
            scope: Scope::Item,
            check_ids: covered,
        };
        format!(
            "{what}\n\
             \n\
             - {ids_label}: {ids}\n\
             - Expected: {expected}\n\
             - Actual: {actual}\n\
             \n\
             ## Comply\n\
             \n\
             Merge this PR.\n\
             {section}\
             {keep_additions}\
             \n\
             ## Diverge\n\
             \n\
             {keep}, then add this exception with your reason to \
             `{baseline_file}` in this PR before merging, under its \
             `exceptions:` key if it already has one:\n\
             \n\
             ```yaml\n\
             {snippet}\
             ```\n\
             \n\
             {marker}",
            ids = ids.join(", "),
            keep_additions = keep_additions(slice::from_ref(&self.drift)),
            baseline_file = repo_file::PATH,
            snippet = repo_file::exceptions_snippet(&[(excepted, None)]),
        )
    }

    /// Also the subject of the squash commit, so imperative.
    fn title(&self) -> String {
        match &self.drift {
            Drift::MissingFile { path, .. } => format!("Add {path} from the baseline"),
            Drift::ChangedFile { path, .. } => format!("Update {path} to the baseline"),
            Drift::RetiredFile {
                path,
                replaced_by: Some(new),
            } if self.replacement.is_some() => {
                format!("Replace {path} with {new} from the baseline")
            }
            Drift::RetiredFile { path, .. } => format!("Delete {path}, retired from the baseline"),
            Drift::ChangedSetting { .. }
            | Drift::ChangedRulesetItem { .. }
            | Drift::ExtraRuleset { .. } => unreachable!("a file PR holds only file drift"),
        }
    }
}

/// The drift the PR fixes: `file:X (missing)`, or both of a rename.
impl fmt::Display for FilePr {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let drifts: Vec<String> = self.drifts().map(ToString::to_string).collect();
        f.write_str(&drifts.join(" and "))
    }
}

/// The path and content to write to resolve a file drift, if it writes.
fn file_write(drift: &Drift) -> Option<(String, String)> {
    match drift {
        Drift::MissingFile { path, expected } | Drift::ChangedFile { path, expected, .. } => {
            Some((path.clone(), expected.clone()))
        }
        Drift::RetiredFile { .. } => None,
        Drift::ChangedSetting { .. }
        | Drift::ChangedRulesetItem { .. }
        | Drift::ExtraRuleset { .. } => unreachable!("only file drift has a file fix"),
    }
}

/// The path to delete to resolve a file drift, if it deletes.
fn file_deletion(drift: &Drift) -> Option<String> {
    match drift {
        Drift::RetiredFile { path, .. } => Some(path.clone()),
        Drift::MissingFile { .. } | Drift::ChangedFile { .. } => None,
        Drift::ChangedSetting { .. }
        | Drift::ChangedRulesetItem { .. }
        | Drift::ExtraRuleset { .. } => unreachable!("only file drift has a file fix"),
    }
}

/// The text after "Would open " or "Opened #<n>: ".
impl fmt::Display for Action {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Action::OpenBundlePr(bundle) => {
                let count = bundle.drifts.len();
                let files = if count == 1 { "file" } else { "files" };
                write!(f, "bundle PR \"{BUNDLE_PR_TITLE}\" with {count} {files}:")?;
                for drift in &bundle.drifts {
                    write!(f, "\n- {drift}")?;
                }
                Ok(())
            }
            Action::OpenPr(pr) => write!(f, "PR for {pr}"),
            Action::OpenStack(prs) => {
                write!(f, "stack of {} PRs:", prs.len())?;
                for pr in prs {
                    write!(f, "\n- {pr}")?;
                }
                Ok(())
            }
            Action::OpenBundleIssue(bundle) => {
                let count = bundle.drifts.len();
                let settings = if count == 1 { "setting" } else { "settings" };
                let title = BUNDLE_ISSUE_TITLE;
                write!(f, "bundle issue \"{title}\" with {count} {settings}:")?;
                for drift in &bundle.drifts {
                    write!(f, "\n- {drift}")?;
                }
                Ok(())
            }
            Action::OpenIssue(issue) => write!(f, "issue for {}", issue.drift),
        }
    }
}

impl BundleIssue {
    /// The issue's body: for each drifted setting of `repo`, what differs
    /// and how to comply, then one exceptions snippet holding them all, so
    /// they share one `exceptions:` key. `expected` are all settings the
    /// repo must have.
    pub fn body(&self, repo: &Repo, expected: &BTreeMap<Setting, SettingValue>) -> String {
        let mut body = format!(
            "These settings of {}/{} differ from the baseline. For each one, either \
             comply by changing it, or diverge by declaring an exception with the \
             reason this repo differs. Once this issue is closed, the next check \
             reports every setting that still differs.\n",
            repo.owner, repo.name
        );
        for drift in &self.drifts {
            body += "\n";
            body += &setting_entry(drift, repo, expected);
        }
        if let Some(comply) = ruleset_comply(&self.drifts, repo) {
            body += "\n### All ruleset items\n";
            body += &comply;
        }
        let exceptions: Vec<_> = self.drifts.iter().map(setting_exception).collect();
        body += &format!(
            "\n\
             ## Diverge\n\
             \n\
             To keep a setting as it is, add an exception for its check id with \
             your reason to `{}`, under its `exceptions:` key if it already \
             has one:\n\
             \n\
             ```yaml\n\
             {}\
             ```\n",
            repo_file::PATH,
            repo_file::exceptions_snippet(&exceptions),
        );
        let marker = Marker {
            scope: Scope::Bundle,
            check_ids: self.drifts.iter().map(Drift::check_id).collect(),
        };
        body + "\n" + &marker.to_string()
    }
}

impl SettingIssue {
    pub fn title(&self) -> String {
        match &self.drift {
            Drift::ChangedSetting {
                setting, expected, ..
            } => format!("Set {} to {expected}", setting.name()),
            Drift::ChangedRulesetItem {
                item, difference, ..
            } => match difference.actual {
                Some(_) => format!("Update {item} in the ruleset"),
                None => format!("Add {item} to the ruleset"),
            },
            Drift::ExtraRuleset { name, .. } => format!("Delete the ruleset \"{name}\""),
            Drift::MissingFile { .. } | Drift::ChangedFile { .. } | Drift::RetiredFile { .. } => {
                unreachable!("a setting issue holds only setting drift")
            }
        }
    }

    /// The issue's body: what differs, how to comply and how to diverge.
    /// `expected` are all settings `repo` must have; `file` is its baseline file.
    pub fn body(
        &self,
        repo: &Repo,
        expected: &BTreeMap<Setting, SettingValue>,
        file: &RepoBaselineFile,
    ) -> String {
        let check_id = self.drift.check_id();
        let path = repo_file::PATH;
        let (differs_from, diverge_by) = if file.expects(&check_id) {
            (
                format!("the value `{path}` expects"),
                format!(
                    "replacing this setting's exception in `{path}` with this one and your reason"
                ),
            )
        } else {
            (
                "the baseline".to_string(),
                format!(
                    "adding this exception with your reason to `{path}`, under its \
                     `exceptions:` key if it already has one"
                ),
            )
        };
        let marker = Marker {
            scope: Scope::Item,
            check_ids: vec![check_id],
        };
        format!(
            "This setting of {}/{} differs from {differs_from}. Either comply by \
             changing it, or diverge by declaring an exception with the reason \
             this repo differs. Once this issue is closed, the next check reports \
             the setting again if it still differs.\n\
             \n\
             {}\n\
             Diverge by {diverge_by}:\n\
             \n\
             ```yaml\n\
             {}\
             ```\n\
             \n\
             {marker}",
            repo.owner,
            repo.name,
            setting_entry(&self.drift, repo, expected)
                + &ruleset_comply(slice::from_ref(&self.drift), repo).unwrap_or_default(),
            repo_file::exceptions_snippet(&[setting_exception(&self.drift)]),
        )
    }
}

/// The issue a repo gets when its baseline file is invalid.
pub struct InvalidFileIssue<'a> {
    /// What makes the file invalid, one sentence each.
    pub problems: &'a [String],
}

impl InvalidFileIssue<'_> {
    pub fn title(&self) -> String {
        format!("Fix {}", repo_file::PATH)
    }

    pub fn body(&self, repo: &Repo) -> String {
        let problems: String = self
            .problems
            .iter()
            .map(|problem| format!("- {problem}\n"))
            .collect();
        let marker = Marker {
            scope: Scope::Item,
            check_ids: vec![CheckId::file(repo_file::PATH)],
        };
        format!(
            "The baseline file `{}` of {}/{} is invalid, so the check skips \
             every other item of this repo until it is fixed:\n\
             \n\
             {problems}\
             \n\
             Fix the file on the default branch, then close this issue.\n\
             \n\
             {marker}",
            repo_file::PATH,
            repo.owner,
            repo.name,
        )
    }
}

/// How to comply with every ruleset item among `drifts` of `repo` at once,
/// after their entries; `None` without any. All of them share the fix.
fn ruleset_comply(drifts: &[Drift], repo: &Repo) -> Option<String> {
    let fix = ruleset_fix(drifts)?;
    let name = &fix.standard["name"];
    let (ui, how) = match fix.existing {
        None => (
            "New ruleset > New branch ruleset".to_string(),
            format!("create the ruleset {name} by running"),
        ),
        Some(_) => (
            name.to_string(),
            format!(
                "run this, which replaces that ruleset with the baseline's, keeps \
                 the items `{}` ignores as they are, and drops whatever else the \
                 repo added to it",
                repo_file::PATH
            ),
        ),
    };
    Some(format!(
        "\nComply with the ruleset in the GitHub UI under Settings > Rules > \
         Rulesets > {ui}, or {how}:\n\n```sh\n{}\n```\n",
        fix.gh_api_command(repo),
    ))
}

/// The fix that all ruleset items among `drifts` share; `None` without any.
fn ruleset_fix(drifts: &[Drift]) -> Option<&ruleset::Fix> {
    drifts.iter().find_map(|drift| match drift {
        Drift::ChangedRulesetItem { fix, .. } => Some(fix),
        _ => None,
    })
}

/// The exception that keeps a drifted setting as it is: it expects the
/// actual value, where GitHub returned one and an exception can expect it.
fn setting_exception(drift: &Drift) -> (CheckId, Option<String>) {
    let expected = match drift {
        Drift::ChangedSetting { actual, .. } => actual.as_ref().map(ToString::to_string),
        Drift::ChangedRulesetItem { difference, .. } => {
            difference.excepted.as_ref().map(ToString::to_string)
        }
        Drift::ExtraRuleset { .. } => None,
        _ => unreachable!("a settings issue holds only setting drift"),
    };
    (drift.check_id(), expected)
}

/// The part of a settings issue about one drifted setting of `repo`: what
/// differs and, except for a ruleset item, how to comply. `expected` are
/// all settings the repo must have.
fn setting_entry(drift: &Drift, repo: &Repo, expected: &BTreeMap<Setting, SettingValue>) -> String {
    if let Drift::ExtraRuleset { name, id } = drift {
        return format!(
            "### `{}`\n\n\
             Expected only the standard ruleset, actual also the branch ruleset \"{name}\".\n\n\
             Comply in the GitHub UI under Settings > Rules > Rulesets > \"{name}\", then the \
             menu next to its name > \"Delete ruleset\", or run:\n\n```sh\n{}\n```\n",
            drift.check_id(),
            ruleset::delete_command(repo, *id),
        );
    }
    if let Drift::ChangedRulesetItem { difference, .. } = drift {
        let actual = difference.actual.as_ref();
        let shown = actual.map_or("none".to_string(), ToString::to_string);
        let (id, value) = (drift.check_id(), &difference.expected);
        return format!("### `{id}`\n\nExpected `{value}`, actual `{shown}`.\n");
    }
    let Drift::ChangedSetting {
        setting,
        expected: value,
        actual,
    } = drift
    else {
        unreachable!("a settings issue holds only setting drift");
    };
    let id = drift.check_id();
    let shown = actual
        .as_ref()
        .map_or("none".to_string(), ToString::to_string);
    format!(
        "### `{id}`\n\nExpected `{value}`, actual `{shown}`.\n\n\
         Comply in the GitHub UI under {}, or run:\n\n```sh\n{}\n```\n",
        setting.ui_location(),
        setting.gh_api_command(repo, value, expected),
    )
}
