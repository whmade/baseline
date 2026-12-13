#[allow(
    dead_code,
    reason = "each test crate uses its own subset of the helpers"
)]
mod common;

use std::path::Path;

use baseline::github::Setting;
use baseline::github::fake::{FakeOrg, FakeRepo};
use common::{DefinitionDir, SummaryRow, run_check, summary_row};
use sentry::test::with_captured_events;

#[test]
fn the_base_layer_prescribes_the_settings_of_the_spec() {
    let mut org = FakeOrg::new("whmade")
        .with_release("baseline", "v1.0.0")
        .with_repo(
            FakeRepo::new("fresh")
                .with_setting(Setting::AllowSquashMerge, false)
                .with_setting(Setting::DefaultWorkflowPermissions, "write")
                .with_setting(Setting::DependabotAlerts, false),
        );
    let definition = Path::new(env!("CARGO_MANIFEST_DIR"));

    let (result, out) = run_check(definition, &mut org, &["--dry-run"]);

    result.expect("check succeeds");
    assert!(
        out.contains(
            "Would open bundle issue \"Adopt the baseline settings\" with 23 settings:\n\
             - setting:has_wiki (expected false, actual true)\n\
             - setting:has_projects (expected false, actual true)\n\
             - setting:allow_merge_commit (expected false, actual true)\n\
             - setting:allow_squash_merge (expected true, actual false)\n\
             - setting:squash_merge_commit_title (expected PR_TITLE, actual COMMIT_OR_PR_TITLE)\n\
             - setting:squash_merge_commit_message (expected PR_BODY, actual COMMIT_MESSAGES)\n\
             - setting:allow_rebase_merge (expected false, actual true)\n\
             - setting:allow_update_branch (expected true, actual false)\n\
             - setting:allow_auto_merge (expected true, actual false)\n\
             - setting:delete_branch_on_merge (expected true, actual false)\n\
             - setting:default_workflow_permissions (expected read, actual write)\n\
             - setting:private_vulnerability_reporting (expected true, actual false)\n\
             - setting:dependabot_alerts (expected true, actual false)\n\
             - setting:dependabot_security_updates (expected true, actual false)\n\
             - setting:secret_scanning (expected enabled, actual disabled)\n\
             - setting:secret_scanning_push_protection (expected enabled, actual disabled)\n"
        ),
        "{out}"
    );
}

fn row(newly_reported: usize) -> SummaryRow {
    SummaryRow {
        layers: "base".to_string(),
        drift_found: newly_reported,
        newly_reported,
        already_reported: 0,
        ignored_by_exception: 0,
        warnings: 0,
    }
}

fn wiki_off() -> DefinitionDir {
    DefinitionDir::new().file(
        "layers/base/settings.yml",
        "has_wiki: false\nhas_projects: false\n",
    )
}

#[test]
fn an_open_bundle_issue_suppresses_a_new_one() {
    let definition = wiki_off();
    let mut org = FakeOrg::new("whmade").with_repo(FakeRepo::new("fresh"));
    definition.check(&mut org, &[]);

    let out = definition.check(&mut org, &[]);

    assert_eq!(org.issues("fresh").len(), 1, "{:#?}", org.issues("fresh"));
    assert!(
        out.contains(
            "Already reported in #1:\n\
             - setting:has_wiki (expected false, actual true)\n\
             - setting:has_projects (expected false, actual true)\n"
        ),
        "{out}"
    );
    let already = SummaryRow {
        newly_reported: 0,
        already_reported: 2,
        ..row(2)
    };
    assert_eq!(summary_row(&out, "fresh"), Some(already), "{out}");
}

