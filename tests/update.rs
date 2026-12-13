#[allow(
    dead_code,
    reason = "each test crate uses its own subset of the helpers"
)]
mod common;

use baseline::github::fake::{FakeOrg, FakeRepo};
use common::{DefinitionDir, summary_row};

const FILE: &str = ".github/baseline.yml";
const BASELINE_FILE: &str = "# Ours\nrelease: v1.0.0 # since spring\nlayers: [base]\n";

/// Checks `org` and returns the output. v1.1.0 has another license than
/// v1.0.0.
fn check(org: &mut FakeOrg, args: &[&str]) -> String {
    let release = |license| DefinitionDir::new().file("layers/base/synced/LICENSE", license);
    let (old, new) = (release("MIT\n"), release("Apache-2.0\n"));
    new.run_with_releases("check", &[("v1.0.0", &old), ("v1.1.0", &new)], org, args)
}

/// A repo as v1.0.0 prescribes it.
fn repo() -> FakeRepo {
    FakeRepo::new("app")
        .with_file(FILE, BASELINE_FILE)
        .with_file("LICENSE", "MIT\n")
}

fn org_with(latest: &str, repo: FakeRepo) -> FakeOrg {
    FakeOrg::new("whmade")
        .with_release("baseline", latest)
        .with_repo(repo)
}

#[test]
fn a_repo_behind_the_latest_release_gets_a_pr_raising_it() {
    let mut org = org_with("v1.1.0", repo());

    let out = check(&mut org, &[]);

    let [pr] = org.pull_requests("app")[..] else {
        panic!("{out}")
    };
    assert_eq!(pr.title, "Update baseline to v1.1.0");
    assert_eq!(pr.labels, ["no-news-fragment-needed"]);
    let files = org.pull_request_files("app", pr.number);
    assert_eq!(files[FILE], BASELINE_FILE.replace("v1.0.0", "v1.1.0"));
    assert_eq!(
        files.len(),
        1,
        "the check offers the rest once it is merged"
    );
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
