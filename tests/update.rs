#[allow(
    dead_code,
    reason = "each test crate uses its own subset of the helpers"
)]
mod common;

use baseline::github::GitHub;
use baseline::github::fake::{DependabotPr, FakeOrg, FakeRepo};
use common::{DefinitionDir, summary_row};

const FILE: &str = ".github/baseline.yml";
const LINT: &str = ".github/workflows/lint.yml";
const TEST: &str = ".github/workflows/test.yml";
/// Only v1.0.0 has this caller.
const GONE: &str = ".github/workflows/gone.yml";
const BASELINE_FILE: &str = "# Ours\nrelease: v1.0.0 # since spring\nlayers: [base]\n";

/// A caller of baseline's `lint.yml` at `release` that grants `permission`.
fn caller(permission: &str, release: &str) -> String {
    format!(
        "permissions:\n  {permission}: write\njobs:\n  call:\n    \
         uses: whmade/baseline/.github/workflows/lint.yml@{release}\n"
    )
}

/// Checks `org` and returns the output. v1.1.0 has another license than
/// v1.0.0, and its callers grant another permission; v1.2.0 equals v1.1.0.
fn check(org: &mut FakeOrg, args: &[&str]) -> String {
    let release = |permission, license| {
        let content = caller(permission, "{{ baseline_release }}");
        DefinitionDir::new()
            .file(&format!("layers/base/caller/{LINT}.jinja"), &content)
            .file(&format!("layers/base/caller/{TEST}.jinja"), &content)
            .file("layers/base/synced/LICENSE", license)
    };
    let gone = caller("contents", "{{ baseline_release }}");
    let old = release("contents", "MIT\n").file(&format!("layers/base/caller/{GONE}.jinja"), &gone);
    let new = release("checks", "Apache-2.0\n");
    let releases = [("v1.0.0", &old), ("v1.1.0", &new), ("v1.2.0", &new)];
    new.run_with_releases("check", &releases, org, args)
}

/// A repo as v1.0.0 prescribes it.
fn repo() -> FakeRepo {
    FakeRepo::new("app")
        .with_file(FILE, BASELINE_FILE)
        .with_file(LINT, &caller("contents", "v1.0.0"))
        .with_file(TEST, &caller("contents", "v1.0.0"))
        .with_file(GONE, &caller("contents", "v1.0.0"))
        .with_file("LICENSE", "MIT\n")
}

fn org_with(latest: &str, repo: FakeRepo) -> FakeOrg {
    FakeOrg::new("whmade")
        .with_release("baseline", latest)
        .with_repo(repo)
}

#[test]
fn a_repo_behind_the_latest_release_gets_one_pr_raising_it_with_its_callers() {
    let mut org = org_with("v1.1.0", repo());

    let out = check(&mut org, &[]);

    let [pr] = org.pull_requests("app")[..] else {
        panic!("{out}")
    };
    assert_eq!(pr.title, "Update baseline to v1.1.0");
    assert_eq!(pr.labels, ["no-news-fragment-needed"]);
    let files = org.pull_request_files("app", pr.number);
    assert_eq!(files[FILE], BASELINE_FILE.replace("v1.0.0", "v1.1.0"));
    assert_eq!(files[LINT], caller("checks", "v1.1.0"));
    assert_eq!(files[TEST], caller("checks", "v1.1.0"));
    assert_eq!(files.len(), 3, "the check offers the rest afterwards");
    let opened = "Opened #1: PR to update baseline from v1.0.0 to v1.1.0\n";
    assert!(out.contains(opened), "{out}");
    let row = summary_row(&out, "app").expect("a summary row");
    assert_eq!((row.drift_found, row.newly_reported), (0, 0), "no drift");
}

#[test]
fn an_open_update_pr_is_not_opened_again() {
    let mut org = org_with("v1.1.0", repo());
    check(&mut org, &[]);
    let before = org.clone();

    let out = check(&mut org, &[]);

    assert_eq!(org, before, "{out}");
    let open = "Already open as #1: PR to update baseline from v1.0.0 to v1.1.0\n";
    assert!(out.contains(open), "{out}");
}

#[test]
fn a_repo_on_the_latest_release_or_a_newer_one_gets_no_update() {
    for latest in ["v1.0.0", "v0.9.1"] {
        let mut org = org_with(latest, repo());
        let before = org.clone();

        let out = check(&mut org, &[]);

        assert_eq!(org, before, "{out}");
    }
}

#[test]
fn a_dry_run_names_the_update_and_writes_nothing() {
    let mut org = org_with("v1.1.0", repo());
    let before = org.clone();

    let out = check(&mut org, &["--dry-run"]);

    assert_eq!(org, before);
    let would = "Would open PR to update baseline from v1.0.0 to v1.1.0\n";
    assert!(out.contains(would), "{out}");
}

#[test]
fn a_caller_the_repo_changed_only_gets_the_new_release() {
    let own = |release: &str| {
        let quoted = caller("contents", release).replace("whmade/", "\"whmade/");
        quoted.replace(release, &format!("{release}\"")) + "    secrets: inherit\n"
    };
    let mut org = org_with("v1.1.0", repo().with_file(LINT, &own("v1.0.0")));

    let out = check(&mut org, &[]);

    let prs = org.pull_requests("app");
    let update = prs
        .iter()
        .find(|pr| pr.title == "Update baseline to v1.1.0");
    let files = org.pull_request_files("app", update.expect(&out).number);
    assert_eq!(files[LINT], own("v1.1.0"));
    assert_eq!(files[TEST], caller("checks", "v1.1.0"));
}