#[test]
fn a_closed_bundle_issue_is_reported_again_while_settings_still_differ() {
    let definition = wiki_off();
    let mut org = FakeOrg::new("whmade").with_repo(FakeRepo::new("fresh"));
    definition.check(&mut org, &[]);
    org.close_issue("fresh", 1);

    let out = definition.check(&mut org, &[]);

    let [closed, reopened] = org.issues("fresh") else {
        panic!("{:#?}", org.issues("fresh"))
    };
    assert!(!closed.open);
    assert!(reopened.open);
    assert_eq!(reopened.body, closed.body);
    assert_eq!(summary_row(&out, "fresh"), Some(row(2)), "{out}");
}

#[test]
fn an_issue_the_check_did_not_open_does_not_suppress_the_bundle_issue() {
    let definition = wiki_off();
    let mut org = FakeOrg::new("whmade")
        .with_repo(FakeRepo::new("fresh").with_issue("Adopt the baseline settings", "Mine."));

    let out = definition.check(&mut org, &[]);

    assert_eq!(org.issues("fresh").len(), 2, "{:#?}", org.issues("fresh"));
    assert_eq!(summary_row(&out, "fresh"), Some(row(2)), "{out}");
}

#[test]
fn the_open_bundle_pr_and_bundle_issue_each_cover_and_hold_back_their_own_drift() {
    let license = ("layers/base/synced/LICENSE", "Apache License\n");
    let mut org = FakeOrg::new("whmade").with_repo(FakeRepo::new("fresh"));
    DefinitionDir::new()
        .file(license.0, license.1)
        .file("layers/base/settings.yml", "has_wiki: false\n")
        .check(&mut org, &[]);
    let after_first_run = org.clone();

    let out = wiki_off().file(license.0, license.1).check(&mut org, &[]);

    assert_eq!(org, after_first_run, "{out}");
    assert!(
        out.contains(
            "Already reported in #1:\n- file:LICENSE (missing)\n\n\
             Already reported in #2:\n- setting:has_wiki (expected false, actual true)\n\n\
             Waits for #2 to be closed:\n\
             - setting:has_projects (expected false, actual true)\n"
        ),
        "{out}"
    );
}

#[test]
fn a_new_repo_gets_one_issue_saying_how_to_comply_or_diverge_for_each_differing_setting() {
    let definition = DefinitionDir::new().file(
        "layers/base/settings.yml",
        "has_wiki: false\nallow_squash_merge: true\ndelete_branch_on_merge: true\n",
    );
    let mut org = FakeOrg::new("whmade").with_repo(FakeRepo::new("fresh"));
    let settings = org.settings("fresh").clone();

    let out = definition.check(&mut org, &[]);

    let [issue] = org.issues("fresh") else {
        panic!("{:#?}", org.issues("fresh"))
    };
    assert_eq!(issue.title, "Adopt the baseline settings");
    assert!(issue.open);
    assert!(
        issue.body.contains(
            "### `setting:has_wiki`\n\
             \n\
             Expected `false`, actual `true`.\n\
             \n\
             Comply in the GitHub UI under Settings > General > Features > \"Wikis\", or run:\n\
             \n\
             ```sh\n\
             gh api -X PATCH repos/whmade/fresh -F has_wiki=false\n\
             ```\n\
             \n\
             ### `setting:delete_branch_on_merge`\n"
        ),
        "{}",
        issue.body
    );
    for expected in [
        "### `setting:delete_branch_on_merge`\n\nExpected `true`, actual `false`.\n",
        "Settings > General > Pull Requests > \"Automatically delete head branches\"",
        "gh api -X PATCH repos/whmade/fresh -F delete_branch_on_merge=true\n",
        "\n## Diverge\n\n\
         To keep a setting as it is, add an exception for its check id with \
         your reason to `.github/baseline.yml`, under its `exceptions:` key \
         if it already has one:\n\n```yaml\nexceptions:\n",
        "  - check: setting:delete_branch_on_merge\n    expected: false\n",
    ] {
        assert!(issue.body.contains(expected), "{expected}\n{}", issue.body);
    }
    assert!(!issue.body.contains("allow_squash_merge"), "{}", issue.body);
    assert!(
        out.contains("Opened #1: bundle issue \"Adopt the baseline settings\" with 2 settings:\n"),
        "{out}"
    );
    assert_eq!(summary_row(&out, "fresh"), Some(row(2)), "{out}");
    assert_eq!(org.settings("fresh"), &settings);
}

