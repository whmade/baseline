#[allow(
    dead_code,
    reason = "each test crate uses its own subset of the helpers"
)]
mod common;

use baseline::github::fake::{FakeOrg, FakeRepo};
use baseline::github::{BranchUpdate, Commit, GitHub, PullRequestCommit};
use common::{DefinitionDir, SummaryRow, summary_row};

const BRANCH: &str = "baseline/file-LICENSE";

/// A repo whose default branch has a baseline file.
fn adopted(name: &str) -> FakeRepo {
    FakeRepo::new(name).with_file(".github/baseline.yml", "layers: [base]\n")
}

/// A row of a repo with only the base layer, without exceptions or warnings.
fn row(drift_found: usize, newly_reported: usize, already_reported: usize) -> SummaryRow {
    SummaryRow {
        layers: "base".to_string(),
        drift_found,
        newly_reported,
        already_reported,
        ignored_by_exception: 0,
        warnings: 0,
    }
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
        merged: None,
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

#[test]
fn a_changed_synced_file_refreshes_the_untouched_pr_instead_of_opening_another() {
    let mut org = reported();
    let main = org.branch("drifted", "main").cloned();

    let out = license("Apache License 2.0\n").check(&mut org, &[]);

    let [pr] = org.pull_requests("drifted")[..] else {
        panic!("{out}")
    };
    let files = org.pull_request_files("drifted", pr.number);
    assert_eq!(
        files,
        [("LICENSE".into(), "Apache License 2.0\n".into())].into()
    );
    let [_, refresh] = &commits(&org, 1)[..] else {
        panic!("{out}")
    };
    assert!(refresh.is_the_checks(), "{}", refresh.message);
    assert!(
        out.contains(
            "Already reported in #1:\n- file:LICENSE (differs)\n\n\
             Refreshed #1: PR for file:LICENSE (differs)\n\n"
        ),
        "{out}"
    );
    assert_eq!(summary_row(&out, "drifted"), Some(row(1, 0, 1)), "{out}");
    assert_eq!(org.branch("drifted", "main").cloned(), main);
}

#[test]
fn a_dry_run_shows_the_refresh_and_writes_nothing() {
    let mut org = reported();
    let before = org.clone();

    let out = license("Apache License 2.0\n").check(&mut org, &["--dry-run"]);

    assert_eq!(org, before, "{out}");
    assert!(
        out.contains("Would refresh #1: PR for file:LICENSE (differs)\n\n"),
        "{out}"
    );
    assert_eq!(summary_row(&out, "drifted"), Some(row(1, 0, 1)), "{out}");
}

#[test]
fn a_pr_with_someone_elses_commit_is_left_as_is_and_still_counts_as_already_reported() {
    let mut org = reported();
    org.push("drifted", BRANCH, &[("LICENSE", "Apache License, ours\n")]);
    let before = org.clone();

    let out = license("Apache License 2.0\n").check(&mut org, &[]);

    assert_eq!(org, before, "{out}");
    assert!(
        out.contains("Already reported in #1:\n- file:LICENSE (differs)\n\n## Summary"),
        "{out}"
    );
    assert_eq!(summary_row(&out, "drifted"), Some(row(1, 0, 1)), "{out}");
}

#[test]
fn an_untouched_pr_whose_file_the_baseline_still_renders_the_same_is_not_rewritten() {
    let mut org = reported();
    let before = org.clone();
    let definition =
        license("Apache License\n").file("layers/base/synced/SECURITY.md", "Report privately.\n");

    let out = definition.check(&mut org, &[]);

    assert_eq!(commits(&org, 1), commits(&before, 1));
    assert!(
        out.contains("Opened #2: PR for file:SECURITY.md (missing)\n"),
        "{out}"
    );
    assert!(!out.contains("Refreshed"), "{out}");
}

/// The definition of a bundle PR: a synced `LICENSE` and a security policy.
fn bundle(license_text: &str) -> DefinitionDir {
    license(license_text).file("layers/base/synced/SECURITY.md", "Report privately.\n")
}

#[test]
fn the_untouched_bundle_pr_is_refreshed_too() {
    let mut org = FakeOrg::new("whmade").with_repo(FakeRepo::new("fresh"));
    bundle("Apache License\n").check(&mut org, &[]);

    let out = bundle("Apache License 2.0\n").check(&mut org, &[]);

    let [pr] = org.pull_requests("fresh")[..] else {
        panic!("{out}")
    };
    let files = org.pull_request_files("fresh", pr.number);
    assert_eq!(
        files,
        [
            ("LICENSE".into(), "Apache License 2.0\n".into()),
            ("SECURITY.md".into(), "Report privately.\n".into()),
        ]
        .into()
    );
    let [_, refresh] = &commits(&org, 1)[..] else {
        panic!("{out}")
    };
    assert!(refresh.is_the_checks(), "{}", refresh.message);
    assert!(
        out.contains(
            "Refreshed #1: bundle PR \"Adopt the baseline\", updating 1 file:\n\
             - file:LICENSE (missing)\n\n"
        ),
        "{out}"
    );
    assert_eq!(summary_row(&out, "fresh"), Some(row(2, 0, 2)), "{out}");
}

#[test]
fn a_bundle_pr_whose_commit_someone_amended_is_left_as_is() {
    let mut org = FakeOrg::new("whmade").with_repo(FakeRepo::new("fresh"));
    bundle("Apache License\n").check(&mut org, &[]);
    org.amend("fresh", "baseline/adopt", &[("SECURITY.md", "Mail us.\n")]);
    let before = org.clone();

    let out = bundle("Apache License 2.0\n").check(&mut org, &[]);

    assert_eq!(org, before, "{out}");
    assert!(
        out.contains(
            "Already reported in #1:\n\
             - file:LICENSE (missing)\n\
             - file:SECURITY.md (missing)\n\n## Summary"
        ),
        "{out}"
    );
    assert_eq!(summary_row(&out, "fresh"), Some(row(2, 0, 2)), "{out}");
}

#[test]
fn the_bundle_pr_stays_as_is_while_drift_it_lacks_waits_for_it() {
    let mut org = FakeOrg::new("whmade").with_repo(FakeRepo::new("fresh"));
    license("Apache License\n").check(&mut org, &[]);
    let before = org.clone();

    let out = bundle("Apache License 2.0\n").check(&mut org, &[]);

    assert_eq!(org, before, "{out}");
    assert!(
        out.contains(
            "Waits for #1 to be merged or closed:\n\
             - file:SECURITY.md (missing)\n\n## Summary"
        ),
        "{out}"
    );
}

const CONFIG: &str = "changelogging.toml";
const CHECK: &str = ".github/workflows/news-fragment-check.yml";
const COMMENT: &str = ".github/workflows/post-pr-comment.yml";

/// One group of three synced files, the first with `config` as content.
fn news_group(config: &str) -> DefinitionDir {
    DefinitionDir::new()
        .file(&format!("layers/base/synced/{CONFIG}"), config)
        .file(&format!("layers/base/synced/{CHECK}"), "check\n")
        .file(&format!("layers/base/synced/{COMMENT}"), "comment\n")
        .file(
            "layers/base/groups.yml",
            &format!("- files: [{CONFIG}, {CHECK}, {COMMENT}]\n"),
        )
}

/// An org whose repo `drifted` got the stack #1, #2, #3 for the group.
fn stacked() -> FakeOrg {
    let mut org = FakeOrg::new("whmade").with_repo(adopted("drifted"));
    news_group("config\n").check(&mut org, &[]);
    org
}

/// Asserts that each PR of `stacked()` shows only its own file, whose content
/// is the given one.
fn assert_shows_only_its_own_file(org: &FakeOrg, contents: [&str; 3]) {
    for (number, (path, content)) in (1..).zip([CONFIG, CHECK, COMMENT].iter().zip(contents)) {
        let files = org.pull_request_files("drifted", number);
        assert_eq!(files, [(path.to_string(), content.to_string())].into());
    }
}

#[test]
fn a_refreshed_pr_of_a_stack_is_merged_into_each_untouched_pr_above_it() {
    let mut org = stacked();

    let out = news_group("config v2\n").check(&mut org, &[]);

    assert_shows_only_its_own_file(&org, ["config v2\n", "check\n", "comment\n"]);
    for number in [2, 3] {
        let [_, merge] = &commits(&org, number)[..] else {
            panic!("{out}")
        };
        assert!(merge.is_the_checks(), "{}", merge.message);
    }
    assert!(
        out.contains(&format!(
            "Refreshed #1: PR for file:{CONFIG} (missing)\n\n\
             Refreshed #2: PR stacked on #1\n\n\
             Refreshed #3: PR stacked on #2\n\n"
        )),
        "{out}"
    );
    assert_eq!(org.stacks("drifted"), [vec![1, 2, 3]]);
}

#[test]
fn a_pr_of_a_stack_stays_as_it_is_while_a_pr_above_it_has_someone_elses_commit() {
    let mut org = stacked();
    let check = org.pull_requests("drifted")[1].head.clone();
    org.push("drifted", &check, &[(CHECK, "check, ours\n")]);
    let before = org.clone();

    let out = news_group("config v2\n").check(&mut org, &[]);

    assert_eq!(org, before, "{out}");
    assert_eq!(summary_row(&out, "drifted"), Some(row(3, 0, 3)), "{out}");
}

/// Refreshes only PR `number` of `drifted` with `files`, merging the head of
/// the PR below if it is stacked: what a run leaves that fails before it
/// writes the PRs above.
fn refresh_only(org: &mut FakeOrg, number: u64, files: &[(&str, &str)]) {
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

#[test]
fn the_prs_above_one_refreshed_by_a_run_that_then_failed_are_refreshed_by_the_next_run() {
    let mut org = stacked();
    refresh_only(&mut org, 1, &[(CONFIG, "config v2\n")]);
    let lower = commits(&org, 1);
    let before = org.clone();
    let expected = [
        "refresh #2: PR stacked on #1\n\n",
        "refresh #3: PR stacked on #2\n\n",
    ];

    let dry = news_group("config v2\n").check(&mut org, &["--dry-run"]);

    assert_eq!(org, before, "{dry}");
    let would = expected.map(|line| format!("Would {line}")).concat();
    assert!(dry.contains(&would), "{dry}");

    let out = news_group("config v2\n").check(&mut org, &[]);

    let refreshed = expected.map(|line| line.replace("refresh", "Refreshed"));
    assert!(out.contains(&refreshed.concat()), "{out}");
    assert_eq!(commits(&org, 1), lower, "{out}");
    assert_shows_only_its_own_file(&org, ["config v2\n", "check\n", "comment\n"]);

    let in_step = org.clone();
    let again = news_group("config v2\n").check(&mut org, &[]);

    assert_eq!(org, in_step, "{again}");
}

#[test]
fn a_pr_left_behind_also_gets_the_changes_the_failed_run_made_below_it() {
    let mut org = stacked();
    refresh_only(&mut org, 1, &[(CONFIG, "config v2\n")]);
    let files = [(CONFIG, "config v2\n"), (CHECK, "check v2\n")];
    refresh_only(&mut org, 2, &files);

    news_group("config v3\n")
        .file(&format!("layers/base/synced/{CHECK}"), "check v2\n")
        .file(&format!("layers/base/synced/{COMMENT}"), "comment v3\n")
        .check(&mut org, &[]);

    assert_shows_only_its_own_file(&org, ["config v3\n", "check v2\n", "comment v3\n"]);
}

#[test]
fn a_pr_left_behind_stays_as_it_is_while_a_pr_above_it_has_someone_elses_commit() {
    let mut org = stacked();
    refresh_only(&mut org, 1, &[(CONFIG, "config v2\n")]);
    let comment = org.pull_requests("drifted")[2].head.clone();
    org.push("drifted", &comment, &[(COMMENT, "comment, ours\n")]);
    let before = org.clone();

    let out = news_group("config v2\n").check(&mut org, &[]);

    assert_eq!(org, before, "{out}");
}

#[test]
fn a_pr_from_a_branch_named_main_stacks_no_pr_on_itself() {
    let repo = adopted("drifted").with_file("LICENSE", "MIT License\n");
    let repo = repo.with_branch("main", &[]);
    let repo = repo.with_pull_request("main", "A fork's", "");
    let mut org = FakeOrg::new("whmade").with_repo(repo);
    license("Apache License\n").check(&mut org, &[]);

    let out = license("Apache License 2.0\n").check(&mut org, &[]);

    let refreshed = "Refreshed #2: PR for file:LICENSE (differs)";
    assert!(out.contains(refreshed), "{out}");
}
