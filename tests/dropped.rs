//! What the check does with its open PRs when the baseline drops or retires
//! a file they add, change or delete, or when that file is no drift anymore.

#[allow(
    dead_code,
    reason = "each test crate uses its own subset of the helpers"
)]
mod common;

use std::collections::BTreeMap;

use baseline::github::fake::{FakeOrg, FakeRepo};
use baseline::github::{GitHub, PullRequestCommit};
use common::{DefinitionDir, refresh_only};

fn files(entries: &[(&str, &str)]) -> BTreeMap<String, String> {
    let entries = entries.iter();
    entries
        .map(|(p, c)| (p.to_string(), c.to_string()))
        .collect()
}

/// A repo whose default branch has a baseline file.
fn adopted(name: &str) -> FakeRepo {
    FakeRepo::new(name).with_file(".github/baseline.yml", "release: v1.0.0\nlayers: [base]\n")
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
    let exception = "release: v1.0.0\nlayers: [base]\nexceptions:\n  - check: file:renovate.json\n    \
                     reason: this repo keeps Renovate\n";
    org.commit("keeping", &[(".github/baseline.yml", Some(exception))]);
    let before = org.clone();

    let out = retired.check(&mut org, &[]);

    assert_eq!(org, before, "{out}");
}

/// The numbers of the open PRs of the org's only repo.
fn open_prs(org: &FakeOrg) -> Vec<u64> {
    let repo = &org.list_repos().expect("repos")[0];
    let prs = org.list_open_pull_requests(repo).expect("PRs").into_iter();
    prs.map(|pr| pr.number).collect()
}

/// An org whose adopted repo `drifted` got PR #1 for its missing
/// `SECURITY.md`.
fn security_reported() -> FakeOrg {
    let repo = adopted("drifted").with_file("LICENSE", "Apache License\n");
    let mut org = FakeOrg::new("whmade").with_repo(repo);
    license_and_security().check(&mut org, &[]);
    org
}

#[test]
fn an_untouched_pr_for_a_file_the_baseline_drops_or_retires_is_closed_with_a_comment() {
    for definition in [license(), security_retired()] {
        let mut org = security_reported();
        let before = org.clone();
        let closed = "#1: PR for file:SECURITY.md (no longer in the baseline)\n\n";

        let dry = definition.check(&mut org, &["--dry-run"]);

        assert_eq!(org, before, "{dry}");
        assert!(dry.contains(&format!("Would close {closed}")), "{dry}");

        let out = definition.check(&mut org, &[]);

        assert!(out.contains(&format!("Closed {closed}")), "{out}");
        assert!(open_prs(&org).is_empty(), "{out}");
        assert_eq!(
            org.comments("drifted", 1),
            [
                "The baseline no longer has `SECURITY.md` for this repo, so this PR has nothing \
                 left to change. The check closes it and keeps its branch \
                 `baseline/file-SECURITY-md`, which you can delete."
            ]
        );
    }
}

/// A definition whose base layer syncs `paths` as one file group, each with
/// its path as content.
fn group(paths: &[&str]) -> DefinitionDir {
    let files = DefinitionDir::new().file(
        "layers/base/groups.yml",
        &format!("- files: [{}]\n", paths.join(", ")),
    );
    paths.iter().fold(files, |files, path| {
        files.file(&format!("layers/base/synced/{path}"), path)
    })
}

/// An org whose adopted repo `drifted` got the stack #1, #2, #3 for the
/// files `a`, `b` and `c`.
fn stacked() -> FakeOrg {
    let mut org = FakeOrg::new("whmade").with_repo(adopted("drifted"));
    group(&["a", "b", "c"]).check(&mut org, &[]);
    org
}

#[test]
fn of_a_stack_the_prs_for_dropped_files_with_no_other_pr_on_them_are_closed() {
    for (kept, open) in [
        (&["a", "b"][..], &[1, 2][..]),
        (&["a"], &[1]),
        (&["other"], &[4]),
    ] {
        let mut org = stacked();
        let branches = ["baseline/file-a", "baseline/file-b"];
        let before = branches.map(|branch| org.branch("drifted", branch).cloned());

        let out = group(kept).check(&mut org, &[]);

        assert_eq!(open_prs(&org), open, "{out}");
        let after = branches.map(|branch| org.branch("drifted", branch).cloned());
        assert_eq!(after, before, "{out}");
    }
}

