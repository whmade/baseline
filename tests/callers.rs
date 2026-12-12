#[allow(
    dead_code,
    reason = "each test crate uses its own subset of the helpers"
)]
mod common;

use baseline::github::fake::{FakeOrg, FakeRepo};
use common::{DefinitionDir, summary_row};

const CALLER: &str = "layers/base/caller/.github/workflows/lint.yml.jinja";
const CALLER_TEMPLATE: &str = "\
jobs:
  lint:
    uses: whmade/baseline/.github/workflows/lint.yml@{{ baseline_release }}
";

/// The caller as a repo has it, pinned to `release`.
fn caller(release: &str, job: &str) -> String {
    format!("jobs:\n  {job}:\n    uses: whmade/baseline/.github/workflows/lint.yml@{release}\n")
}

#[test]
fn a_caller_identical_except_for_an_older_pin_is_not_drift() {
    let definition = DefinitionDir::new().file(CALLER, CALLER_TEMPLATE);
    let mut org = FakeOrg::new("whmade").with_repo(
        FakeRepo::new("pinned")
            .with_file(".github/baseline.yml", "layers: [base]\n")
            .with_file(".github/workflows/lint.yml", &caller("v0.9.0", "lint")),
    );

    let out = definition.check(&mut org, &["--dry-run"]);

    let row = summary_row(&out, "pinned").expect("a summary row");
    assert_eq!(row.drift_found, 0, "{out}");
}

#[test]
fn a_caller_whose_content_differs_beyond_the_pin_is_drift() {
    let definition = DefinitionDir::new().file(CALLER, CALLER_TEMPLATE);
    let mut org = FakeOrg::new("whmade").with_repo(
        FakeRepo::new("renamed")
            .with_file(".github/baseline.yml", "layers: [base]\n")
            .with_file(".github/workflows/lint.yml", &caller("v0.9.0", "check")),
    );

    let out = definition.check(&mut org, &["--dry-run"]);

    assert!(
        out.contains("Would open PR for file:.github/workflows/lint.yml (differs)\n"),
        "{out}"
    );
    let row = summary_row(&out, "renamed").expect("a summary row");
    assert_eq!(row.drift_found, 1, "{out}");
}

#[test]
fn a_caller_pinned_to_a_branch_instead_of_a_release_is_drift() {
    let definition = DefinitionDir::new().file(CALLER, CALLER_TEMPLATE);
    let mut org = FakeOrg::new("whmade").with_repo(
        FakeRepo::new("unpinned")
            .with_file(".github/baseline.yml", "layers: [base]\n")
            .with_file(".github/workflows/lint.yml", &caller("main", "lint")),
    );

    let out = definition.check(&mut org, &["--dry-run"]);

    let row = summary_row(&out, "unpinned").expect("a summary row");
    assert_eq!(row.drift_found, 1, "{out}");
}
