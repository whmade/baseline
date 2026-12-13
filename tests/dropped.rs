//! What the check does with its open PRs when the baseline drops or retires
//! a file they add, change or delete.

#[allow(
    dead_code,
    reason = "each test crate uses its own subset of the helpers"
)]
mod common;

use std::collections::BTreeMap;

use baseline::github::fake::{FakeOrg, FakeRepo};
use baseline::github::{GitHub, PullRequestCommit};
use common::DefinitionDir;

fn files(entries: &[(&str, &str)]) -> BTreeMap<String, String> {
    let entries = entries.iter();
    entries
        .map(|(p, c)| (p.to_string(), c.to_string()))
        .collect()
}

/// A repo whose default branch has a baseline file.
fn adopted(name: &str) -> FakeRepo {
    FakeRepo::new(name).with_file(".github/baseline.yml", "layers: [base]\n")
}

/// A definition whose base layer syncs `LICENSE`.
fn license() -> DefinitionDir {
    DefinitionDir::new().file("layers/base/synced/LICENSE", "Apache License\n")
}

/// `license()`, also syncing `SECURITY.md`.
fn license_and_security() -> DefinitionDir {
    license().file("layers/base/synced/SECURITY.md", "Report privately.\n")
}

/// `license()`, with `SECURITY.md` retired.
fn security_retired() -> DefinitionDir {
    license().file("layers/base/retired.yml", "- path: SECURITY.md\n")
}

#[test]
fn a_file_the_baseline_drops_or_retires_is_removed_from_the_untouched_bundle_pr() {
    for definition in [license(), security_retired()] {
        let mut org = FakeOrg::new("whmade").with_repo(FakeRepo::new("fresh"));
        license_and_security().check(&mut org, &[]);
        let before = org.clone();
        let refreshed = "#1: bundle PR \"Adopt the baseline\", updating 1 file:\n\
                         - file:SECURITY.md (no longer in the baseline)\n\n";

        let dry = definition.check(&mut org, &["--dry-run"]);

        assert_eq!(org, before, "{dry}");
        assert!(dry.contains(&format!("Would refresh {refreshed}")), "{dry}");

        let out = definition.check(&mut org, &[]);

        assert!(out.contains(&format!("Refreshed {refreshed}")), "{out}");
        assert_eq!(
            org.pull_request_files("fresh", 1),
            files(&[("LICENSE", "Apache License\n")])
        );
        let repo = &org.list_repos().expect("repos")[0];
        let commits = org.list_pull_request_commits(repo, 1).expect("commits");
        assert!(commits.iter().all(PullRequestCommit::is_the_checks));

        let refreshed = org.clone();
        let again = definition.check(&mut org, &[]);

        assert_eq!(org, refreshed, "{again}");
    }
}

#[test]
fn a_file_the_bundle_pr_changed_is_restored_to_the_default_branchs_when_the_baseline_drops_it() {
    let repo = FakeRepo::new("fresh").with_file("SECURITY.md", "Mail us.\n");
    let mut org = FakeOrg::new("whmade").with_repo(repo);
    license_and_security().check(&mut org, &[]);

    license().check(&mut org, &[]);

    let bundle = org.branch("fresh", "baseline/adopt").expect("the branch");
    assert_eq!(bundle["SECURITY.md"], "Mail us.\n");
}

#[test]
fn a_dropped_file_stays_in_a_bundle_pr_someone_else_committed_to() {
    let mut org = FakeOrg::new("whmade").with_repo(FakeRepo::new("fresh"));
    license_and_security().check(&mut org, &[]);
    org.push("fresh", "baseline/adopt", &[("LICENSE", "MIT License\n")]);
    let before = org.clone();

    let out = license().check(&mut org, &[]);

    assert_eq!(org, before, "{out}");
}

#[test]
fn a_rename_whose_new_file_the_baseline_drops_only_deletes_the_old_one() {
    let retired = |replaced_by: &str| format!("- path: LICENSE.txt\n{replaced_by}");
    let renamed = license().file(
        "layers/base/retired.yml",
        &retired("  replaced_by: LICENSE\n"),
    );
    let repo = adopted("renamed").with_file("LICENSE.txt", "Apache License\n");
    let mut org = FakeOrg::new("whmade").with_repo(repo);
    renamed.check(&mut org, &[]);

    let dropped = DefinitionDir::new().file("layers/base/retired.yml", &retired(""));
    let out = dropped.check(&mut org, &[]);

    assert!(
        out.contains("Refreshed #1: PR for file:LICENSE (no longer in the baseline)\n\n"),
        "{out}"
    );
    assert_eq!(org.pull_request_files("renamed", 1), files(&[]));
    assert_eq!(org.pull_request_deletions("renamed", 1), ["LICENSE.txt"]);
}

#[test]
fn a_retired_file_the_repo_keeps_by_exception_stays_deleted_in_the_pr_open_for_it() {
    let retired = DefinitionDir::new().file("layers/base/retired.yml", "- path: renovate.json\n");
    let repo = adopted("keeping").with_file("renovate.json", "{}\n");
    let mut org = FakeOrg::new("whmade").with_repo(repo);
    retired.check(&mut org, &[]);
    let exception = "layers: [base]\nexceptions:\n  - check: file:renovate.json\n    \
                     reason: this repo keeps Renovate\n";
    org.commit("keeping", &[(".github/baseline.yml", Some(exception))]);
    let before = org.clone();

    let out = retired.check(&mut org, &[]);

    assert_eq!(org, before, "{out}");
}
