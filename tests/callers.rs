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
const CALLER_PATH: &str = ".github/workflows/lint.yml";

/// The caller as a repo has it, pinned to `release`.
fn caller(release: &str, job: &str) -> String {
    format!("jobs:\n  {job}:\n    uses: whmade/baseline/.github/workflows/lint.yml@{release}\n")
}

/// An org whose latest baseline release is v1.4.0.
fn org_with_releases() -> FakeOrg {
    FakeOrg::new("whmade").with_release("baseline", "v1.4.0")
}

/// An adopted repo following v1.3.0, with the caller `content`.
fn following_v1_3(name: &str, content: &str) -> FakeRepo {
    FakeRepo::new(name)
        .with_file(".github/baseline.yml", "release: v1.3.0\nlayers: [base]\n")
        .with_file(CALLER_PATH, content)
}

#[test]
fn a_caller_calling_the_release_the_repo_follows_is_not_drift() {
    let definition = DefinitionDir::new().file(CALLER, CALLER_TEMPLATE);
    let mut org =
        org_with_releases().with_repo(following_v1_3("pinned", &caller("v1.3.0", "lint")));

    let out = definition.check(&mut org, &["--dry-run"]);

    let row = summary_row(&out, "pinned").expect("a summary row");
    assert_eq!(row.drift_found, 0, "{out}");
}

#[test]
fn a_caller_calling_any_other_ref_gets_a_drift_pr_back_to_the_release_the_repo_follows() {
    for other in ["v1.2.0", "v1.4.0", "main"] {
        let definition = DefinitionDir::new().file(CALLER, CALLER_TEMPLATE);
        let mut org =
            org_with_releases().with_repo(following_v1_3("moved", &caller(other, "lint")));

        let out = definition.check(&mut org, &[]);

        let drift_pr = *org.pull_requests("moved").first().expect(&out);
        let files = org.pull_request_files("moved", drift_pr.number);
        assert_eq!(files.get(CALLER_PATH), Some(&caller("v1.3.0", "lint")));
    }
}

#[test]
fn a_caller_whose_content_differs_beyond_the_pin_is_drift() {
    let definition = DefinitionDir::new().file(CALLER, CALLER_TEMPLATE);
    let mut org =
        org_with_releases().with_repo(following_v1_3("renamed", &caller("v1.3.0", "check")));

    let out = definition.check(&mut org, &["--dry-run"]);

    assert!(
        out.contains("Would open PR for file:.github/workflows/lint.yml (differs)\n"),
        "{out}"
    );
    let row = summary_row(&out, "renamed").expect("a summary row");
    assert_eq!(row.drift_found, 1, "{out}");
}

#[test]
fn a_missing_caller_in_a_new_repos_bundle_is_pinned_to_the_latest_release() {
    let definition = DefinitionDir::new().file(CALLER, CALLER_TEMPLATE);
    let mut org = org_with_releases().with_repo(FakeRepo::new("fresh"));

    let out = definition.check(&mut org, &[]);

    let prs = org.pull_requests("fresh");
    assert_eq!(prs.len(), 1, "{out}");
    let files = org.pull_request_files("fresh", prs[0].number);
    assert_eq!(files.get(CALLER_PATH), Some(&caller("v1.4.0", "lint")));
}

#[test]
fn callers_without_a_baseline_release_to_pin_fail_the_run_before_writing() {
    let definition = DefinitionDir::new().file(CALLER, CALLER_TEMPLATE);
    let mut org = FakeOrg::new("whmade").with_repo(FakeRepo::new("fresh"));
    let before = org.clone();

    let error = definition.check_error(&mut org, &[]);

    assert_eq!(
        error,
        "the org's repo baseline has no release for the callers to pin"
    );
    assert_eq!(org, before);
}
