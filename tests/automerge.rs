#[allow(
    dead_code,
    reason = "each test crate uses its own subset of the helpers"
)]
mod common;

use baseline::github::PullRequestCommit;
use baseline::github::fake::{DependabotPr, FakeOrg, FakeRepo, GITHUB_ACTIONS, dependabot_commit};
use common::DefinitionDir;
use sentry::test::with_captured_events;
use serde_json::{Value, json};

/// A ruleset that requires the checks `contexts`.
fn ruleset(contexts: &[&str]) -> String {
    let checks: Vec<Value> = contexts.iter().map(|c| json!({"context": c})).collect();
    let ruleset = json!({
        "name": "baseline",
        "rules": [{"type": "required_status_checks", "parameters": {
            "strict_required_status_checks_policy": false,
            "required_status_checks": checks,
        }}],
    });
    ruleset.to_string()
}

/// A definition whose ruleset requires `ci-summary` and `news / check`.
fn definition() -> DefinitionDir {
    DefinitionDir::new().file(
        "layers/base/ruleset.json",
        &ruleset(&["ci-summary", "news / check"]),
    )
}

/// `repo` with both required checks of `definition()` passed on commit
/// `sha`.
fn green(repo: FakeRepo, sha: &str) -> FakeRepo {
    repo.with_check_run(sha, "ci-summary", Some("success"))
        .with_check_run(sha, "news / check", Some("success"))
}

/// Commit `sha`, authored by `author`, a GitHub login or `None` if GitHub
/// matched no account, and committed by `committer`.
fn commit(sha: &str, author: Option<&str>, committer: &str, verified: bool) -> PullRequestCommit {
    PullRequestCommit {
        author: author.map(str::to_string),
        committer: Some(committer.to_string()),
        verified,
        ..dependabot_commit(sha)
    }
}

/// A baseline file with layer `base` and the exception `exception`.
fn baseline_file(exception: &str) -> String {
    format!(
        "release: v1.0.0\nlayers: [base]\nexceptions:\n  - check: ruleset:required_status_checks\n{exception}"
    )
}

/// The run summary's heading and the head of its table.
const SUMMARY: &str = "## Summary\n\n| repo | PR | status |\n| --- | --- | --- |\n";

/// The run summary's row of PR `number` of `repo`, titled `title`.
fn row(repo: &str, number: u64, title: &str, status: &str) -> String {
    let link = format!("[#{number} {title}](https://github.com/whmade/{repo}/pull/{number})");
    format!("| {repo} | {link} | {status} |\n")
}

#[test]
fn each_repo_requires_the_checks_of_the_standard_ruleset_of_its_layers() {
    let definition = definition().file("layers/rust/ruleset.json", &ruleset(&["ci-summary"]));
    let mut org = FakeOrg::new("whmade")
        .with_repo(FakeRepo::new("app"))
        .with_repo(FakeRepo::new("rusty").with_file("Cargo.toml", "[package]\n"))
        .with_repo(FakeRepo::new("old").archived());

    let out = definition.automerge(&mut org, &[]);

    let expected = "## whmade/app\n\nRequired checks: ci-summary, news / check\n\n\
                    No open PRs.\n\n\
                    ## whmade/rusty\n\nRequired checks: ci-summary\n\n\
                    No open PRs.\n\n\
                    ## Summary\n\nNo open update PRs.\n";
    assert_eq!(out, expected);
}

#[test]
fn a_repo_requires_the_checks_its_exception_expects() {
    let exception = "    expected: [ci-summary, e2e]\n    reason: e2e must gate merges here\n";
    let file = baseline_file(exception);
    let repo = FakeRepo::new("app")
        .with_file(".github/baseline.yml", &file)
        .with_dependabot_pull_request(DependabotPr::new("Bump serde", "c1"))
        .with_check_run("c1", "ci-summary", Some("success"))
        .with_check_run("c1", "e2e", Some("success"))
        .with_check_run("c1", "news / check", Some("failure"))
        .with_dependabot_pull_request(DependabotPr::new("Bump clap", "c2"))
        .with_check_run("c2", "ci-summary", Some("success"))
        .with_check_run("c2", "e2e", Some("failure"))
        .with_check_run("c2", "news / check", Some("success"));
    let mut org = FakeOrg::new("whmade").with_repo(repo);

    let out = definition().automerge(&mut org, &[]);

    assert_eq!(org.merges("app"), [(1, "c1")], "{out}");
    let expected = "## whmade/app\n\nRequired checks: ci-summary, e2e\n\n\
                    - Merged #1 \"Bump serde\" at c1\n\
                    - Skipped #2 \"Bump clap\": required checks failed: e2e\n";
    assert!(out.contains(expected), "{out}");
}