#[test]
fn the_exceptions_a_bundle_issue_offers_paste_together_into_one_baseline_file() {
    let definition = DefinitionDir::new().file(
        "layers/base/settings.yml",
        "has_wiki: false\ndelete_branch_on_merge: true\n",
    );
    let mut org = FakeOrg::new("whmade").with_repo(FakeRepo::new("fresh"));

    definition.check(&mut org, &[]);

    let body = &org.issues("fresh")[0].body;
    let pasted: String = body
        .split("```yaml\n")
        .skip(1)
        .map(|block| block.split_once("```").expect("closed block").0)
        .collect();
    assert_eq!(
        pasted,
        "exceptions:\n\
         \x20 - check: setting:has_wiki\n\
         \x20   expected: true\n\
         \x20   reason: <why this repo differs>\n\
         \x20 - check: setting:delete_branch_on_merge\n\
         \x20   expected: false\n\
         \x20   reason: <why this repo differs>\n",
        "{body}"
    );
    serde_norway::from_str::<serde_norway::Value>(&pasted).expect("valid YAML");
}

#[test]
fn the_issue_sets_the_squash_commit_message_together_with_its_title() {
    let definition = DefinitionDir::new().file(
        "layers/base/settings.yml",
        "squash_merge_commit_title: PR_TITLE\n\
         squash_merge_commit_message: PR_BODY\n\
         default_workflow_permissions: read\n",
    );
    let mut org = FakeOrg::new("whmade").with_repo(
        FakeRepo::new("fresh").with_setting(Setting::DefaultWorkflowPermissions, "write"),
    );

    definition.check(&mut org, &[]);

    let body = &org.issues("fresh")[0].body;
    for expected in [
        "### `setting:squash_merge_commit_title`\n\n\
         Expected `PR_TITLE`, actual `COMMIT_OR_PR_TITLE`.\n",
        "\ngh api -X PATCH repos/whmade/fresh -f squash_merge_commit_title=PR_TITLE\n",
        "### `setting:squash_merge_commit_message`\n\n\
         Expected `PR_BODY`, actual `COMMIT_MESSAGES`.\n",
        "\ngh api -X PATCH repos/whmade/fresh \
         -f squash_merge_commit_title=PR_TITLE -f squash_merge_commit_message=PR_BODY\n",
        "\"Allow squash merging\" > default commit message",
        "### `setting:default_workflow_permissions`\n\nExpected `read`, actual `write`.\n",
        "under Settings > Actions > General > \"Workflow permissions\", or run",
        "\ngh api -X PUT repos/whmade/fresh/actions/permissions/workflow \
         -f default_workflow_permissions=read\n",
        "  - check: setting:default_workflow_permissions\n    expected: write\n",
    ] {
        assert!(body.contains(expected), "{expected}\n{body}");
    }
}

#[test]
fn the_issue_keeps_the_squash_commit_title_if_the_baseline_has_none() {
    let definition = DefinitionDir::new().file(
        "layers/base/settings.yml",
        "squash_merge_commit_message: COMMIT_MESSAGES\n",
    );
    let mut org = FakeOrg::new("whmade")
        .with_repo(FakeRepo::new("fresh").with_setting(Setting::SquashMergeCommitMessage, "BLANK"));

    definition.check(&mut org, &[]);

    let command = "\ngh api -X PATCH repos/whmade/fresh \
                   -f squash_merge_commit_title=$(gh api repos/whmade/fresh \
                   --jq .squash_merge_commit_title) \
                   -f squash_merge_commit_message=COMMIT_MESSAGES\n";
    let body = &org.issues("fresh")[0].body;
    assert!(body.contains(command), "{body}");
}

