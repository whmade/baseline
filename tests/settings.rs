mod common;

use baseline::github::fake::{FakeOrg, FakeRepo};
use common::{DefinitionDir, SummaryRow, summary_row};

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