#[test]
fn a_repo_requires_the_checks_of_the_release_it_follows_not_those_of_a_newer_one() {
    let release =
        |checks: &[&str]| DefinitionDir::new().file("layers/base/ruleset.json", &ruleset(checks));
    let (old, new) = (release(&["ci-summary"]), release(&["ci-summary", "lint"]));
    let repo = FakeRepo::new("app")
        .with_file(".github/baseline.yml", "release: v1.0.0\nlayers: [base]\n")
        .with_dependabot_pull_request(DependabotPr::new("Bump serde", "c1"))
        .with_check_run("c1", "ci-summary", Some("success"));
    let mut org = FakeOrg::new("whmade")
        .with_release("baseline", "v1.1.0")
        .with_repo(repo);

    let releases = [("v1.0.0", &old), ("v1.1.0", &new)];
    let out = new.run_with_releases("automerge", &releases, &mut org, &[]);

    assert_eq!(org.merges("app"), [(1, "c1")], "{out}");
}

#[test]
fn a_repo_that_ignores_the_required_checks_or_opts_out_requires_none() {
    let ignoring = baseline_file("    reason: no CI here\n");
    let mut org = FakeOrg::new("whmade")
        .with_repo(FakeRepo::new("ignoring").with_file(".github/baseline.yml", &ignoring))
        .with_repo(FakeRepo::new("opted-out").with_file(".github/baseline.yml", "layers: []\n"));

    let out = definition().automerge(&mut org, &[]);

    assert!(
        out.contains("## whmade/ignoring\n\nRequired checks: none\n"),
        "{out}"
    );
    assert!(
        out.contains("## whmade/opted-out\n\nRequired checks: none\n"),
        "{out}"
    );
}

#[test]
fn a_repo_with_an_invalid_baseline_file_requires_unknown_checks() {
    let mut org = FakeOrg::new("whmade")
        .with_repo(FakeRepo::new("unreadable").with_file(".github/baseline.yml", "layers: ["))
        .with_repo(FakeRepo::new("unknown-layer").with_file(
            ".github/baseline.yml",
            "release: v1.0.0\nlayers: [base, go]\n",
        ))
        .with_repo(
            FakeRepo::new("no-release").with_file(".github/baseline.yml", "layers: [base]\n"),
        )
        .with_repo(
            FakeRepo::new("unknown-release")
                .with_file(".github/baseline.yml", "release: v9.9.9\nlayers: [base]\n"),
        )
        .with_repo(FakeRepo::new("wrong-value").with_file(
            ".github/baseline.yml",
            &baseline_file("    expected: true\n    reason: no CI here\n"),
        ))
        .with_repo(FakeRepo::new("no-reason").with_file(
            ".github/baseline.yml",
            &baseline_file("    expected: [ci-summary]\n"),
        ));

    let out = definition().automerge(&mut org, &[]);

    for repo in [
        "unreadable",
        "unknown-layer",
        "no-release",
        "unknown-release",
        "wrong-value",
        "no-reason",
    ] {
        let expected =
            format!("## whmade/{repo}\n\nRequired checks: unknown, the baseline file is invalid\n");
        assert!(out.contains(&expected), "{expected}\n{out}");
    }
}

#[test]
fn an_unknown_check_id_or_a_refused_addition_leaves_the_required_checks_known() {
    let file = "release: v1.0.0\nlayers: [base]\nadditions:\n  gone.yml: more\n\
                exceptions:\n  - check: file:gone.yml\n    reason: Not ours\n";
    let repo = FakeRepo::new("app").with_file(".github/baseline.yml", file);
    let mut org = FakeOrg::new("whmade").with_repo(repo);

    let out = definition().automerge(&mut org, &[]);

    let expected = "## whmade/app\n\nRequired checks: ci-summary, news / check\n";
    assert!(out.contains(expected), "{out}");
}