#[test]
fn the_issue_turns_security_features_on_and_off_where_github_keeps_them() {
    let definition = DefinitionDir::new().file(
        "layers/base/settings.yml",
        "private_vulnerability_reporting: true\n\
         dependabot_alerts: true\n\
         dependabot_security_updates: false\n\
         secret_scanning: enabled\n\
         secret_scanning_push_protection: enabled\n",
    );
    let mut org = FakeOrg::new("whmade").with_repo(
        FakeRepo::new("fresh")
            .with_setting(Setting::DependabotAlerts, false)
            .with_setting(Setting::DependabotSecurityUpdates, true),
    );

    definition.check(&mut org, &[]);

    let body = &org.issues("fresh")[0].body;
    let security = "under Settings > Advanced Security >";
    for expected in [
        &format!("{security} \"Private vulnerability reporting\", or run"),
        "\ngh api -X PUT repos/whmade/fresh/private-vulnerability-reporting\n",
        &format!("{security} \"Dependabot alerts\", or run"),
        "\ngh api -X PUT repos/whmade/fresh/vulnerability-alerts\n",
        &format!("{security} \"Dependabot security updates\", or run"),
        "\ngh api -X DELETE repos/whmade/fresh/automated-security-fixes\n",
        "### `setting:secret_scanning`\n\nExpected `enabled`, actual `disabled`.\n",
        &format!("{security} \"Secret Protection\", or run"),
        "\ngh api -X PATCH repos/whmade/fresh \
         -f 'security_and_analysis[secret_scanning][status]=enabled'\n",
        &format!("{security} \"Secret Protection\" > \"Push protection\", or run"),
        "\ngh api -X PATCH repos/whmade/fresh \
         -f 'security_and_analysis[secret_scanning_push_protection][status]=enabled'\n",
    ] {
        assert!(body.contains(expected), "{expected}\n{body}");
    }
}

#[test]
fn settings_github_free_hides_on_a_private_repo_are_warnings_not_issue_entries() {
    let definition = DefinitionDir::new().file(
        "layers/base/settings.yml",
        "has_wiki: false\n\
         allow_auto_merge: true\n\
         private_vulnerability_reporting: true\n\
         secret_scanning: enabled\n\
         secret_scanning_push_protection: enabled\n",
    );
    let mut org = FakeOrg::new("whmade").with_repo(FakeRepo::new("hidden").private());

    let out = definition.check(&mut org, &[]);

    let [issue] = org.issues("hidden") else {
        panic!("{:#?}", org.issues("hidden"))
    };
    assert!(
        issue.body.contains("### `setting:has_wiki`"),
        "{}",
        issue.body
    );
    for name in [
        "allow_auto_merge",
        "private_vulnerability_reporting",
        "secret_scanning",
        "secret_scanning_push_protection",
    ] {
        assert!(!issue.body.contains(name), "{name}\n{}", issue.body);
        assert!(
            out.contains(&format!(
                "Warning: setting:{name} not checked: \
                 GitHub Free doesn't offer it on private repos\n"
            )),
            "{out}"
        );
    }
    let warned = SummaryRow {
        warnings: 4,
        ..row(1)
    };
    assert_eq!(summary_row(&out, "hidden"), Some(warned), "{out}");
}

fn alerts_and_wiki() -> DefinitionDir {
    DefinitionDir::new().file(
        "layers/base/settings.yml",
        "has_wiki: false\ndependabot_alerts: true\n",
    )
}