#[test]
fn a_pr_for_a_dropped_file_stays_open_without_a_change_while_another_is_stacked_on_it() {
    let mut org = stacked();
    let definition = group(&["a", "c"]);

    let dry = definition.check(&mut org, &["--dry-run"]);
    let out = definition.check(&mut org, &[]);

    let comment = "The baseline no longer has `b` for this repo, so this PR has nothing left to \
                   change. It stays open because other PRs are stacked on it: merge it together \
                   with them.";
    assert!(
        dry.contains(&format!(
            "Would comment on #2: {comment}\n\nWould refresh #2: "
        )),
        "{dry}"
    );
    assert_eq!(open_prs(&org), [1, 2, 3], "{out}");
    assert_eq!(org.comments("drifted", 2), [comment], "{out}");
    assert_eq!(org.pull_request_files("drifted", 2), files(&[]), "{out}");
    assert_eq!(
        org.pull_request_files("drifted", 3),
        files(&[("c", "c")]),
        "{out}"
    );
    let top = org.branch("drifted", "baseline/file-c").expect("a branch");
    assert!(!top.contains_key("b"), "{out}");

    let refreshed = org.clone();
    let again = definition.check(&mut org, &[]);
    assert_eq!(org, refreshed, "{again}");

    org.close_pull_request("drifted", 3);
    let after = group(&["a"]).check(&mut org, &[]);
    assert_eq!(open_prs(&org), [1], "{after}");
}

#[test]
fn a_pr_for_a_dropped_file_with_someone_elses_commit_stays_as_it_is_and_so_does_the_one_below() {
    let mut org = stacked();
    org.push("drifted", "baseline/file-c", &[("c", "ours")]);
    let before = org.clone();

    let out = group(&["a"]).check(&mut org, &[]);

    assert_eq!(org, before, "{out}");
}

#[test]
fn a_file_only_a_failed_run_brought_back_below_a_pr_is_dropped_again_without_an_error() {
    let mut org = stacked();
    let definition = group(&["a", "c"]);
    definition.check(&mut org, &[]);
    // `b` was back in the baseline for a run that failed before it wrote #3.
    refresh_only(&mut org, 2, &[("b", "b")]);

    let out = definition.check(&mut org, &[]);

    assert_eq!(org.pull_request_files("drifted", 2), files(&[]), "{out}");
    let top = org.pull_request_files("drifted", 3);
    assert_eq!(top, files(&[("c", "c")]), "{out}");
}

/// A definition whose base layer syncs `X` with `content`.
fn syncing_x(content: &str) -> DefinitionDir {
    DefinitionDir::new().file("layers/base/synced/X", content)
}

/// A definition whose base layer retires `X`.
fn retiring_x() -> DefinitionDir {
    DefinitionDir::new().file("layers/base/retired.yml", "- path: X\n")
}

#[test]
fn an_untouched_pr_is_closed_with_a_comment_once_the_baseline_has_the_repos_version() {
    for opened_by in [retiring_x(), syncing_x("baseline\n")] {
        let mut org = FakeOrg::new("whmade").with_repo(adopted("drifted").with_file("X", "own\n"));
        opened_by.check(&mut org, &[]);
        assert_eq!(open_prs(&org), [1]);
        let before = org.clone();
        let mut touched = org.clone();
        touched.push("drifted", "baseline/file-X", &[("Y", "ours\n")]);
        let touched_before = touched.clone();
        let definition = syncing_x("own\n");
        let closed = "#1: PR for file:X (no drift anymore)\n\n";

        let dry = definition.check(&mut org, &["--dry-run"]);

        assert_eq!(org, before, "{dry}");
        assert!(dry.contains(&format!("Would close {closed}")), "{dry}");

        let out = definition.check(&mut org, &[]);

        assert!(out.contains(&format!("Closed {closed}")), "{out}");
        assert!(open_prs(&org).is_empty(), "{out}");
        assert_eq!(
            org.comments("drifted", 1),
            [
                "The baseline accepts the default branch's `X`, so this PR has nothing left \
                 to change. The check closes it and keeps its branch `baseline/file-X`, which you \
                 can delete."
            ]
        );

        definition.check(&mut touched, &[]);
        assert_eq!(touched, touched_before);
    }
}

