#[allow(
    dead_code,
    reason = "each test crate uses its own subset of the helpers"
)]
mod common;

use baseline::github::fake::{FakeOrg, FakeRepo};
use baseline::github::{BranchUpdate, Commit, GitHub, PullRequestCommit};
use common::DefinitionDir;

const BRANCH: &str = "baseline/file-LICENSE";

/// A repo whose default branch has a baseline file.
fn adopted(name: &str) -> FakeRepo {
    FakeRepo::new(name).with_file(".github/baseline.yml", "layers: [base]\n")
}

/// A definition whose base layer syncs `LICENSE` with `content`.
fn license(content: &str) -> DefinitionDir {
    DefinitionDir::new().file("layers/base/synced/LICENSE", content)
}

/// An org whose repo `drifted` got PR #1 from the check, replacing its MIT
/// license with the baseline's.
fn reported() -> FakeOrg {
    let mut org =
        FakeOrg::new("whmade").with_repo(adopted("drifted").with_file("LICENSE", "MIT License\n"));
    license("Apache License\n").check(&mut org, &[]);
    org
}

/// The commits of PR `number` of the org's only repo.
fn commits(org: &FakeOrg, number: u64) -> Vec<PullRequestCommit> {
    let repo = &org.list_repos().expect("repos")[0];
    org.list_pull_request_commits(repo, number)
        .expect("commits")
}

#[test]
fn the_checks_commit_ends_in_a_trailer_naming_its_own_tree() {
    let org = reported();

    let [commit] = &commits(&org, 1)[..] else {
        panic!("{:?}", commits(&org, 1))
    };
    assert_eq!(
        commit.message,
        format!(
            "Update LICENSE to the baseline\n\nBaseline-Tree: {}",
            commit.tree
        )
    );
    assert!(commit.is_the_checks());
}

#[test]
fn a_commit_someone_else_pushes_is_not_the_checks() {
    let mut org = reported();

    org.push(
        "drifted",
        BRANCH,
        &[("LICENSE", "Apache License, edited\n")],
    );

    let [check, pushed] = &commits(&org, 1)[..] else {
        panic!("{:?}", commits(&org, 1))
    };
    assert!(check.is_the_checks());
    assert!(!pushed.is_the_checks());
}

#[test]
fn the_checks_commit_amended_by_someone_else_is_not_the_checks_though_it_keeps_the_trailer() {
    let mut org = reported();

    org.amend(
        "drifted",
        BRANCH,
        &[("LICENSE", "Apache License, edited\n")],
    );

    let [amended] = &commits(&org, 1)[..] else {
        panic!("{:?}", commits(&org, 1))
    };
    assert!(amended.message.contains("\n\nBaseline-Tree: "));
    assert!(!amended.is_the_checks());
}

#[test]
fn a_branch_update_fails_once_someone_pushed_after_the_check_found_the_head() {
    let mut org = reported();
    let repo = org.list_repos().expect("repos").remove(0);
    let head = commits(&org, 1)[0].sha.clone();
    org.push(
        "drifted",
        BRANCH,
        &[("LICENSE", "Apache License, edited\n")],
    );
    let before = org.clone();
    let update = BranchUpdate {
        branch: BRANCH.to_string(),
        head,
        commit: Commit {
            message: "Refresh".to_string(),
            files: [("LICENSE".to_string(), "Apache License 2.0\n".to_string())].into(),
        },
        deleted: Vec::new(),
    };

    let error = org
        .update_branch(&repo, &update)
        .expect_err("no fast forward");

    assert!(error.to_string().contains("not a fast forward"), "{error}");
    assert_eq!(org, before);
}