#[test]
fn a_dependabot_pr_whose_required_checks_passed_is_squash_merged_at_the_head_it_checked() {
    // Skipped passes, and checks that aren't required don't count.
    let repo = FakeRepo::new("app")
        .with_dependabot_pull_request(DependabotPr::new("Bump serde", "c1"))
        .with_check_run("c1", "ci-summary", Some("success"))
        .with_check_run("c1", "news / check", Some("skipped"))
        .with_check_run("c1", "e2e", Some("failure"))
        .with_check_run("c1", "coverage", None);
    let mut org = FakeOrg::new("whmade").with_repo(repo);

    let out = definition().automerge(&mut org, &[]);

    assert_eq!(org.merges("app"), [(1, "c1")], "{out}");
    let expected = "Required checks: ci-summary, news / check\n\n\
                    - Merged #1 \"Bump serde\" at c1\n\n";
    assert!(out.contains(expected), "{out}");
}

#[test]
fn a_dry_run_says_what_it_would_merge_and_writes_nothing() {
    let repo = FakeRepo::new("app")
        .with_dependabot_pull_request(DependabotPr::new("Bump serde", "c1"))
        .with_dependabot_pull_request(DependabotPr::new("Bump clap", "c2"));
    let mut org = FakeOrg::new("whmade").with_repo(green(repo, "c1"));
    let before = org.clone();

    let out = definition().automerge(&mut org, &["--dry-run"]);

    assert_eq!(org, before);
    let expected = "- Would merge #1 \"Bump serde\" at c1\n\
                    - Skipped #2 \"Bump clap\": required checks pending: ci-summary, news / check\n";
    assert!(out.contains(expected), "{out}");
}

#[test]
fn a_pr_with_a_failing_or_pending_required_check_is_skipped_with_the_check() {
    let repo = FakeRepo::new("app")
        .with_dependabot_pull_request(DependabotPr::new("Bump serde", "c1"))
        // A failure fails the check even beside a pass or a pending run.
        .with_check_run("c1", "ci-summary", Some("cancelled"))
        .with_check_run("c1", "ci-summary", Some("success"))
        .with_check_run("c1", "news / check", None)
        .with_dependabot_pull_request(DependabotPr::new("Bump clap", "c2"))
        .with_check_run("c2", "ci-summary", None)
        .with_check_run("c2", "news / check", Some("success"))
        // A required check that never reported is pending too.
        .with_dependabot_pull_request(DependabotPr::new("Bump tempfile", "c3"))
        .with_check_run("c3", "ci-summary", Some("success"));
    let mut org = FakeOrg::new("whmade").with_repo(repo);

    let out = definition().automerge(&mut org, &[]);

    assert!(org.merges("app").is_empty(), "{out}");
    for expected in [
        "- Skipped #1 \"Bump serde\": required checks failed: ci-summary\n",
        "- Skipped #2 \"Bump clap\": required checks pending: ci-summary\n",
        "- Skipped #3 \"Bump tempfile\": required checks pending: news / check\n",
    ] {
        assert!(out.contains(expected), "{expected}\n{out}");
    }
}

#[test]
fn without_known_required_checks_no_pr_is_merged() {
    let pr = || DependabotPr::new("Bump serde", "c1");
    let opted_out = FakeRepo::new("opted-out")
        .with_file(".github/baseline.yml", "layers: []\n")
        .with_dependabot_pull_request(pr());
    let invalid = FakeRepo::new("invalid")
        .with_file(".github/baseline.yml", "layers: [")
        .with_dependabot_pull_request(pr());
    let mut org = FakeOrg::new("whmade")
        .with_repo(green(opted_out, "c1"))
        .with_repo(green(invalid, "c1"));

    let out = definition().automerge(&mut org, &[]);

    assert!(org.merges("opted-out").is_empty(), "{out}");
    assert!(org.merges("invalid").is_empty(), "{out}");
    for expected in [
        "## whmade/opted-out\n\nRequired checks: none\n\n\
         - Skipped #1 \"Bump serde\": no checks are required\n",
        "- Skipped #1 \"Bump serde\": the required checks are unknown\n",
    ] {
        assert!(out.contains(expected), "{expected}\n{out}");
    }
}

