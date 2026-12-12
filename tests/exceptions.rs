#[allow(
    dead_code,
    reason = "each test crate uses its own subset of the helpers"
)]
mod common;

use baseline::github::fake::{FakeOrg, FakeRepo};
use common::{DefinitionDir, SummaryRow, summary_row};

/// A repo whose baseline file declares the base layer and `exceptions`,
/// the entries of its `exceptions:` key.
fn adopted(name: &str, exceptions: &str) -> FakeRepo {
    let file = format!("layers: [base]\nexceptions:\n{exceptions}");
    FakeRepo::new(name).with_file(".github/baseline.yml", &file)
}

fn row(found: usize, newly: usize, ignored: usize) -> SummaryRow {
    SummaryRow {
        layers: "base".to_string(),
        drift_found: found,
        newly_reported: newly,
        already_reported: 0,
        ignored_by_exception: ignored,
        warnings: 0,
    }
}

#[test]
fn an_exception_without_expected_value_ignores_the_file() {
    let definition = DefinitionDir::new()
        .file("layers/base/synced/LICENSE", "Apache License\n")
        .file("layers/base/settings.yml", "has_wiki: false\n");
    let exceptions =
        "  - check: file:LICENSE\n    reason: MIT, matching the Claude plugin ecosystem\n";
    let mut org = FakeOrg::new("whmade")
        .with_repo(adopted("plugins", exceptions).with_file("LICENSE", "MIT License\n"));

    let out = definition.check(&mut org, &[]);

    assert!(org.pull_requests("plugins").is_empty(), "{out}");
    assert_eq!(org.issues("plugins").len(), 1, "{out}");
    assert!(
        out.contains("Ignored by exception:\n- file:LICENSE (differs)\n\n"),
        "{out}"
    );
    assert_eq!(summary_row(&out, "plugins"), Some(row(1, 1, 1)), "{out}");
}

#[test]
fn an_ignored_squash_commit_title_is_left_as_it_is_by_the_message_command() {
    let definition = DefinitionDir::new().file(
        "layers/base/settings.yml",
        "squash_merge_commit_title: PR_TITLE\nsquash_merge_commit_message: PR_BODY\n",
    );
    let exceptions = "  - check: setting:squash_merge_commit_title\n    reason: commit titles\n";
    let mut org = FakeOrg::new("whmade").with_repo(adopted("titles", exceptions));

    let out = definition.check(&mut org, &[]);

    let [issue] = org.issues("titles") else {
        panic!("{out}")
    };
    assert_eq!(issue.title, "Set squash_merge_commit_message to PR_BODY");
    assert!(
        issue.body.contains(
            "gh api -X PATCH repos/whmade/titles \
             -f squash_merge_commit_title=$(gh api repos/whmade/titles --jq .squash_merge_commit_title) \
             -f squash_merge_commit_message=PR_BODY\n"
        ),
        "{}",
        issue.body
    );
    assert_eq!(summary_row(&out, "titles"), Some(row(1, 1, 1)), "{out}");
}

#[test]
fn an_ignored_setting_gives_no_warning_on_a_private_repo() {
    let definition =
        DefinitionDir::new().file("layers/base/settings.yml", "allow_auto_merge: true\n");
    let exceptions = "  - check: setting:allow_auto_merge\n    reason: GitHub Free\n";
    let mut org = FakeOrg::new("whmade").with_repo(adopted("hidden", exceptions).private());

    let out = definition.check(&mut org, &[]);

    assert!(!out.contains("Warning"), "{out}");
    assert_eq!(summary_row(&out, "hidden"), Some(row(0, 0, 0)), "{out}");
}

#[test]
fn an_exception_expecting_the_repos_value_reports_nothing() {
    let definition = DefinitionDir::new().file("layers/base/settings.yml", "has_wiki: false\n");
    let exceptions =
        "  - check: setting:has_wiki\n    expected: true\n    reason: docs live there\n";
    let mut org = FakeOrg::new("whmade").with_repo(adopted("wiki", exceptions));

    let out = definition.check(&mut org, &[]);

    assert!(org.issues("wiki").is_empty(), "{out}");
    assert_eq!(summary_row(&out, "wiki"), Some(row(0, 0, 0)), "{out}");
}

#[test]
fn a_setting_differing_from_its_expected_value_is_reported_with_that_value() {
    let definition = DefinitionDir::new().file(
        "layers/base/settings.yml",
        "default_workflow_permissions: read\n",
    );
    let exceptions = "  - check: setting:default_workflow_permissions\n    \
                      expected: write\n    reason: releases push tags\n";
    let mut org = FakeOrg::new("whmade").with_repo(adopted("tags", exceptions));

    let out = definition.check(&mut org, &[]);

    let [issue] = org.issues("tags") else {
        panic!("{out}")
    };
    assert_eq!(issue.title, "Set default_workflow_permissions to write");
    assert!(
        issue.body.contains("Expected `write`, actual `read`."),
        "{}",
        issue.body
    );
    assert!(
        issue.body.starts_with(
            "This setting of whmade/tags differs from the value `.github/baseline.yml` expects."
        ),
        "{}",
        issue.body
    );
    assert!(
        issue.body.contains(
            "Diverge by replacing this setting's exception in `.github/baseline.yml` with this \
             one and your reason:\n"
        ),
        "{}",
        issue.body
    );
}

#[test]
fn the_message_command_sends_the_squash_commit_title_the_repo_expects() {
    let definition = DefinitionDir::new().file(
        "layers/base/settings.yml",
        "squash_merge_commit_title: PR_TITLE\nsquash_merge_commit_message: PR_BODY\n",
    );
    let exceptions = "  - check: setting:squash_merge_commit_title\n    \
                      expected: COMMIT_OR_PR_TITLE\n    reason: commit titles\n";
    let mut org = FakeOrg::new("whmade").with_repo(adopted("titles", exceptions));

    let out = definition.check(&mut org, &[]);

    let [issue] = org.issues("titles") else {
        panic!("{out}")
    };
    assert!(
        issue.body.contains(
            "gh api -X PATCH repos/whmade/titles -f squash_merge_commit_title=COMMIT_OR_PR_TITLE \
             -f squash_merge_commit_message=PR_BODY\n"
        ),
        "{}",
        issue.body
    );
}
