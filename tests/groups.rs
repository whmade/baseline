#[allow(
    dead_code,
    reason = "each test crate uses its own subset of the helpers"
)]
mod common;

use baseline::github::fake::{FakeOrg, FakeRepo};
use common::DefinitionDir;

/// A repo whose default branch has a baseline file.
fn adopted(name: &str) -> FakeRepo {
    FakeRepo::new(name).with_file(".github/baseline.yml", "layers: [base]\n")
}

#[test]
fn a_group_naming_a_file_its_layer_does_not_sync_fails_the_run() {
    let definition = DefinitionDir::new()
        .file("layers/base/synced/LICENSE", "Apache License\n")
        .file(
            "layers/base/caller/.github/workflows/news.yml",
            "jobs: {}\n",
        )
        .file("layers/base/starter/README.md", "# Readme\n")
        .file(
            "layers/base/groups.yml",
            "- files: [LICENSE, .github/workflows/news.yml, README.md]\n",
        );
    let mut org = FakeOrg::new("whmade").with_repo(adopted("any"));

    let error = definition.check_error(&mut org, &[]);

    assert!(
        error.contains("groups.yml names README.md, which layer base doesn't sync"),
        "{error}"
    );
}

#[test]
fn a_group_with_an_unknown_key_fails_the_run() {
    let definition = DefinitionDir::new()
        .file("layers/base/synced/LICENSE", "Apache License\n")
        .file("layers/base/groups.yml", "- file: [LICENSE]\n");
    let mut org = FakeOrg::new("whmade").with_repo(adopted("any"));

    let error = definition.check_error(&mut org, &[]);

    assert!(error.contains("unknown field `file`"), "{error}");
}

#[test]
fn a_file_in_two_groups_fails_the_run() {
    let definition = DefinitionDir::new()
        .file("layers/base/synced/LICENSE", "Apache License\n")
        .file(
            "layers/base/groups.yml",
            "- files: [LICENSE]\n- files: [LICENSE]\n",
        );
    let mut org = FakeOrg::new("whmade").with_repo(adopted("any"));

    let error = definition.check_error(&mut org, &[]);

    assert!(error.contains("groups.yml names LICENSE twice"), "{error}");
}
