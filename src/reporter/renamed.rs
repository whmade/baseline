//! Names the checks a PR renames although the repo's rulesets require them:
//! the old name never reports on the PR, so GitHub blocks its merge.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::Value;
use serde_norway::Value as Yaml;

use super::{file_deletion, file_write};
use crate::drift::Drift;
use crate::github::{Repo, Ruleset};
use crate::ruleset;

/// Starts the section about renamed checks, which ends at the next
/// heading: none of its other lines starts with `#`.
const HEADING: &str = "### Renamed required checks";

const WORKFLOWS: &str = ".github/workflows/";

/// The checks the rulesets of `repo` require, and what decides whether a PR
/// renames one.
pub struct RequiredChecks<'a> {
    pub repo: &'a Repo,
    /// The files on the default branch, by path: only those at paths the
    /// baseline has or retired. So a check that another workflow of the
    /// repo's own reports under the same name counts as renamed.
    pub files: &'a BTreeMap<String, String>,
    pub rulesets: &'a [Ruleset],
}

/// A job of a workflow, as far as the checks it reports go.
struct Job {
    name: String,
    /// Whether it calls a workflow: it then reports `<name> / <called job>`.
    /// Which jobs that one has isn't known, so any `<name> / ...` matches.
    calls: bool,
}

impl<'a> RequiredChecks<'a> {
    /// The section for the body of a PR that fixes `drifts`, all of them
    /// files': which required checks it renames. Empty if it renames none.
    pub fn section(&self, drifts: &[Drift]) -> String {
        let renamed = self.renamed(drifts);
        let mut listed = String::new();
        for Ruleset { body, .. } in self.rulesets {
            let mut checks = self.required(body);
            checks.retain(|name| renamed.contains(name));
            if !checks.is_empty() {
                let (name, checks) = (&body["name"], checks.join("` and `"));
                listed += &format!("- The ruleset {name} requires `{checks}`.\n");
            }
        }
        if listed.is_empty() {
            return listed;
        }
        format!(
            "\n{HEADING}\n\
             \n\
             This repo's rulesets require checks that no longer report under these \
             names once this PR changes their workflow, so GitHub blocks its merge:\n\
             \n\
             {listed}"
        )
    }

    /// The checks a ruleset requires and a workflow reports until a PR that
    /// fixes `drifts` changes it, if no other workflow then reports them.
    fn renamed(&self, drifts: &[Drift]) -> Vec<&'a str> {
        let mut after = self.files.clone();
        after.extend(drifts.iter().filter_map(file_write));
        for path in drifts.iter().filter_map(file_deletion) {
            after.remove(&path);
        }
        after.retain(|path, _| path.starts_with(WORKFLOWS));
        let after: Vec<Job> = after.values().flat_map(|text| jobs(text)).collect();
        let changed = drifts.iter().filter_map(|drift| match drift {
            Drift::ChangedFile { path, .. } if path.starts_with(WORKFLOWS) => self.files.get(path),
            _ => None,
        });
        let before: Vec<Job> = changed.flat_map(|text| jobs(text)).collect();
        let rulesets = self.rulesets.iter();
        let names: BTreeSet<&str> = rulesets.flat_map(|it| self.required(&it.body)).collect();
        let renamed = |name: &&str| report(&before, name) && !report(&after, name);
        names.into_iter().filter(renamed).collect()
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
