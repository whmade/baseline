#[allow(
    dead_code,
    reason = "each test crate uses its own subset of the helpers"
)]
mod common;

use baseline::github::fake::{FakeOrg, FakeRepo};
use common::{DefinitionDir, summary_row};

const LINT: &str = ".github/workflows/lint.yml";
const PORT: &str = ".github/workflows/port.yml";

/// The call of baseline's `workflow` pinned to `release`.
fn call(workflow: &str, release: &str) -> String {
    format!("uses: whmade/baseline/.github/workflows/{workflow}.yml@{release}\n")
}

fn v1_9() -> DefinitionDir {
    DefinitionDir::new()
        .file(
            &format!("layers/base/caller/{LINT}.jinja"),
            &call("lint", "{{ baseline_release }}"),
        )
        .file("layers/base/synced/LICENSE", "MIT\n")
}

/// v1.9.0 plus a caller, a setting and a changed synced file.
fn v1_10() -> DefinitionDir {
    v1_9()
        .file(
            &format!("layers/base/caller/{PORT}.jinja"),
            &call("port", "{{ baseline_release }}"),
        )
        .file("layers/base/settings.yml", "has_wiki: false\n")
        .file("layers/base/synced/LICENSE", "Apache-2.0\n")
}

/// v1.10.0 plus a file that isn't released yet.
fn unreleased() -> DefinitionDir {
    v1_10().file("layers/base/synced/SECURITY.md", "Report it.\n")
}

/// Checks `org` with the definitions of both releases; returns the output.
fn check(org: &mut FakeOrg, args: &[&str]) -> String {
    let (old, new) = (v1_9(), v1_10());
    let releases = [("v1.9.0", &old), ("v1.10.0", &new)];
    unreleased().run_with_releases("check", &releases, org, args)
}

/// An org whose latest baseline release is v1.10.0 and whose only repo is
/// `repo`.
fn org_with(repo: FakeRepo) -> FakeOrg {
    FakeOrg::new("whmade")
        .with_release("baseline", "v1.10.0")
        .with_repo(repo)
}

/// An adopted repo with the files of v1.9.0, whose baseline file names `release`.
fn repo_following(release: &str) -> FakeRepo {
    let file = format!("release: {release}\nlayers: [base]\n");
    FakeRepo::new("app")
        .with_file(".github/baseline.yml", &file)
        .with_file(LINT, &call("lint", release))
        .with_file("LICENSE", "MIT\n")
}

#[test]
fn a_repo_is_offered_nothing_newer_than_the_release_it_follows() {
    let mut org = org_with(repo_following("v1.9.0"));

    let out = check(&mut org, &["--dry-run"]);

    let row = summary_row(&out, "app").expect("a summary row");
    assert_eq!(row.drift_found, 0, "{out}");
}

#[test]
fn once_it_follows_a_newer_release_a_repo_is_offered_the_rest_of_it() {
    let mut org = org_with(repo_following("v1.10.0"));

    let out = check(&mut org, &[]);

    let row = summary_row(&out, "app").expect("a summary row");
    assert_eq!(row.drift_found, 3, "{out}");
    let offered = org.pull_requests("app").into_iter().any(|pr| {
        org.pull_request_files("app", pr.number).get(PORT) == Some(&call("port", "v1.10.0"))
    });
    assert!(offered, "{out}");
    assert!(!out.contains("SECURITY.md"), "{out}");
}

#[test]
fn a_new_repo_is_compared_with_the_latest_release() {
    let mut org = org_with(FakeRepo::new("app"));

    let out = check(&mut org, &["--dry-run"]);

    assert!(out.contains(PORT), "{out}");
    assert!(!out.contains("SECURITY.md"), "{out}");
}

#[test]
fn a_repo_following_a_release_baseline_does_not_have_gets_an_issue() {
    let mut org = org_with(repo_following("v1.11.0"));

    let out = check(&mut org, &[]);

    let [issue] = org.issues("app") else {
        panic!("{out}")
    };
    let problem = "- baseline has no release `v1.11.0`\n";
    assert!(issue.body.contains(problem), "{}", issue.body);
    assert!(org.pull_requests("app").is_empty(), "{out}");
}

#[test]
fn baseline_itself_is_compared_with_its_unreleased_definition() {
    let repo = FakeRepo::new("baseline").with_file(".github/baseline.yml", "layers: [base]\n");
    let mut org = org_with(repo);

    let out = check(&mut org, &["--dry-run"]);

    assert!(out.contains("file:SECURITY.md"), "{out}");
}
