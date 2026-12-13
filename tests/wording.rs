//! The title and body of an open PR follow the drift it fixes.

#[allow(
    dead_code,
    reason = "each test crate uses its own subset of the helpers"
)]
mod common;

use baseline::github::GitHub;
use baseline::github::fake::{FakeOrg, FakeRepo};
use common::DefinitionDir;

/// A definition whose base layer syncs `X`.
fn syncing_x() -> DefinitionDir {
    DefinitionDir::new().file("layers/base/synced/X", "baseline\n")
}

/// A definition whose base layer retires `X`.
fn retiring_x() -> DefinitionDir {
    DefinitionDir::new().file("layers/base/retired.yml", "- path: X\n")
}

/// An org whose only repo has a baseline file and `files`.
fn adopted(files: &[(&str, &str)]) -> FakeOrg {
    let repo = FakeRepo::new("repo").with_file(".github/baseline.yml", "layers: [base]\n");
    let files = files.iter();
    FakeOrg::new("whmade").with_repo(files.fold(repo, |repo, (p, c)| repo.with_file(p, c)))
}

/// The title and body of the repo's PR #1.
fn text(org: &FakeOrg) -> (String, String) {
    let pr = org.pull_requests("repo")[0];
    (pr.title.clone(), pr.body.clone())
}

#[test]
fn an_update_pr_whose_file_the_baseline_retires_deletes_it_and_says_so() {
    let mut org = adopted(&[("X", "own\n")]);
    syncing_x().check(&mut org, &[]);
    let definition = retiring_x();
    let before = org.clone();

    let dry = definition.check(&mut org, &["--dry-run"]);

    assert_eq!(org, before, "{dry}");
    let updated = "the title and body of #1: PR for file:X (retired)\n\n";
    assert!(dry.contains(&format!("Would update {updated}")), "{dry}");

    let out = definition.check(&mut org, &[]);

    assert!(out.contains(&format!("Updated {updated}")), "{out}");
    assert_eq!(org.pull_request_deletions("repo", 1), ["X"]);
    // The same text as a PR opened for the retired file gets.
    let mut opened = adopted(&[("X", "own\n")]);
    definition.check(&mut opened, &[]);
    assert_eq!(text(&org), text(&opened));

    let again = definition.check(&mut org, &[]);
    assert!(!again.contains("Updated"), "{again}");
}

#[test]
fn a_title_or_body_someone_edited_stays_while_the_other_follows() {
    for (title, body) in [(Some("Ours"), None), (None, Some("Ours"))] {
        let mut org = adopted(&[("X", "own\n")]);
        syncing_x().check(&mut org, &[]);
        let (_, written) = text(&org);
        let body = body.map(|note| format!("{note}\n\n{written}"));
        let repo = org.list_repos().expect("repos").remove(0);
        let edited = org.edit_pull_request(&repo, 1, title, body.as_deref());
        edited.expect("PR #1");

        let out = retiring_x().check(&mut org, &[]);

        let (title_now, body_now) = text(&org);
        let expected = title.unwrap_or("Delete X, retired from the baseline");
        assert_eq!(title_now, expected, "{out}");
        match body {
            Some(body) => assert_eq!(body_now, body, "{out}"),
            None => assert!(body_now.starts_with("`X` is retired"), "{body_now}"),
        }
        assert_eq!(org.pull_request_deletions("repo", 1), ["X"], "{out}");
    }
}

#[test]
fn the_title_follows_a_drift_that_changed_on_the_default_branch_and_back() {
    let mut org = adopted(&[]);
    let definition = syncing_x();
    definition.check(&mut org, &[]);
    let added = text(&org);
    assert_eq!(added.0, "Add X from the baseline");

    org.commit("repo", &[("X", Some("own\n"))]);
    definition.check(&mut org, &[]);
    assert_eq!(text(&org).0, "Update X to the baseline");

    org.commit("repo", &[("X", None)]);
    definition.check(&mut org, &[]);
    assert_eq!(text(&org), added);
}

#[test]
fn a_pr_someone_else_committed_to_keeps_its_title_and_body() {
    let mut org = adopted(&[("X", "own\n")]);
    syncing_x().check(&mut org, &[]);
    org.push("repo", "baseline/file-X", &[("X", "ours\n")]);
    let before = org.clone();

    let out = retiring_x().check(&mut org, &[]);

    assert_eq!(org, before, "{out}");
}