#[test]
fn of_the_checks_prs_only_an_untampered_update_of_the_release_is_merged() {
    let update =
        |sha| DependabotPr::of_the_check("Update baseline to v1.4.0", sha, "release:v1.4.0");
    let drift = DependabotPr::of_the_check("Update LICENSE to the baseline", "c2", "file:LICENSE");
    let forged = update("c3").by("whme");
    let withdrawn = DependabotPr::of_the_check("Update baseline to v1.5.0", "c7", "release:v1.5.0");
    let edited = update("c4").with_commit(commit("c5", Some("whme"), "web-flow", true));
    let repo = FakeRepo::new("app")
        .with_dependabot_pull_request(update("c1"))
        .with_dependabot_pull_request(drift)
        .with_dependabot_pull_request(forged)
        .with_dependabot_pull_request(edited)
        .with_dependabot_pull_request(update("c6").draft())
        .with_dependabot_pull_request(withdrawn);
    let shas = ["c1", "c2", "c3", "c5", "c6", "c7"];
    let exception = "exceptions:\n  - check: release:v1.4.0\n    reason: Busy\n";
    let file = format!("release: v1.0.0\nlayers: [base]\n{exception}");
    let excepted = FakeRepo::new("busy")
        .with_file(".github/baseline.yml", &file)
        .with_dependabot_pull_request(update("c1"));
    let mut org = FakeOrg::new("whmade")
        .with_release("baseline", "v1.4.0")
        .with_repo(shas.into_iter().fold(repo, green))
        .with_repo(green(excepted, "c1"));

    let out = definition().automerge(&mut org, &[]);

    assert_eq!(org.merges("app"), [(1, "c1")], "{out}");
    for expected in [
        "- Skipped #2 \"Update LICENSE to the baseline\": opened by whmade-baseline[bot] and no update\n",
        "- Skipped #3 \"Update baseline to v1.4.0\": opened by whme and no update\n",
        "commit c5 is authored by whme, not whmade-baseline[bot]\n",
        "- Skipped #5 \"Update baseline to v1.4.0\": a draft\n",
        "- Skipped #6 \"Update baseline to v1.5.0\": not to the latest release, or an exception ignores it\n",
        "- Skipped #1 \"Update baseline to v1.4.0\": not to the latest release, or an exception ignores it\n",
        "| app | [#1 Update baseline to v1.4.0](https://github.com/whmade/app/pull/1) | merged |\n",
    ] {
        assert!(out.contains(expected), "{expected}\n{out}");
    }
}

#[test]
fn a_pr_that_isnt_dependabots_own_update_is_skipped_with_the_reason() {
    let pr = |title: &str, sha: &str| DependabotPr::new(title, sha);
    let mut repo = FakeRepo::new("app")
        .with_branch("tidy", &[("README.md", "# app\n")])
        .with_pull_request("tidy", "Tidy the README", "")
        .with_dependabot_pull_request(pr("Bump serde", "c2").by("whme"))
        .with_dependabot_pull_request(pr("Bump clap", "c3").based_on("1.2-maintenance"))
        .with_dependabot_pull_request(pr("Bump anyhow", "c4").labeled(&["rust"]))
        .with_dependabot_pull_request(pr("Bump tempfile", "c5").draft());
    for sha in ["c2", "c3", "c4", "c5"] {
        repo = green(repo, sha);
    }
    let mut org = FakeOrg::new("whmade").with_repo(repo);

    let out = definition().automerge(&mut org, &[]);

    assert!(org.merges("app").is_empty(), "{out}");
    for expected in [
        "- Skipped #1 \"Tidy the README\": opened by whme and no update\n",
        "- Skipped #2 \"Bump serde\": opened by whme and no update\n",
        "- Skipped #3 \"Bump clap\": based on 1.2-maintenance, not the default branch main\n",
        "- Skipped #4 \"Bump anyhow\": not labeled dependencies\n",
        "- Skipped #5 \"Bump tempfile\": a draft\n",
    ] {
        assert!(out.contains(expected), "{expected}\n{out}");
    }
}

