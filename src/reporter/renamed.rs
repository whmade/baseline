//! Names the checks a PR renames although the repo's rulesets require them:
//! the old name never reports on the PR, so GitHub blocks its merge until the
//! steps given with them have changed the rulesets.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::Value;
use serde_norway::Value as Yaml;

use super::{file_deletion, file_write, ruleset_fix};
use crate::check_id::CheckId;
use crate::drift::Drift;
use crate::github::{Repo, Ruleset};
use crate::repo_file;
use crate::ruleset;

/// Starts the section about renamed checks, which ends at the next
/// heading: none of its other lines starts with `#`.
const HEADING: &str = "### Renamed required checks";

const WORKFLOWS: &str = ".github/workflows/";

/// The checks the rulesets of `repo` require, what decides whether a PR
/// renames one, what the settings issue offers to change the rulesets (the
/// `fix` and the deletion of those that are `extra`), and the checks that
/// only an edit of the repo's exception changes.
pub struct RequiredChecks<'a> {
    repo: &'a Repo,
    /// The files on the default branch, by path: only those at paths the
    /// baseline has or retired. So a check that another workflow of the
    /// repo's own reports under the same name counts as renamed.
    files: &'a BTreeMap<String, String>,
    rulesets: &'a [Ruleset],
    /// The baseline's ruleset, without the repo's exceptions.
    baseline: Option<&'a Value>,
    /// That ruleset with the checks an exception lists, if one does.
    excepted: Option<&'a Value>,
    /// How to give the repo that ruleset with its exceptions, if it lacks any of it.
    fix: Option<ruleset::Fix>,
    /// The ids of the repo's other rulesets that no exception keeps.
    extra: Vec<u64>,
}

struct Renamed<'a> {
    old: &'a str,
    /// The name the baseline requires instead, if it is certain.
    new: Option<&'a str>,
}

/// A job of a workflow, as far as the checks it reports go.
struct Job {
    name: String,
    /// Whether it calls a workflow: it then reports `<name> / <called job>`.
    /// Which jobs that one has isn't known, so any `<name> / ...` matches.
    calls: bool,
}

impl<'a> RequiredChecks<'a> {
    /// `drifts` are those of the repo that no exception ignores.
    pub fn new(
        repo: &'a Repo,
        files: &'a BTreeMap<String, String>,
        rulesets: &'a [Ruleset],
        baseline: Option<&'a Value>,
        excepted: Option<&'a Value>,
        drifts: &[Drift],
    ) -> Self {
        let extra = drifts.iter().filter_map(|drift| match drift {
            Drift::ExtraRuleset { id, .. } => Some(*id),
            _ => None,
        });
        Self {
            repo,
            files,
            rulesets,
            baseline,
            excepted,
            fix: ruleset_fix(drifts).cloned(),
            extra: extra.collect(),
        }
    }

    /// The section for the body of a PR that fixes `drifts`, all of them
    /// files': which required checks it renames and how to get it merged.
    /// Empty if it renames none.
    pub fn section(&self, drifts: &[Drift]) -> String {
        let renamed = self.renamed(drifts);
        let mut listed = String::new();
        let mut blocking = Vec::new();
        for ruleset in self.rulesets {
            let names = self.required(&ruleset.body);
            let checks = renamed.iter().filter(|check| names.contains(&check.old));
            let checks: Vec<String> = checks.map(Renamed::listed).collect();
            if !checks.is_empty() {
                let (name, checks) = (&ruleset.body["name"], checks.join(" and "));
                listed += &format!("- The ruleset {name} requires {checks}.\n");
                blocking.push(ruleset);
            }
        }
        if blocking.is_empty() {
            return String::new();
        }
        format!(
            "\n{HEADING}\n\
             \n\
             This repo's rulesets require checks that no longer report under these \
             names once this PR changes their workflow, so GitHub blocks its merge:\n\
             \n\
             {listed}{steps}",
            steps = self.steps(&renamed, &blocking),
        )
    }

