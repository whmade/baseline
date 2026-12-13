#[allow(
    dead_code,
    reason = "each test crate uses its own subset of the helpers"
)]
mod common;

use baseline::github::fake::{DependabotPr, FakeOrg, FakeRepo};
use baseline::monitoring;
use common::DefinitionDir;
use sentry::test::with_captured_events;

/// A definition with one synced file, whose ruleset requires `ci`.
fn definition() -> DefinitionDir {
    DefinitionDir::new()
        .file("layers/base/synced/LICENSE", "Apache License\n")
        .file(
            "layers/base/ruleset.json",
            r#"{"name": "baseline", "rules": [{"type": "required_status_checks", "parameters": {
                "required_status_checks": [{"context": "ci"}]
            }}]}"#,
        )
}

#[test]
fn the_merger_shows_private_repos_prs_only_by_their_status() {
    let secret = FakeRepo::new("secret")
        .private()
        .with_dependabot_pull_request(DependabotPr::new("Bump serde", "c1"))
        .with_check_run("c1", "ci", Some("success"))
        .with_dependabot_pull_request(DependabotPr::new("Bump clap", "c2"))
        .with_dependabot_pull_request(DependabotPr::new("Add a feature", "c3").by("someone"));
    let mut org = FakeOrg::new("whmade")
        .with_repo(FakeRepo::new("app"))
        .with_repo(secret);

    let out = definition().automerge(&mut org, &["--hide-private"]);

    assert_eq!(org.merges("secret"), [(1, "c1")], "{out}");
    let expected = "## whmade/app\n\nRequired checks: ci\n\nNo open PRs.\n\n\
                    ## Summary\n\n| repo | PR | status |\n| --- | --- | --- |\n\
                    | private repo | hidden | merged |\n\
                    | private repo | hidden | skipped: not ready |\n";
    assert_eq!(out, expected);
}

#[test]
fn the_check_reports_drift_to_private_repos_but_shows_only_its_counts() {
    let secret = FakeRepo::new("secret").private();
    let broken = FakeRepo::new("broken")
        .private()
        .with_file(".github/baseline.yml", "layers: [base, go]\n");
    let mut org = FakeOrg::new("whmade")
        .with_repo(FakeRepo::new("app").with_file(".github/baseline.yml", "layers: []\n"))
        .with_repo(secret)
        .with_repo(broken);

    let out = definition().check(&mut org, &["--hide-private"]);

    assert_eq!(org.pull_requests("secret").len(), 1, "{out}");
    assert_eq!(org.issues("broken").len(), 1, "{out}");
    let (sections, summary) = out.split_once("## Summary").expect("a run summary");
    assert_eq!(
        sections,
        "## whmade/app\n\nAdopted repo, layers: none (opted out)\n\n"
    );
    let rows: Vec<&str> = summary.lines().skip(4).collect();
    assert_eq!(
        rows,
        [
            "| app | none (opted out) | 0 | 0 | 0 | 0 | 0 |",
            "| private repo | hidden | 1 | 1 | 0 | 0 | 0 |",
            "| private repo | hidden | 1 | 1 | 0 | 0 | 1 |",
        ]
    );
}

#[test]
fn a_run_that_fails_on_a_private_repo_names_it_to_sentry_only() {
    let secret = FakeRepo::new("secret")
        .private()
        .with_dependabot_pull_request(DependabotPr::new("Bump serde", "c1"))
        .failing_check_runs("GET /repos/whmade/secret/commits/c1/check-runs");
    let mut org = FakeOrg::new("whmade").with_repo(secret);

    let (result, out) = definition().run_automerge(&mut org, &["--hide-private"]);
    let error = result.expect_err("the run fails");
    let events = with_captured_events(|| monitoring::report_failed_run(&error));

    assert_eq!(
        format!("{error:#}"),
        "merging the PRs of a private repo failed: Sentry, if on, or a local \
         --dry-run without --hide-private has the details"
    );
    assert_eq!(out, "\n## Summary\n\nNo open Dependabot PRs.\n");
    let [event] = events.try_into().expect("one event");
    let chain: Vec<&str> = event
        .exception
        .iter()
        .filter_map(|error| error.value.as_deref())
        .collect();
    assert_eq!(
        chain,
        [
            "GET /repos/whmade/secret/commits/c1/check-runs",
            "merging the PRs of whmade/secret"
        ]
    );
    assert_eq!(
        *event.fingerprint,
        ["failed run", "merging the PRs of", "whmade/secret"]
    );
}
