#[allow(
    dead_code,
    reason = "each test crate uses its own subset of the helpers"
)]
mod common;

use baseline::github::fake::{FakeOrg, FakeRepo};
use common::{DefinitionDir, summary_row};

const FILE: &str = ".github/baseline.yml";
const LINT: &str = ".github/workflows/lint.yml";
const TEST: &str = ".github/workflows/test.yml";
/// Only v1.0.0 has this caller.
const GONE: &str = ".github/workflows/gone.yml";
const BASELINE_FILE: &str = "# Ours\nrelease: v1.0.0 # since spring\nlayers: [base]\n";

/// A caller of baseline's `lint.yml` at `release` that grants `permission`.
fn caller(permission: &str, release: &str) -> String {
    format!(
        "permissions:\n  {permission}: write\njobs:\n  call:\n    \
         uses: whmade/baseline/.github/workflows/lint.yml@{release}\n"
    )
}

/// Checks `org` and returns the output. v1.1.0 has another license than
/// v1.0.0, and its callers grant another permission.
fn check(org: &mut FakeOrg, args: &[&str]) -> String {
    let release = |permission, license| {
        let content = caller(permission, "{{ baseline_release }}");
        DefinitionDir::new()
            .file(&format!("layers/base/caller/{LINT}.jinja"), &content)
            .file(&format!("layers/base/caller/{TEST}.jinja"), &content)
            .file("layers/base/synced/LICENSE", license)
    };
    let gone = caller("contents", "{{ baseline_release }}");
    let old = release("contents", "MIT\n").file(&format!("layers/base/caller/{GONE}.jinja"), &gone);
    let new = release("checks", "Apache-2.0\n");
    new.run_with_releases("check", &[("v1.0.0", &old), ("v1.1.0", &new)], org, args)
}

/// A repo as v1.0.0 prescribes it.
fn repo() -> FakeRepo {
    FakeRepo::new("app")
        .with_file(FILE, BASELINE_FILE)
        .with_file(LINT, &caller("contents", "v1.0.0"))
        .with_file(TEST, &caller("contents", "v1.0.0"))
        .with_file(GONE, &caller("contents", "v1.0.0"))
        .with_file("LICENSE", "MIT\n")
}

fn org_with(latest: &str, repo: FakeRepo) -> FakeOrg {
    FakeOrg::new("whmade")
        .with_release("baseline", latest)
        .with_repo(repo)
}

#[test]
fn a_repo_behind_the_latest_release_gets_one_pr_raising_it_with_its_callers() {
    let mut org = org_with("v1.1.0", repo());

    let out = check(&mut org, &[]);

    let [pr] = org.pull_requests("app")[..] else {
        panic!("{out}")
    };
    assert_eq!(pr.title, "Update baseline to v1.1.0");
    assert_eq!(pr.labels, ["no-news-fragment-needed"]);
    let files = org.pull_request_files("app", pr.number);
    assert_eq!(files[FILE], BASELINE_FILE.replace("v1.0.0", "v1.1.0"));
    assert_eq!(files[LINT], caller("checks", "v1.1.0"));
    assert_eq!(files[TEST], caller("checks", "v1.1.0"));
    assert_eq!(files.len(), 3, "the check offers the rest afterwards");
    let opened = "Opened #1: PR to update baseline from v1.0.0 to v1.1.0\n";
    assert!(out.contains(opened), "{out}");
    let row = summary_row(&out, "app").expect("a summary row");
    assert_eq!((row.drift_found, row.newly_reported), (0, 0), "no drift");
}

#[test]
fn an_open_update_pr_is_not_opened_again() {
    let mut org = org_with("v1.1.0", repo());
    check(&mut org, &[]);
    let before = org.clone();

    let out = check(&mut org, &[]);

    assert_eq!(org, before, "{out}");
    let open = "Already open as #1: PR to update baseline from v1.0.0 to v1.1.0\n";
    assert!(out.contains(open), "{out}");
}

#[test]
fn a_repo_on_the_latest_release_or_a_newer_one_gets_no_update() {
    for latest in ["v1.0.0", "v0.9.1"] {
        let mut org = org_with(latest, repo());
        let before = org.clone();

        let out = check(&mut org, &[]);

        assert_eq!(org, before, "{out}");
    }
}

#[test]
fn a_dry_run_names_the_update_and_writes_nothing() {
    let mut org = org_with("v1.1.0", repo());
    let before = org.clone();

    let out = check(&mut org, &["--dry-run"]);

    assert_eq!(org, before);
    let would = "Would open PR to update baseline from v1.0.0 to v1.1.0\n";
    assert!(out.contains(would), "{out}");
}

#[test]
fn a_caller_the_repo_changed_only_gets_the_new_release() {
    let own = |release: &str| {
        let quoted = caller("contents", release).replace("whmade/", "\"whmade/");
        quoted.replace(release, &format!("{release}\"")) + "    secrets: inherit\n"
    };
    let mut org = org_with("v1.1.0", repo().with_file(LINT, &own("v1.0.0")));

    let out = check(&mut org, &[]);

    let prs = org.pull_requests("app");
    let update = prs
        .iter()
        .find(|pr| pr.title == "Update baseline to v1.1.0");
    let files = org.pull_request_files("app", update.expect(&out).number);
    assert_eq!(files[LINT], own("v1.1.0"));
    assert_eq!(files[TEST], caller("checks", "v1.1.0"));
}