#[test]
fn a_setting_the_plan_refuses_on_a_private_repo_is_a_warning() {
    let definition = alerts_and_wiki();
    let mut org = FakeOrg::new("whmade").with_repo(
        FakeRepo::new("hidden")
            .private()
            .refusing(Setting::DependabotAlerts),
    );

    let mut out = String::new();
    let events = with_captured_events(|| out = definition.check(&mut org, &[]));

    assert_eq!(events.len(), 0);
    let body = &org.issues("hidden")[0].body;
    assert!(!body.contains("dependabot_alerts"), "{body}");
    assert!(
        out.contains("Warning: setting:dependabot_alerts not checked"),
        "{out}"
    );
    let warned = SummaryRow {
        warnings: 1,
        ..row(1)
    };
    assert_eq!(summary_row(&out, "hidden"), Some(warned), "{out}");
}

#[test]
fn a_setting_the_plan_refuses_on_a_public_repo_fails_the_run() {
    let definition = alerts_and_wiki();
    let mut org =
        FakeOrg::new("whmade").with_repo(FakeRepo::new("open").refusing(Setting::DependabotAlerts));

    let error = definition.check_error(&mut org, &[]);

    assert!(
        error
            .starts_with("checking whmade/open: reading setting:dependabot_alerts: GitHub refused"),
        "{error}"
    );
    assert!(org.issues("open").is_empty(), "{:#?}", org.issues("open"));
}

#[test]
fn a_new_repo_whose_settings_all_match_gets_no_issue() {
    let definition = DefinitionDir::new().file(
        "layers/base/settings.yml",
        "has_wiki: false\nallow_squash_merge: true\n",
    );
    let mut org = FakeOrg::new("whmade")
        .with_repo(FakeRepo::new("tidy").with_setting(Setting::HasWiki, false));

    let out = definition.check(&mut org, &[]);

    assert!(org.issues("tidy").is_empty(), "{:#?}", org.issues("tidy"));
    assert_eq!(summary_row(&out, "tidy"), Some(row(0)), "{out}");
}

#[test]
fn dry_run_on_a_new_repo_lists_each_differing_setting_in_the_bundle_issue() {
    let definition = DefinitionDir::new().file(
        "layers/base/settings.yml",
        "has_wiki: false\nallow_squash_merge: true\nallow_rebase_merge: false\n",
    );
    let mut org = FakeOrg::new("whmade").with_repo(FakeRepo::new("fresh"));
    let before = org.clone();

    let out = definition.check(&mut org, &["--dry-run"]);

    assert!(
        out.contains(
            "Would open bundle issue \"Adopt the baseline settings\" with 2 settings:\n\
             - setting:has_wiki (expected false, actual true)\n\
             - setting:allow_rebase_merge (expected false, actual true)\n"
        ),
        "{out}"
    );
    let row = SummaryRow {
        layers: "base".to_string(),
        drift_found: 2,
        newly_reported: 2,
        already_reported: 0,
        ignored_by_exception: 0,
        warnings: 0,
    };
    assert_eq!(summary_row(&out, "fresh"), Some(row), "{out}");
    assert_eq!(org, before);
}

#[test]
fn dry_run_on_an_adopted_repo_lists_one_issue_per_differing_setting() {
    let definition = DefinitionDir::new().file(
        "layers/base/settings.yml",
        "has_wiki: false\nallow_rebase_merge: false\n",
    );
    let mut org = FakeOrg::new("whmade").with_repo(
        FakeRepo::new("adopted")
            .with_file(".github/baseline.yml", "release: v1.0.0\nlayers: [base]\n"),
    );

    let out = definition.check(&mut org, &["--dry-run"]);

    assert!(
        out.contains(
            "Would open issue for setting:has_wiki (expected false, actual true)\n\n\
             Would open issue for setting:allow_rebase_merge (expected false, actual true)\n\n"
        ),
        "{out}"
    );
}

#[test]
fn a_setting_the_check_does_not_know_fails_the_run() {
    let definition = DefinitionDir::new().file("layers/base/settings.yml", "has_wikis: false\n");
    let mut org = FakeOrg::new("whmade").with_repo(FakeRepo::new("fresh"));

    let error = definition.check_error(&mut org, &["--dry-run"]);

    assert!(error.contains("unknown variant `has_wikis`"), "{error}");
}
