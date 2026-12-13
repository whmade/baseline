use std::fs;
use std::os::unix::fs::symlink;
use std::path::Path;

use baseline::Cli;
use baseline::github::fake::FakeOrg;
use baseline::github::{BranchUpdate, Commit, GitHub};
use clap::Parser;
use tempfile::TempDir;

/// A baseline definition directory in a temp dir.
pub struct DefinitionDir {
    dir: TempDir,
}

impl DefinitionDir {
    pub fn new() -> Self {
        Self {
            dir: TempDir::new().expect("temp dir"),
        }
    }

    /// Adds a file at `path`, relative to the definition root.
    pub fn file(self, path: &str, content: &str) -> Self {
        let path = self.dir.path().join(path);
        fs::create_dir_all(path.parent().expect("file has a parent dir")).expect("create dirs");
        fs::write(path, content).expect("write file");
        self
    }

    /// Runs `baseline check <args>` against `org` and returns its output.
    pub fn check(&self, org: &mut FakeOrg, args: &[&str]) -> String {
        let (result, out) = self.run_check(org, args);
        result.expect("check succeeds");
        out
    }

    /// Runs `baseline check <args>` against `org`, expecting it to fail, and
    /// returns the error.
    pub fn check_error(&self, org: &mut FakeOrg, args: &[&str]) -> String {
        let (result, _) = self.run_check(org, args);
        format!("{:#}", result.expect_err("check fails"))
    }

    /// Runs `baseline check <args>` against `org` and returns its result and
    /// output.
    pub fn run_check(&self, org: &mut FakeOrg, args: &[&str]) -> (anyhow::Result<()>, String) {
        run_check(self.dir.path(), org, args)
    }

    /// Runs `baseline <command> <args>` against `org`, with the definitions
    /// of `releases` by their tags, and returns its output.
    pub fn run_with_releases(
        &self,
        command: &str,
        releases: &[(&str, &Self)],
        org: &mut FakeOrg,
        args: &[&str],
    ) -> String {
        let releases: Vec<(&str, &Path)> = releases
            .iter()
            .map(|(tag, release)| (*tag, release.dir.path()))
            .collect();
        let (result, out) = run_with_releases(command, self.dir.path(), &releases, org, args);
        result.expect("the run succeeds");
        out
    }

    /// Runs `baseline automerge <args>` against `org` and returns its output.
    pub fn automerge(&self, org: &mut FakeOrg, args: &[&str]) -> String {
        let (result, out) = self.run_automerge(org, args);
        result.expect("automerge succeeds");
        out
    }

    /// Runs `baseline automerge <args>` against `org` and returns its result
    /// and output.
    pub fn run_automerge(&self, org: &mut FakeOrg, args: &[&str]) -> (anyhow::Result<()>, String) {
        let definition = self.dir.path().to_str().expect("utf-8 definition path");
        let argv = ["baseline", "--definition", definition, "automerge"]
            .into_iter()
            .chain(args.iter().copied());
        let cli = Cli::try_parse_from(argv).expect("valid command line");
        let mut out = Vec::new();
        let result = baseline::run(cli, org, &mut out);
        (result, String::from_utf8(out).expect("utf-8 output"))
    }
}

/// Runs `baseline --definition <definition> check <args>` against `org`, with
/// `definition` as that of every release, and returns its result and output.
pub fn run_check(
    definition: &Path,
    org: &mut FakeOrg,
    args: &[&str],
) -> (anyhow::Result<()>, String) {
    let releases = ["v1.0.0", "v1.3.0", "v1.4.0"].map(|tag| (tag, definition));
    run_with_releases("check", definition, &releases, org, args)
}

/// Runs `baseline --definition <definition> <command> <args>` against `org`,
/// with the definitions of `releases` by their tags, and returns its result
/// and output.
fn run_with_releases(
    command: &str,
    definition: &Path,
    releases: &[(&str, &Path)],
    org: &mut FakeOrg,
    args: &[&str],
) -> (anyhow::Result<()>, String) {
    let dir = TempDir::new().expect("temp dir");
    for (tag, release) in releases {
        symlink(release, dir.path().join(tag)).expect("link the definition");
    }
    let [definition, releases] =
        [definition, dir.path()].map(|path| path.to_str().expect("utf-8 path"));
    let argv = [
        "baseline",
        "--definition",
        definition,
        command,
        "--releases",
        releases,
    ]
    .into_iter()
    .chain(args.iter().copied());
    let cli = Cli::try_parse_from(argv).expect("valid command line");
    let mut out = Vec::new();
    let result = baseline::run(cli, org, &mut out);
    (result, String::from_utf8(out).expect("utf-8 output"))
}

/// Refreshes only PR `number` of `drifted` with `files`, merging the head of
/// the PR below if it is stacked: what a run leaves that fails before it
/// writes the PRs above.
pub fn refresh_only(org: &mut FakeOrg, number: u64, files: &[(&str, &str)]) {
    let repo = org.list_repos().expect("repos").remove(0);
    let prs = org.pull_requests("drifted");
    let pr = prs.iter().find(|pr| pr.number == number).expect("the PR");
    let below = prs.iter().find(|below| below.head == pr.base);
    let files = files.iter().map(|(p, c)| (p.to_string(), c.to_string()));
    let update = BranchUpdate {
        branch: pr.head.clone(),
        head: pr.head_sha.clone(),
        merged: below.map(|below| below.head_sha.clone()),
        commit: Commit {
            message: "Refresh to the current baseline".to_string(),
            files: files.collect(),
        },
        deleted: Vec::new(),
    };
    org.update_branch(&repo, &update).expect("a refresh");
}

/// One repo's row of the run summary table.
#[derive(Debug, PartialEq)]
pub struct SummaryRow {
    pub layers: String,
    pub drift_found: usize,
    pub newly_reported: usize,
    pub already_reported: usize,
    pub ignored_by_exception: usize,
    pub warnings: usize,
}

/// Finds `repo`'s row in the run summary printed by `check`.
pub fn summary_row(out: &str, repo: &str) -> Option<SummaryRow> {
    let summary = out
        .split_once("## Summary")
        .expect("output has a summary")
        .1;
    summary.lines().find_map(|line| {
        let cells: Vec<&str> = line.split('|').map(str::trim).collect();
        let [_, name, layers, found, new, already, ignored, warnings, _] = cells.as_slice() else {
            return None;
        };
        if *name != repo {
            return None;
        }
        let count = |cell: &str| cell.parse().expect("count is a number");
        Some(SummaryRow {
            layers: (*layers).to_string(),
            drift_found: count(found),
            newly_reported: count(new),
            already_reported: count(already),
            ignored_by_exception: count(ignored),
            warnings: count(warnings),
        })
    })
}