#[test]
fn a_pr_from_a_fork_or_with_a_commit_not_made_by_dependabot_is_skipped() {
    let pr = |title: &str| DependabotPr::new(title, "c1");
    let web_edit = commit("c2", Some("whme"), "web-flow", true);
    let unsigned = commit("c3", Some("dependabot[bot]"), "web-flow", false);
    let rebased = commit("c4", Some("dependabot[bot]"), "whme", true);
    let unknown = commit("c5", None, "web-flow", true);
    let repo = FakeRepo::new("app")
        .with_dependabot_pull_request(pr("Bump serde").from_fork())
        .with_dependabot_pull_request(pr("Bump clap").with_commit(web_edit))
        .with_dependabot_pull_request(pr("Bump anyhow").with_commit(unsigned))
        .with_dependabot_pull_request(pr("Bump tempfile").with_commit(rebased))
        .with_dependabot_pull_request(pr("Bump toml").with_commit(unknown));
    let repo = ["c1", "c2", "c3", "c4", "c5"].into_iter().fold(repo, green);
    let mut org = FakeOrg::new("whmade").with_repo(repo);

    let out = definition().automerge(&mut org, &[]);

    assert!(org.merges("app").is_empty(), "{out}");
    for expected in [
        "- Skipped #1 \"Bump serde\": its head branch is in a fork\n",
        "- Skipped #2 \"Bump clap\": commit c2 is authored by whme, not dependabot[bot]\n",
        "- Skipped #3 \"Bump anyhow\": commit c3 has no verified signature\n",
        "- Skipped #4 \"Bump tempfile\": commit c4 is committed by whme, not GitHub\n",
        "- Skipped #5 \"Bump toml\": commit c5 is authored by an unknown account, not dependabot[bot]\n",
    ] {
        assert!(out.contains(expected), "{expected}\n{out}");
    }
}

#[test]
fn a_pr_with_more_commits_than_github_lists_is_skipped() {
    let pr = (2..=251).fold(DependabotPr::new("Bump serde", "c1"), |pr, n| {
        pr.with_commit(dependabot_commit(&format!("c{n}")))
    });
    let repo = FakeRepo::new("app").with_dependabot_pull_request(pr);
    let mut org = FakeOrg::new("whmade").with_repo(green(repo, "c251"));

    let out = definition().automerge(&mut org, &[]);

    let expected = "- Skipped #1 \"Bump serde\": GitHub lists at most 250 of its commits\n";
    assert!(out.contains(expected), "{out}");
}

#[test]
fn a_pr_whose_head_moves_before_the_merge_is_left_to_the_next_run() {
    let moved = DependabotPr::new("Bump serde", "c1").pushed_before_merge(dependabot_commit("c2"));
    let repo = FakeRepo::new("app")
        .with_dependabot_pull_request(moved)
        .with_dependabot_pull_request(DependabotPr::new("Bump clap", "c3"));
    // c2 is green too, so a retry would merge it.
    let repo = ["c1", "c2", "c3"].into_iter().fold(repo, green);
    let mut org = FakeOrg::new("whmade").with_repo(repo);

    let out = definition().automerge(&mut org, &[]);

    assert_eq!(org.merges("app"), [(2, "c3")], "{out}");
    let expected = "- Skipped #1 \"Bump serde\": its head moved after the merger checked c1, \
                    so GitHub refused the merge\n";
    assert!(out.contains(expected), "{out}");

    let out = definition().automerge(&mut org, &[]);

    assert_eq!(org.merges("app"), [(1, "c2"), (2, "c3")], "{out}");
}

#[test]
fn a_pr_whose_merge_fails_is_skipped_with_the_error_and_the_run_goes_on() {
    // GitHub's message may span lines.
    let ruleset =
        "Repository rule violations found\n\nRequired status check \"e2e\" is expected.\n";
    let pr = |title: &str, sha: &str| DependabotPr::new(title, sha);
    let app = FakeRepo::new("app")
        .with_dependabot_pull_request(
            pr("Bump serde", "c1").unmergeable("Pull Request is not mergeable"),
        )
        .with_dependabot_pull_request(pr("Bump clap", "c2").unmergeable(ruleset))
        .with_dependabot_pull_request(pr("Bump anyhow", "c3").failing_merge("502 Bad Gateway"))
        .with_dependabot_pull_request(pr("Bump toml", "c4"));
    let lib = FakeRepo::new("lib").with_dependabot_pull_request(pr("Bump toml", "c1"));
    let mut org = FakeOrg::new("whmade")
        .with_repo(["c1", "c2", "c3", "c4"].into_iter().fold(app, green))
        .with_repo(green(lib, "c1"));

    let out = definition().automerge(&mut org, &[]);

    assert_eq!(org.merges("app"), [(4, "c4")], "{out}");
    assert_eq!(org.merges("lib"), [(1, "c1")], "{out}");
    let expected = "- Skipped #1 \"Bump serde\": GitHub refused the merge: Pull Request is not \
                    mergeable\n\
                    - Skipped #2 \"Bump clap\": GitHub refused the merge: Repository rule \
                    violations found: Required status check \"e2e\" is expected.\n\
                    - Skipped #3 \"Bump anyhow\": the merge request failed: 502 Bad Gateway\n\
                    - Merged #4 \"Bump toml\" at c4\n\n\
                    ## whmade/lib\n\nRequired checks: ci-summary, news / check\n\n\
                    - Merged #1 \"Bump toml\" at c1\n";
    assert!(out.contains(expected), "{out}");
}