#[test]
fn an_untouched_pr_for_a_starter_file_is_closed_once_the_repo_has_its_own() {
    let starter = DefinitionDir::new().file("layers/base/starter/X", "Fill me in\n");
    let mut org = FakeOrg::new("whmade").with_repo(adopted("drifted"));
    starter.check(&mut org, &[]);
    assert_eq!(open_prs(&org), [1]);
    org.commit("drifted", &[("X", Some("own\n"))]);

    let out = starter.check(&mut org, &[]);

    assert!(open_prs(&org).is_empty(), "{out}");
}

#[test]
fn a_file_the_untouched_bundle_pr_changed_is_restored_once_the_baseline_has_the_repos_version() {
    let license = |content| syncing_x(content).file("layers/base/synced/LICENSE", "Apache\n");
    let mut org =
        FakeOrg::new("whmade").with_repo(FakeRepo::new("drifted").with_file("X", "own\n"));
    license("baseline\n").check(&mut org, &[]);
    let before = org.clone();
    let definition = license("own\n");
    let refreshed = "#1: bundle PR \"Adopt the baseline\", updating 1 file:\n\
                     - file:X (no drift anymore)\n\n";

    let dry = definition.check(&mut org, &["--dry-run"]);

    assert_eq!(org, before, "{dry}");
    assert!(dry.contains(&format!("Would refresh {refreshed}")), "{dry}");

    let out = definition.check(&mut org, &[]);

    assert!(out.contains(&format!("Refreshed {refreshed}")), "{out}");
    let bundle = org.branch("drifted", "baseline/adopt").expect("the branch");
    assert_eq!(
        (&*bundle["X"], &*bundle["LICENSE"]),
        ("own\n", "Apache\n"),
        "{out}"
    );
    let body = &org.pull_requests("drifted")[0].body;
    assert!(
        body.contains("check id:\n\n- file:LICENSE (missing)\n\n"),
        "{body}"
    );
    assert_eq!(open_prs(&org), [1], "{out}");
}

#[test]
fn an_untouched_bundle_pr_with_nothing_left_to_change_is_closed() {
    let mut org = FakeOrg::new("whmade").with_repo(FakeRepo::new("drifted"));
    let opened_by = license_and_security().file("layers/base/synced/X", "x\n");
    let opened_by = opened_by.file("layers/base/synced/Y", "y\n");
    opened_by.check(&mut org, &[]);
    org.commit("drifted", &[("LICENSE", Some("Apache License\n"))]);
    let before = org.clone();
    let closed = "#1: bundle PR \"Adopt the baseline\"\n\n";

    let dry = license().check(&mut org, &["--dry-run"]);

    assert_eq!(org, before, "{dry}");
    assert!(dry.contains(&format!("Would close {closed}")), "{dry}");

    let out = license().check(&mut org, &[]);

    assert!(out.contains(&format!("Closed {closed}")), "{out}");
    assert!(open_prs(&org).is_empty(), "{out}");
    let reason = "The baseline no longer has `SECURITY.md`, `X` and `Y` for this repo and \
                  accepts the default branch's `LICENSE`, so this PR has nothing left to change. ";
    assert!(
        org.comments("drifted", 1)[0].starts_with(reason),
        "{:?}",
        org.comments("drifted", 1)
    );
}

#[test]
fn drift_that_waited_for_a_bundle_pr_with_nothing_left_goes_into_the_next_one() {
    let mut org = FakeOrg::new("whmade").with_repo(FakeRepo::new("drifted"));
    syncing_x("baseline\n").check(&mut org, &[]);

    let closed = license().check(&mut org, &[]);
    assert!(open_prs(&org).is_empty(), "{closed}");
    let out = license().check(&mut org, &[]);

    assert_eq!(open_prs(&org), [2], "{closed}{out}");
    let file = [("LICENSE", "Apache License\n")];
    assert_eq!(org.pull_request_files("drifted", 2), files(&file), "{out}");
}