    /// How to stop the `blocking` rulesets from requiring an old name of the
    /// `renamed` checks: by the commands of the settings issue, or by hand
    /// where none does it, as when an exception keeps the name.
    fn steps(&self, renamed: &[Renamed], blocking: &[&Ruleset]) -> String {
        let fix = self.fix.as_ref();
        let fixed = fix.map(|fix| self.required(&fix.standard));
        let fixed = fixed.unwrap_or_default();
        let kept = renamed.iter().any(|check| fixed.contains(&check.old));
        let replaced = |id| fix.is_some_and(|fix| fix.existing == Some(id));
        let changes = |it: &&Ruleset| replaced(it.id) || self.extra.contains(&it.id);
        let (by_command, by_hand): (Vec<&Ruleset>, Vec<&Ruleset>) =
            blocking.iter().partition(|it| !kept && changes(it));
        let fix = fix.filter(|_| !by_command.is_empty());
        let sent = fix.map(|_| fixed).unwrap_or_default();
        let edited = by_hand.iter().flat_map(|it| self.required(&it.body));
        let edited: Vec<&str> = edited.collect();
        let rulesets = self.rulesets.iter();
        let required: Vec<&str> = rulesets.flat_map(|it| self.required(&it.body)).collect();
        // A new name that is required already blocks other PRs without the steps.
        let blocks = |check: &Renamed| {
            // By hand, the new name takes the place of the old one.
            let requires = |new: &str| sent.contains(&new) || edited.contains(&check.old);
            let starts = |new: &str| !required.contains(&new) && requires(new);
            check.new.is_some_and(starts)
        };
        let mut steps = String::from("\nDo this right before merging this PR, not earlier");
        if renamed.iter().any(blocks) {
            steps += ": from then on, the new name blocks every other PR until this one is merged";
        }
        steps += ".\n";
        if let Some(fix) = fix {
            let name = &fix.standard["name"];
            let how = match fix.existing {
                None => format!("Create the ruleset {name}"),
                Some(_) => format!("Replace the ruleset {name} with the baseline's"),
            };
            steps += &step(&how, &fix.gh_api_command(self.repo));
        }
        for ruleset in by_command.iter().filter(|it| self.extra.contains(&it.id)) {
            // Last, so that the branch is never without a ruleset.
            let how = fix.map_or("Delete", |_| "Once that has worked, delete");
            let how = format!("{how} the ruleset {}", ruleset.body["name"]);
            steps += &step(&how, &ruleset::delete_command(self.repo, ruleset.id));
        }
        if by_hand.is_empty() {
            return steps;
        }
        steps += "\nChange this by hand:\n\n";
        // First, since the PR's checks run again once it has that change.
        let excepted = edits(renamed, &self.listed());
        if !excepted.is_empty() {
            let check_id = CheckId::ruleset(ruleset::REQUIRED_STATUS_CHECKS);
            let place = format!("`{check_id}` in `{}`, in this PR", repo_file::PATH);
            steps += &format!("- The exception for {place}: {excepted}.\n");
        }
        for Ruleset { body, .. } in by_hand {
            let (name, edits) = (&body["name"], edits(renamed, &self.required(body)));
            steps += &format!("- The ruleset {name} under Settings > Rules > Rulesets: {edits}.\n");
        }
        if let Some(fix) = self.fix.as_ref().filter(|_| kept) {
            steps += &format!(
                "\nDon't run the command that settings issues give for the ruleset {}: it still \
                 requires an old name. Close those issues once this PR is merged; the next check \
                 reports what still differs then, with a new command.\n",
                fix.standard["name"],
            );
        }
        steps
    }

    /// The names an exception lists as the checks to require, if one does.
    fn listed(&self) -> Vec<&'a str> {
        let listed = self.excepted.map(|it| self.required(it));
        listed.unwrap_or_default()
    }

    /// The checks a ruleset or an exception requires and a workflow reports
    /// until a PR that fixes `drifts` changes it, if no other workflow then
    /// reports them.
    fn renamed(&self, drifts: &[Drift]) -> Vec<Renamed<'a>> {
        let mut after = self.files.clone();
        after.extend(drifts.iter().filter_map(file_write));
        for path in drifts.iter().filter_map(file_deletion) {
            after.remove(&path);
        }
        after.retain(|path, _| path.starts_with(WORKFLOWS));
        let after: Vec<Job> = after.values().flat_map(|text| jobs(text)).collect();
        let changed = drifts.iter().filter_map(|drift| match drift {
            Drift::ChangedFile { path, expected, .. } if path.starts_with(WORKFLOWS) => {
                Some((jobs(self.files.get(path)?), jobs(expected)))
            }
            _ => None,
        });
        let changed: Vec<(Vec<Job>, Vec<Job>)> = changed.collect();
        let rulesets = self.rulesets.iter();
        let names = rulesets.flat_map(|it| self.required(&it.body));
        let names: BTreeSet<&str> = names.chain(self.listed()).collect();
        let baseline = self.baseline.map(|it| self.required(it));
        let baseline = baseline.unwrap_or_default();
        let gone = names.into_iter().filter(|name| !report(&after, name));
        let renamed = gone.filter_map(|old| {
            let (before, now) = changed.iter().find(|(before, _)| report(before, old))?;
            let new = new_name(old, before, now, &baseline);
            Some(Renamed { old, new })
        });
        renamed.collect()
    }

    /// The names of the checks `ruleset` makes GitHub require on the default
    /// branch. A wildcard such as `refs/heads/m*` is taken not to match
    /// that branch, whether the ruleset includes or excludes it.
    fn required<'r>(&self, ruleset: &'r Value) -> Vec<&'r str> {
        let default = format!("refs/heads/{}", self.repo.default_branch);
        let targets = |key: &str, names: &[&str]| {
            let refs = ruleset["conditions"]["ref_name"][key].as_array();
            let mut refs = refs.into_iter().flatten().filter_map(Value::as_str);
            refs.any(|it| it == default || names.contains(&it))
        };
        if ruleset["target"] != "branch"
            || ruleset["enforcement"] != "active"
            || !targets("include", &["~ALL", "~DEFAULT_BRANCH"])
            || targets("exclude", &["~DEFAULT_BRANCH"])
        {
            return Vec::new();
        }
        let checks = ruleset::required_status_checks(ruleset).and_then(Value::as_array);
        let checks = checks.into_iter().flatten();
        checks.filter_map(|it| it["context"].as_str()).collect()
    }
}

