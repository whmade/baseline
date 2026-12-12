mod common;

use baseline::github::Setting;
use baseline::github::fake::{FakeOrg, FakeRepo};
use common::{DefinitionDir, SummaryRow, summary_row};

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
             Diverge by adding this exception to `.github/baseline.yml`:\n\
             \n\
             ```yaml\n\
             exceptions:\n\
             \x20 - check: setting:has_wiki\n\
             \x20   expected: true\n\
             \x20   reason: <why this repo differs>\n\
             ```\n"
        ),
        "{}",
        issue.body
    );
    for expected in [
        "### `setting:delete_branch_on_merge`\n\nExpected `true`, actual `false`.\n",
        "Settings > General > Pull Requests > \"Automatically delete head branches\"",
        "gh api -X PATCH repos/whmade/fresh -F delete_branch_on_merge=true\n",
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
    let mut org = FakeOrg::new("whmade")
        .with_repo(FakeRepo::new("adopted").with_file(".github/baseline.yml", "layers: [base]\n"));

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
