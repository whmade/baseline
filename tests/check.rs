mod common;

use baseline::github::fake::{FakeOrg, FakeRepo};
use common::DefinitionDir;

#[test]
fn dry_run_on_an_empty_new_repo_lists_every_base_file_and_writes_nothing() {
    let definition = DefinitionDir::new()
        .file("layers/base/synced/LICENSE", "Apache License\n")
        .file(
            "layers/base/synced/.github/SECURITY.md",
            "Report privately.\n",
        );
    let mut org = FakeOrg::new("whmade").with_repo(FakeRepo::new("empty"));
    let before = org.clone();

    let out = definition.check(&mut org, &["--dry-run"]);

    assert!(
        out.contains(
            "- file:.github/SECURITY.md (missing)\n\
             - file:LICENSE (missing)\n"
        ),
        "{out}"
    );
    assert_eq!(org, before);
}

#[test]
fn a_differing_synced_file_is_drift() {
    let definition = DefinitionDir::new()
        .file("layers/base/synced/LICENSE", "Apache License\n")
        .file("layers/base/synced/SECURITY.md", "Report privately.\n");
    let mut org = FakeOrg::new("whmade").with_repo(
        FakeRepo::new("mixed")
            .with_file("LICENSE", "MIT License\n")
            .with_file("SECURITY.md", "Report privately.\n"),
    );

    let out = definition.check(&mut org, &["--dry-run"]);

    assert_eq!(out, "## whmade/mixed\n\n- file:LICENSE (differs)\n");
}

#[test]
fn archived_repos_are_skipped() {
    let definition = DefinitionDir::new().file("layers/base/synced/LICENSE", "Apache License\n");
    let mut org = FakeOrg::new("whmade")
        .with_repo(FakeRepo::new("live"))
        .with_repo(FakeRepo::new("old").archived());

    let out = definition.check(&mut org, &["--dry-run"]);

    assert!(out.contains("## whmade/live\n"), "{out}");
    assert!(!out.contains("old"), "{out}");
}

#[test]
#[should_panic(expected = "extra in the baseline definition")]
fn an_unexpected_entry_in_a_layer_fails_the_run() {
    let definition = DefinitionDir::new().file("layers/base/extra/LICENSE", "Apache License\n");
    definition.check(&mut FakeOrg::new("whmade"), &["--dry-run"]);
}