/// The PR body `body`, with LF line endings, without the section about
/// renamed checks.
pub fn without_section(body: &str) -> String {
    let body = body.replace("\r\n", "\n");
    if let Some((before, rest)) = body.split_once(&format!("\n{HEADING}\n"))
        && let Some(end) = rest.find("\n#")
    {
        return format!("{before}{}", &rest[end..]);
    }
    body
}

impl Renamed<'_> {
    fn listed(&self) -> String {
        let new = self.new.map(|new| format!(" (now `{new}`)"));
        format!("`{}`{}", self.old, new.unwrap_or_default())
    }
}

/// Which of the `baseline` checks, all required, replaces `old` once its
/// workflow has the jobs `now` instead of `before`. `None` unless it is
/// certain, since `old` may just be gone: either the job of that name now
/// calls a workflow, or the only job, which called none, made way for a
/// workflow that reports a single required check.
fn new_name<'a>(old: &str, before: &[Job], now: &[Job], baseline: &[&'a str]) -> Option<&'a str> {
    let mut reported = baseline.to_vec();
    reported.retain(|name| report(now, name));
    let mut called = reported.clone();
    called.retain(|name| name.starts_with(&format!("{old} / ")));
    match (&called[..], &reported[..], before) {
        ([new], ..) | (_, [new], [Job { calls: false, .. }]) => Some(new),
        _ => None,
    }
}

/// What to change where the checks `names` are required, some of them by the
/// old name of a `renamed` one.
fn edits(renamed: &[Renamed], names: &[&str]) -> String {
    let old = renamed.iter().filter(|check| names.contains(&check.old));
    let edits = old.map(|Renamed { old, new }| match new {
        Some(new) if names.contains(new) => format!("remove `{old}`"),
        Some(new) => format!("replace `{old}` with `{new}`"),
        None => format!("replace `{old}` with its new name, or remove it if it has none"),
    });
    edits.collect::<Vec<_>>().join("; ")
}

/// What to do (`how`) and the command that does it.
fn step(how: &str, command: &str) -> String {
    format!("\n{how}:\n\n```sh\n{command}\n```\n")
}

/// Whether one of `jobs` reports the check `name`.
fn report(jobs: &[Job], name: &str) -> bool {
    jobs.iter().any(|job| match name.strip_prefix(&job.name) {
        Some(rest) if job.calls => rest.starts_with(" / "),
        Some(rest) => rest.is_empty(),
        None => false,
    })
}

/// The jobs of `workflow`, as if no other calls it; none if it isn't valid.
/// A name only a run knows, such as `test (linux)` of a matrix job, stays as
/// the file has it, so a required check of that name is missed.
fn jobs(workflow: &str) -> Vec<Job> {
    let workflow: Yaml = serde_norway::from_str(workflow).unwrap_or_default();
    let jobs = workflow.get("jobs").and_then(Yaml::as_mapping);
    let jobs = jobs.into_iter().flatten().map(|(id, job)| {
        let name = job.get("name").unwrap_or(id).as_str().unwrap_or_default();
        let (name, calls) = (name.to_string(), job.get("uses").is_some());
        Job { name, calls }
    });
    jobs.collect()
}