#[test]
fn a_newer_release_supersedes_the_open_update_pr() {
    let mut org = org_with("v1.1.0", repo());
    check(&mut org, &[]);
    let mut org = org.with_release("baseline", "v1.2.0");

    let would = check(&mut org, &["--dry-run"]);
    let out = check(&mut org, &[]);

    let repo = &org.list_repos().expect("repos")[0];
    let [open] = &org.list_open_pull_requests(repo).expect("PRs")[..] else {
        panic!("{out}")
    };
    assert_eq!(open.title, "Update baseline to v1.2.0");
    let comment = "Superseded by #2. The check closes this PR and keeps its branch \
                   `baseline/v1-1-0`, which you can delete.";
    assert_eq!(org.comments("app", 1), [comment]);
    assert!(out.contains("Closed #1: superseded by #2\n"), "{out}");
    let closing = "Would close #1: superseded by the update above\n";
    assert!(would.contains(closing), "{would}");
}

#[test]
fn an_update_pr_someone_else_committed_to_holds_back_the_next_update() {
    let mut org = org_with("v1.1.0", repo());
    check(&mut org, &[]);
    org.push("app", "baseline/v1-1-0", &[("fix.txt", "")]);
    let mut org = org.with_release("baseline", "v1.2.0");
    let before = org.clone();

    let out = check(&mut org, &[]);

    assert_eq!(org, before, "{out}");
    let waits = "Waits for #1, which someone else committed to: PR to update baseline from \
                 v1.0.0 to v1.2.0\n";
    assert!(out.contains(waits), "{out}");
}

#[test]
fn an_issue_or_a_forks_pr_that_looks_like_the_update_pr_does_not_hold_it_back() {
    let marker = "<!-- baseline-report item\nrelease:v1.1.0\n-->\n";
    let fork = DependabotPr::of_the_check("Mine", "c1", "release:v1.1.0").from_fork();
    let repo = repo().with_issue("Mine", marker);
    let mut org = org_with("v1.1.0", repo.with_dependabot_pull_request(fork));

    let out = check(&mut org, &[]);

    let opened = "Opened #3: PR to update baseline from v1.0.0 to v1.1.0\n";
    assert!(out.contains(opened), "{out}");
}

#[test]
fn an_update_pr_is_replaced_once_the_repo_changed_one_of_its_files() {
    let mut org = org_with("v1.1.0", repo());
    check(&mut org, &[]);
    let edited = BASELINE_FILE.replace("[base]", "[base] # more to come");
    org.commit("app", &[(FILE, Some(&edited))]);

    let out = check(&mut org, &[]);

    assert!(out.contains("Closed #1: superseded by #2\n"), "{out}");
    let files = org.pull_request_files("app", 2);
    assert_eq!(files[FILE], edited.replace("v1.0.0", "v1.1.0"));
    let before = org.clone();
    let out = check(&mut org, &[]);
    assert_eq!(org, before, "{out}");
}

#[test]
fn a_repo_stays_on_its_release_by_an_exception_until_the_next_one() {
    let mut org = org_with("v1.1.0", repo());
    check(&mut org, &[]);
    let body = &org.pull_requests("app")[0].body;
    let snippet = "exceptions:\n  - check: release:v1.1.0\n    reason: <why this repo differs>\n";
    assert!(body.contains(snippet), "{body}");
    let excepted = BASELINE_FILE.to_string() + &snippet.replace("<why this repo differs>", "Busy");
    let mut org = org_with("v1.1.0", repo().with_file(FILE, &excepted));
    let before = org.clone();

    let out = check(&mut org, &[]);

    assert_eq!(org, before, "{out}");
    let ignored = "Ignored by exception: PR to update baseline from v1.0.0 to v1.1.0\n";
    assert!(out.contains(ignored), "{out}");
    let out = check(&mut org.with_release("baseline", "v1.2.0"), &[]);
    assert!(
        out.contains("Opened #1: PR to update baseline from v1.0.0 to v1.2.0\n"),
        "{out}"
    );
}

#[test]
fn a_run_for_updates_only_reports_no_drift_and_offers_no_adoption() {
    let mut org = org_with("v1.1.0", repo().with_file("LICENSE", "Mine\n"))
        .with_repo(FakeRepo::new("fresh"))
        .with_repo(FakeRepo::new("broken").with_file(FILE, "layers: [base]\n"));
    let others = |org: &FakeOrg| {
        let reports = |repo| org.pull_requests(repo).len() + org.issues(repo).len();
        [reports("fresh"), reports("broken")]
    };

    let out = check(&mut org, &["--updates-only"]);

    let titles: Vec<&str> = org
        .pull_requests("app")
        .iter()
        .map(|pr| &*pr.title)
        .collect();
    assert_eq!(titles, ["Update baseline to v1.1.0"], "{out}");
    assert_eq!(others(&org), [0, 0], "{out}");
    assert!(out.contains("New repo, so no update to offer\n"), "{out}");
    let before = org.clone();
    let again = check(&mut org, &["--updates-only"]);
    assert_eq!(org, before, "{again}");
    let full = check(&mut org, &[]);
    assert_eq!(org.pull_requests("app").len(), 2, "{full}");
    assert_eq!(others(&org), [1, 1], "{full}");
}