#[test]
fn only_a_pr_the_merger_tried_to_merge_and_couldnt_is_reported_to_sentry() {
    let pr = |title: &str, sha: &str| DependabotPr::new(title, sha);
    let app = FakeRepo::new("app")
        .with_dependabot_pull_request(pr("Bump serde", "c1"))
        .with_dependabot_pull_request(
            pr("Bump clap", "c2").pushed_before_merge(dependabot_commit("c9")),
        )
        .with_dependabot_pull_request(pr("Bump anyhow", "c3").failing_merge("502 Bad Gateway"))
        .with_dependabot_pull_request(pr("Bump toml", "c4"));
    let org = FakeOrg::new("whmade").with_repo(["c1", "c2", "c3"].into_iter().fold(app, green));

    let dry_run = with_captured_events(|| {
        definition().automerge(&mut org.clone(), &["--dry-run"]);
    });
    let events = with_captured_events(|| {
        definition().automerge(&mut org.clone(), &[]);
    });

    assert_eq!(dry_run.len(), 0);
    let messages: Vec<_> = events.iter().flat_map(|event| &event.message).collect();
    let moved = "merging whmade/app#2 failed: its head moved after the merger checked c2, \
                 so GitHub refused the merge";
    let failed = "merging whmade/app#3 failed: the merge request failed: 502 Bad Gateway";
    assert_eq!(messages, [moved, failed]);
    for event in &events {
        assert_eq!(*event.fingerprint, ["failed merge", "whmade/app"]);
    }
}

#[test]
fn the_run_summary_says_for_each_dependabot_pr_what_the_run_did_with_it() {
    let pr = |title: &str, sha: &str| DependabotPr::new(title, sha);
    let app = FakeRepo::new("app")
        .with_dependabot_pull_request(pr("Bump serde", "c1"))
        .with_dependabot_pull_request(
            pr("Bump clap", "c2").pushed_before_merge(dependabot_commit("c9")),
        )
        .with_dependabot_pull_request(
            pr("Bump anyhow", "c3").unmergeable("Pull Request is not mergeable"),
        )
        .with_dependabot_pull_request(pr("Bump toml", "c4"))
        .with_branch("tidy", &[("README.md", "# app\n")])
        .with_pull_request("tidy", "Tidy the README", "");
    let lib = FakeRepo::new("lib").with_dependabot_pull_request(pr("Bump toml", "c1").draft());
    let org = FakeOrg::new("whmade")
        .with_repo(["c1", "c2", "c3"].into_iter().fold(app, green))
        .with_repo(green(lib, "c1"));

    let out = definition().automerge(&mut org.clone(), &[]);
    let dry_run = definition().automerge(&mut org.clone(), &["--dry-run"]);

    // The maintainer's own PR #5 gets no row.
    let failed = "skipped: error trying to merge";
    let not_ready = "skipped: not ready";
    let summary = |merged: &str, moved: &str, refused: &str| {
        [
            SUMMARY.to_string(),
            row("app", 1, "Bump serde", merged),
            row("app", 2, "Bump clap", moved),
            row("app", 3, "Bump anyhow", refused),
            row("app", 4, "Bump toml", not_ready),
            row("lib", 1, "Bump toml", not_ready),
        ]
        .concat()
    };
    let expected = format!("\n\n{}", summary("merged", failed, failed));
    assert!(out.ends_with(&expected), "{out}");
    let would = "would merge";
    let expected = format!("\n\n{}", summary(would, would, would));
    assert!(dry_run.ends_with(&expected), "{dry_run}");
}

#[test]
fn a_run_without_dependabot_prs_says_so_in_place_of_the_summary_table() {
    let repo = FakeRepo::new("app")
        .with_branch("tidy", &[("README.md", "# app\n")])
        .with_pull_request("tidy", "Tidy the README", "")
        .with_dependabot_pull_request(DependabotPr::new("Bump serde", "c2").by("whme"));
    let mut org = FakeOrg::new("whmade").with_repo(green(repo, "c2"));

    let out = definition().automerge(&mut org, &[]);

    let expected = "- Skipped #2 \"Bump serde\": opened by whme and no update\n\n\
                    ## Summary\n\nNo open update PRs.\n";
    assert!(out.ends_with(expected), "{out}");
}

#[test]
fn a_run_that_fails_sums_up_what_it_did_before() {
    let app =
        FakeRepo::new("app").with_dependabot_pull_request(DependabotPr::new("Bump serde", "c1"));
    let broken = FakeRepo::new("broken")
        .with_dependabot_pull_request(DependabotPr::new("Bump clap", "c1"))
        .failing_check_runs("502 Bad Gateway");
    let mut org = FakeOrg::new("whmade")
        .with_repo(green(app, "c1"))
        .with_repo(broken);

    let (result, out) = definition().run_automerge(&mut org, &[]);

    let error = format!("{:#}", result.expect_err("automerge fails"));
    assert_eq!(error, "merging the PRs of whmade/broken: 502 Bad Gateway");
    assert_eq!(org.merges("app"), [(1, "c1")], "{out}");
    let expected = format!("\n{SUMMARY}{}", row("app", 1, "Bump serde", "merged"));
    assert!(out.ends_with(&expected), "{out}");
}

#[test]
fn a_check_pinned_to_an_app_needs_its_run_and_another_check_also_takes_a_status() {
    let ruleset = json!({
        "name": "baseline",
        "rules": [{"type": "required_status_checks", "parameters": {
            "strict_required_status_checks_policy": false,
            "required_status_checks": [
                {"context": "ci-summary", "integration_id": GITHUB_ACTIONS},
                {"context": "news / check"},
            ],
        }}],
    });
    let definition = DefinitionDir::new().file("layers/base/ruleset.json", &ruleset.to_string());
    let pr = |title: &str, sha: &str| DependabotPr::new(title, sha);
    let repo = FakeRepo::new("app")
        // Neither another app's run nor a status passes the pinned check.
        .with_dependabot_pull_request(pr("Bump serde", "c1"))
        .with_app_check_run(42, "c1", "ci-summary", Some("success"))
        .with_status("c1", "ci-summary", "success")
        .with_check_run("c1", "news / check", Some("success"))
        // A context's newest status counts.
        .with_dependabot_pull_request(pr("Bump clap", "c2"))
        .with_check_run("c2", "ci-summary", Some("success"))
        .with_status("c2", "news / check", "failure")
        .with_status("c2", "news / check", "success")
        .with_dependabot_pull_request(pr("Bump anyhow", "c3"))
        .with_check_run("c3", "ci-summary", Some("success"))
        .with_status("c3", "news / check", "success")
        .with_status("c3", "news / check", "pending")
        .with_dependabot_pull_request(pr("Bump toml", "c4"))
        .with_check_run("c4", "ci-summary", Some("success"))
        .with_status("c4", "news / check", "error");
    // A check the exception expects keeps the pin the baseline gives it.
    let declared = baseline_file("    expected: [ci-summary, e2e]\n    reason: e2e gates\n");
    let declaring = FakeRepo::new("declaring")
        .with_file(".github/baseline.yml", &declared)
        .with_dependabot_pull_request(pr("Bump serde", "c1"))
        .with_app_check_run(42, "c1", "ci-summary", Some("success"))
        .with_status("c1", "e2e", "success");
    let mut org = FakeOrg::new("whmade").with_repo(repo).with_repo(declaring);

    let out = definition.automerge(&mut org, &[]);

    assert_eq!(org.merges("app"), [(2, "c2")], "{out}");
    assert!(org.merges("declaring").is_empty(), "{out}");
    for expected in [
        "- Skipped #1 \"Bump serde\": required checks pending: ci-summary\n",
        "- Skipped #3 \"Bump anyhow\": required checks pending: news / check\n",
        "- Skipped #4 \"Bump toml\": required checks failed: news / check\n",
        "## whmade/declaring\n\nRequired checks: ci-summary, e2e\n\n\
         - Skipped #1 \"Bump serde\": required checks pending: ci-summary\n",
    ] {
        assert!(out.contains(expected), "{expected}\n{out}");
    }
}
