//! The REST port against answers recorded from the whmade org
//! (`fixtures/`, trimmed to what the port reads; `comparison.json` keeps 4 of
//! 32 files; `release.json` is cli/cli's, since no whmade repo has a release
//! yet; `statuses.json` is kubernetes/kubernetes', since no whmade commit has
//! a status; `check-runs.json` keeps 2 of the commit's 20 runs, its
//! `total_count` cut to match; the bodies of PR 445 and issue 373 are set to
//! `null`, GitHub's value for an empty one).
//! Answers to writes are shaped after GitHub's REST docs: a dry run can't
//! record them.

use std::cell::RefCell;
use std::collections::{BTreeMap, VecDeque};
use std::rc::Rc;

use serde_json::{Value, json};
use ureq::http::Method;

use super::{JSON, RAW, Response, RestOrg, Transport, next_page};
use crate::github::{
    BranchUpdate, CheckRun, Commit, CommitStatus, GitHub, HeadMoved, Issue, MergeRefused,
    NewPullRequest, PullRequest, PullRequestCommit, RefusedByPlan, Repo, Setting, SettingValue,
    StackedPullRequest, Visibility,
};
use Setting::*;

const REPOS: &str = include_str!("fixtures/repos.json");
const RELEASE: &str = include_str!("fixtures/release.json");
const RULESETS: &str = include_str!("fixtures/rulesets.json");
const RULESET: &str = include_str!("fixtures/ruleset.json");
const REFUSED_BY_PLAN: &str = include_str!("fixtures/refused-by-plan.json");
const REPO: &str = include_str!("fixtures/repo.json");
const ALERTS_DISABLED: &str = include_str!("fixtures/vulnerability-alerts-disabled.json");
const PULLS: &str = include_str!("fixtures/pulls.json");
const PULL_COMMITS: &str = include_str!("fixtures/pull-commits.json");
const ISSUES: &str = include_str!("fixtures/issues.json");
const REF: &str = include_str!("fixtures/ref.json");
const COMMIT: &str = include_str!("fixtures/commit.json");
const COMPARISON: &str = include_str!("fixtures/comparison.json");
const CHECK_RUNS: &str = include_str!("fixtures/check-runs.json");
const STATUSES: &str = include_str!("fixtures/statuses.json");
const NOT_FOUND: &str = include_str!("fixtures/not-found.json");

/// Answers each request (`GET /orgs/whmade/repos`, plus ` as <type>` unless
/// it accepts JSON) with a recorded status, body and next page; any other
/// request fails the test.
#[derive(Default)]
struct Replay {
    /// The answers to each request in the order the port gets them; the
    /// last one repeats.
    answers: RefCell<BTreeMap<String, VecDeque<Answer>>>,
    sent: Sent,
}

/// A recorded status, body and next page.
type Answer = (u16, String, Option<String>);

/// Each request the port sent, with its JSON body.
type Sent = Rc<RefCell<Vec<(String, Option<Value>)>>>;

impl Replay {
    fn answer(self, request: &str, status: u16, body: &str) -> Self {
        self.answer_page(request, status, body, None)
    }

    /// Answers `request` with one page of a list, linking to the `next`,
    /// after any answers to it recorded before.
    fn answer_page(mut self, request: &str, status: u16, body: &str, next: Option<&str>) -> Self {
        let answer = (status, body.to_string(), next.map(str::to_string));
        let answers = self.answers.get_mut().entry(request.to_string());
        answers.or_default().push_back(answer);
        self
    }

    /// What the port sends from now on.
    fn sent(&self) -> Sent {
        Rc::clone(&self.sent)
    }

    fn org(self) -> RestOrg {
        RestOrg::with_transport("whmade", Box::new(self), false)
    }

    fn dry_run_org(self) -> RestOrg {
        RestOrg::with_transport("whmade", Box::new(self), true)
    }
}

impl Transport for Replay {
    fn send(
        &self,
        method: &Method,
        path: &str,
        accept: &str,
        body: Option<&Value>,
    ) -> anyhow::Result<Response> {
        let request = match accept {
            JSON => format!("{method} {path}"),
            _ => format!("{method} {path} as {accept}"),
        };
        self.sent
            .borrow_mut()
            .push((request.clone(), body.cloned()));
        let mut answers = self.answers.borrow_mut();
        let Some(answers) = answers.get_mut(&request) else {
            panic!("no recorded answer for {request}");
        };
        let (status, body, next) = match answers.len() {
            1 => answers[0].clone(),
            _ => answers.pop_front().unwrap(),
        };
        Ok(Response { status, body, next })
    }
}

fn repo(name: &str, visibility: Visibility) -> Repo {
    Repo {
        owner: "whmade".to_string(),
        name: name.to_string(),
        visibility,
        archived: false,
        default_branch: "main".to_string(),
    }
}

#[test]
fn lists_the_orgs_repos_with_their_visibility() {
    let org = Replay::default()
        .answer("GET /orgs/whmade/repos?per_page=100", 200, REPOS)
        .org();

    let repos = org.list_repos().unwrap();

    let expected = vec![
        repo("cssh-rs", Visibility::Public),
        repo("gerrit-pr", Visibility::Private),
    ];
    assert_eq!(repos, expected);
}

#[test]
fn follows_the_pages_of_a_list() {
    let next = "/organizations/1/repos?per_page=100&page=2";
    let org = Replay::default()
        .answer_page(
            "GET /orgs/whmade/repos?per_page=100",
            200,
            REPOS,
            Some(next),
        )
        .answer(&format!("GET {next}"), 200, REPOS)
        .org();

    let repos = org.list_repos().unwrap();
    let names: Vec<&str> = repos.iter().map(|repo| repo.name.as_str()).collect();

    assert_eq!(names, ["cssh-rs", "gerrit-pr", "cssh-rs", "gerrit-pr"]);
}

#[test]
fn reads_the_next_page_from_githubs_link_header() {
    let link = "<https://api.github.com/repositories/1/pulls?per_page=2&page=2>; rel=\"next\", \
                <https://api.github.com/repositories/1/pulls?per_page=2&page=7>; rel=\"last\"";

    assert_eq!(
        next_page(link).unwrap().as_deref(),
        Some("/repositories/1/pulls?per_page=2&page=2")
    );
    assert_eq!(
        next_page("<https://api.github.com/x?page=1>; rel=\"prev\"").unwrap(),
        None
    );
}

#[test]
fn a_next_page_away_from_the_api_fails_rather_than_ending_the_list() {
    let link = "<https://api.github.com.example.org/x?page=2>; rel=\"next\"";

    let error = next_page(link).unwrap_err().to_string();

    assert!(error.contains("api.github.com.example.org"), "{error}");
}

#[test]
fn an_answer_other_than_success_fails_naming_the_request_and_githubs_message() {
    let org = Replay::default()
        .answer("GET /orgs/whmade/repos?per_page=100", 404, NOT_FOUND)
        .org();

    let error = format!("{:#}", org.list_repos().unwrap_err());

    assert_eq!(
        error,
        "GET /orgs/whmade/repos?per_page=100: GitHub answered 404: Not Found"
    );
}

#[test]
fn reads_a_file_from_the_default_branch_as_text() {
    let org = Replay::default()
        .answer(
            &format!("GET /repos/whmade/cssh-rs/contents/rustfmt.toml as {RAW}"),
            200,
            "reorder_imports = true\n",
        )
        .org();

    let content = org.read_file(&repo("cssh-rs", Visibility::Public), "rustfmt.toml");

    assert_eq!(
        content.unwrap().as_deref(),
        Some("reorder_imports = true\n")
    );
}

#[test]
fn a_missing_file_is_none() {
    let org = Replay::default()
        .answer(
            &format!("GET /repos/whmade/cssh-rs/contents/LICENSE as {RAW}"),
            404,
            NOT_FOUND,
        )
        .org();

    let content = org.read_file(&repo("cssh-rs", Visibility::Public), "LICENSE");

    assert_eq!(content.unwrap(), None);
}

#[test]
fn reads_a_file_at_a_commit_and_a_missing_one_as_none() {
    let at = |path: &str| format!("GET /repos/whmade/cssh-rs/contents/{path}?ref={HEAD} as {RAW}");
    let org = Replay::default()
        .answer(&at("rustfmt.toml"), 200, "reorder_imports = true\n")
        .answer(&at("LICENSE"), 404, NOT_FOUND)
        .org();
    let cssh_rs = repo("cssh-rs", Visibility::Public);

    let content = org.read_file_at(&cssh_rs, HEAD, "rustfmt.toml");
    let missing = org.read_file_at(&cssh_rs, HEAD, "LICENSE");

    assert_eq!(
        content.unwrap().as_deref(),
        Some("reorder_imports = true\n")
    );
    assert_eq!(missing.unwrap(), None);
}

#[test]
fn reading_a_file_at_a_ref_naming_no_commit_fails() {
    let request = format!("GET /repos/whmade/cssh-rs/contents/rustfmt.toml?ref=gone as {RAW}");
    let no_commit = json!({"message": "No commit found for the ref gone", "status": "404"});
    let org = Replay::default()
        .answer(&request, 404, &no_commit.to_string())
        .org();

    let content = org.read_file_at(&repo("cssh-rs", Visibility::Public), "gone", "rustfmt.toml");

    assert_eq!(
        format!("{:#}", content.unwrap_err()),
        "GET /repos/whmade/cssh-rs/contents/rustfmt.toml?ref=gone: \
         GitHub answered 404: No commit found for the ref gone"
    );
}

#[test]
fn reads_the_tag_of_a_repos_latest_release() {
    let org = Replay::default()
        .answer("GET /repos/whmade/baseline/releases/latest", 200, RELEASE)
        .org();

    let tag = org.latest_release("baseline").unwrap();

    assert_eq!(tag.as_deref(), Some("v2.107.0"));
}

#[test]
fn a_repo_without_a_release_has_no_latest_release() {
    let org = Replay::default()
        .answer("GET /repos/whmade/baseline/releases/latest", 404, NOT_FOUND)
        .org();

    assert_eq!(org.latest_release("baseline").unwrap(), None);
}

#[test]
fn reads_each_ruleset_of_a_repo_with_its_rules() {
    let org = Replay::default()
        .answer(
            "GET /repos/whmade/cssh-rs/rulesets?per_page=100",
            200,
            RULESETS,
        )
        .answer("GET /repos/whmade/cssh-rs/rulesets/17028006", 200, RULESET)
        .org();

    let rulesets = org
        .read_rulesets(&repo("cssh-rs", Visibility::Public))
        .unwrap();

    let [ruleset] = rulesets.as_slice() else {
        panic!("one ruleset: {rulesets:?}");
    };
    assert_eq!(ruleset.id, 17028006);
    assert_eq!(ruleset.body["name"], "CI gate");
    assert_eq!(ruleset.body["rules"][0], json!({"type": "deletion"}));
    assert_eq!(ruleset.body["bypass_actors"][0]["actor_type"], "User");
}

#[test]
fn githubs_upgrade_message_is_a_refusal_by_the_plan() {
    let org = Replay::default()
        .answer(
            "GET /repos/whmade/git-foo/rulesets?per_page=100",
            403,
            REFUSED_BY_PLAN,
        )
        .org();

    let error = org
        .read_rulesets(&repo("git-foo", Visibility::Private))
        .unwrap_err();

    assert!(error.is::<RefusedByPlan>(), "{error:#}");
    assert!(format!("{error:#}").starts_with("GET /repos/whmade/git-foo/rulesets?per_page=100: "));
}

#[test]
fn any_other_refusal_is_an_error() {
    // GitHub's answer to a token lacking a permission (REST docs).
    let refused = r#"{"message":"Resource not accessible by integration","status":"403"}"#;
    let org = Replay::default()
        .answer(
            "GET /repos/whmade/cssh-rs/rulesets?per_page=100",
            403,
            refused,
        )
        .org();

    let error = org
        .read_rulesets(&repo("cssh-rs", Visibility::Public))
        .unwrap_err();

    assert!(!error.is::<RefusedByPlan>());
    assert_eq!(
        format!("{error:#}"),
        "GET /repos/whmade/cssh-rs/rulesets?per_page=100: \
         GitHub answered 403: Resource not accessible by integration"
    );
}

/// Every setting of `repo` the port reads.
fn settings(org: &RestOrg, repo: &Repo) -> BTreeMap<Setting, Option<SettingValue>> {
    let settings = [
        HasWiki,
        HasProjects,
        AllowMergeCommit,
        AllowSquashMerge,
        SquashMergeCommitTitle,
        SquashMergeCommitMessage,
        AllowRebaseMerge,
        AllowUpdateBranch,
        AllowAutoMerge,
        DeleteBranchOnMerge,
        DefaultWorkflowPermissions,
        PrivateVulnerabilityReporting,
        DependabotAlerts,
        DependabotSecurityUpdates,
        SecretScanning,
        SecretScanningPushProtection,
    ];
    let read = |setting| (setting, org.read_setting(repo, setting).unwrap());
    settings.into_iter().map(read).collect()
}

/// Answers the setting reads of whmade/`name`: the repo itself with
/// `repo`, workflow permissions and security updates as on cssh-rs.
fn settings_replay(name: &str, repo: &str) -> Replay {
    let path = format!("GET /repos/whmade/{name}");
    let workflow =
        r#"{"default_workflow_permissions":"read","can_approve_pull_request_reviews":true}"#;
    Replay::default()
        .answer(&path, 200, repo)
        .answer(
            &format!("{path}/actions/permissions/workflow"),
            200,
            workflow,
        )
        .answer(
            &format!("{path}/automated-security-fixes"),
            200,
            r#"{"enabled":true,"paused":false}"#,
        )
}

#[test]
fn reads_each_setting_from_where_github_keeps_it() {
    let org = settings_replay("cssh-rs", REPO)
        .answer(
            "GET /repos/whmade/cssh-rs/private-vulnerability-reporting",
            200,
            r#"{"enabled":false}"#,
        )
        .answer("GET /repos/whmade/cssh-rs/vulnerability-alerts", 204, "")
        .org();

    let settings = settings(&org, &repo("cssh-rs", Visibility::Public));

    let expected = BTreeMap::from([
        (HasWiki, Some(false.into())),
        (HasProjects, Some(true.into())),
        (AllowMergeCommit, Some(false.into())),
        (AllowSquashMerge, Some(true.into())),
        (SquashMergeCommitTitle, Some("COMMIT_OR_PR_TITLE".into())),
        (SquashMergeCommitMessage, Some("COMMIT_MESSAGES".into())),
        (AllowRebaseMerge, Some(true.into())),
        (AllowUpdateBranch, Some(false.into())),
        (AllowAutoMerge, Some(true.into())),
        (DeleteBranchOnMerge, Some(true.into())),
        (DefaultWorkflowPermissions, Some("read".into())),
        (PrivateVulnerabilityReporting, Some(false.into())),
        (DependabotAlerts, Some(true.into())),
        (DependabotSecurityUpdates, Some(true.into())),
        (SecretScanning, Some("disabled".into())),
        (SecretScanningPushProtection, Some("disabled".into())),
    ]);
    assert_eq!(settings, expected);
}

#[test]
fn a_private_free_repo_has_no_value_for_what_its_plan_lacks() {
    let git_foo = r#"{"name":"git-foo","private":true,"security_and_analysis":null}"#;
    let org = settings_replay("git-foo", git_foo)
        .answer(
            "GET /repos/whmade/git-foo/private-vulnerability-reporting",
            404,
            NOT_FOUND,
        )
        .answer(
            "GET /repos/whmade/git-foo/vulnerability-alerts",
            404,
            ALERTS_DISABLED,
        )
        .org();

    let settings = settings(&org, &repo("git-foo", Visibility::Private));

    assert_eq!(settings[&PrivateVulnerabilityReporting], None);
    assert_eq!(settings[&SecretScanning], None);
    assert_eq!(settings[&SecretScanningPushProtection], None);
    assert_eq!(settings[&DependabotAlerts], Some(false.into()));
}

#[test]
fn a_public_repo_hiding_a_setting_is_an_error() {
    let org = Replay::default()
        .answer(
            "GET /repos/whmade/cssh-rs/private-vulnerability-reporting",
            404,
            NOT_FOUND,
        )
        .answer(
            "GET /repos/whmade/cssh-rs/vulnerability-alerts",
            404,
            NOT_FOUND,
        )
        .answer("GET /repos/whmade/cssh-rs", 200, r#"{"has_wiki":false}"#)
        .org();
    let cssh_rs = repo("cssh-rs", Visibility::Public);

    let reporting = org.read_setting(&cssh_rs, PrivateVulnerabilityReporting);
    let alerts = org.read_setting(&cssh_rs, DependabotAlerts);
    let scanning = org.read_setting(&cssh_rs, SecretScanning);

    assert_eq!(
        format!("{:#}", reporting.unwrap_err()),
        "GET /repos/whmade/cssh-rs/private-vulnerability-reporting: GitHub answered 404: Not Found"
    );
    assert_eq!(
        format!("{:#}", alerts.unwrap_err()),
        "GET /repos/whmade/cssh-rs/vulnerability-alerts: GitHub answered 404: Not Found"
    );
    assert_eq!(
        format!("{:#}", scanning.unwrap_err()),
        "GitHub returned no value"
    );
}

#[test]
fn lists_the_open_prs_with_their_branches() {
    let org = Replay::default()
        .answer(
            "GET /repos/whmade/cssh-rs/pulls?state=open&per_page=100",
            200,
            PULLS,
        )
        .org();

    let pulls = org.list_open_pull_requests(&repo("cssh-rs", Visibility::Public));

    let expected = [
        PullRequest {
            number: 449,
            head: "dependabot/pip/automation/pip-minor-and-patch-4d643e205a".to_string(),
            base: "main".to_string(),
            title: "deps: bump pyrefly from 1.5.2 to 1.5.3".to_string(),
            body: "Bumps the pip-minor-and-patch group in /automation with 1 update".to_string(),
            author: "dependabot[bot]".to_string(),
            draft: false,
            labels: vec![
                "no-news-fragment-needed".to_string(),
                "dependencies".to_string(),
            ],
            head_sha: "ad64faadd97fc8839afac74a89af426afc82520c".to_string(),
            from_fork: false,
        },
        PullRequest {
            number: 445,
            head: "comments/delete-comment-skill".to_string(),
            base: "comments/purge-ci".to_string(),
            title: "Add a /delete-comment skill to review the remaining comments".to_string(),
            body: String::new(),
            author: "whme".to_string(),
            draft: false,
            labels: vec!["no-news-fragment-needed".to_string()],
            head_sha: "2cdd24747a88cac91b7122b93ec03ba5cbf0bcec".to_string(),
            from_fork: false,
        },
    ];
    assert_eq!(pulls.unwrap(), expected);
}

#[test]
fn a_pr_is_from_a_fork_if_its_head_lives_in_another_repo_or_a_deleted_one() {
    let pr = |number: u64, head_repo: Value| {
        json!({
            "number": number, "title": "Bump serde", "body": null,
            "user": {"login": "someone"}, "draft": false, "labels": [],
            "head": {"ref": "main", "sha": "3f2a9c1", "repo": head_repo},
            "base": {"ref": "main", "sha": "9e1f0a2", "repo": {"full_name": "whmade/cssh-rs"}},
        })
    };
    let pulls = json!([
        pr(1, json!({"full_name": "whmade/cssh-rs"})),
        pr(2, json!({"full_name": "someone/cssh-rs"})),
        pr(3, Value::Null),
    ]);
    let org = Replay::default()
        .answer(
            "GET /repos/whmade/cssh-rs/pulls?state=open&per_page=100",
            200,
            &pulls.to_string(),
        )
        .org();

    let pulls = org.list_open_pull_requests(&repo("cssh-rs", Visibility::Public));

    let from_fork: Vec<_> = pulls
        .unwrap()
        .iter()
        .map(|pr| (pr.number, pr.from_fork))
        .collect();
    assert_eq!(from_fork, [(1, false), (2, true), (3, true)]);
}

#[test]
fn lists_the_commits_of_a_pr_page_by_page() {
    let next = "/repositories/1/pulls/449/commits?per_page=100&page=2";
    // GitHub matched the git author and committer to no account (REST docs).
    let unmatched = json!([{
        "sha": "5e1d0c3", "author": null, "committer": {},
        "commit": {
            "message": "Edit by hand", "tree": {"sha": "7a3b9e2"},
            "verification": {"verified": false},
        },
    }]);
    let org = Replay::default()
        .answer_page(
            "GET /repos/whmade/cssh-rs/pulls/449/commits?per_page=100",
            200,
            PULL_COMMITS,
            Some(next),
        )
        .answer(&format!("GET {next}"), 200, &unmatched.to_string())
        .org();

    let commits = org.list_pull_request_commits(&repo("cssh-rs", Visibility::Public), 449);

    let recorded: Value = serde_json::from_str(PULL_COMMITS).unwrap();
    let expected = [
        PullRequestCommit {
            sha: "ad64faadd97fc8839afac74a89af426afc82520c".to_string(),
            author: Some("dependabot[bot]".to_string()),
            committer: Some("web-flow".to_string()),
            verified: true,
            message: recorded[0]["commit"]["message"]
                .as_str()
                .unwrap()
                .to_string(),
            tree: "0236204056f11cfe080b5c47d97c436899268da7".to_string(),
        },
        PullRequestCommit {
            sha: "5e1d0c3".to_string(),
            author: None,
            committer: None,
            verified: false,
            message: "Edit by hand".to_string(),
            tree: "7a3b9e2".to_string(),
        },
    ];
    assert_eq!(commits.unwrap(), expected);
}

#[test]
fn lists_the_open_issues_without_the_prs_github_lists_among_them() {
    let org = Replay::default()
        .answer(
            "GET /repos/whmade/cssh-rs/issues?state=open&per_page=100",
            200,
            ISSUES,
        )
        .org();

    let issues = org.list_open_issues(&repo("cssh-rs", Visibility::Public));

    let issue = |number, title: &str, body: &str| Issue {
        number,
        title: title.to_string(),
        body: body.to_string(),
        open: true,
    };
    let expected = [
        issue(
            433,
            "e2e: Replace the fixed sleep after the large-paste test with a wait",
            "## Problem\n",
        ),
        issue(373, "[M1] Review the rust-analyzer LSP adoption", ""),
    ];
    assert_eq!(issues.unwrap(), expected);
}

#[test]
fn a_branch_exists_if_its_ref_does() {
    let org = Replay::default()
        .answer("GET /repos/whmade/cssh-rs/git/ref/heads/main", 200, REF)
        .answer(
            "GET /repos/whmade/cssh-rs/git/ref/heads/baseline/adopt",
            404,
            NOT_FOUND,
        )
        .org();
    let cssh_rs = repo("cssh-rs", Visibility::Public);

    assert!(org.branch_exists(&cssh_rs, "main").unwrap());
    assert!(!org.branch_exists(&cssh_rs, "baseline/adopt").unwrap());
}

#[test]
fn the_changes_a_commit_lacks_include_both_paths_of_a_rename() {
    let request = "GET /repos/whmade/baseline/compare/5900f0f...ee8f4ee?per_page=1";
    let org = Replay::default().answer(request, 200, COMPARISON).org();

    let lacked = org.changes_lacked(&repo("baseline", Visibility::Public), "5900f0f", "ee8f4ee");

    let expected = [
        ".github/workflows/reusable-sticky-pr-comment.yml",
        ".github/workflows/sticky-pr-comment.yml",
        ".github/workflows/rust-release.yml",
        ".github/actionlint.yaml",
        ".github/workflows/news-fragment-check.yml",
    ];
    assert_eq!(lacked.unwrap().unwrap(), expected);
}

#[test]
fn a_commit_lacks_no_changes_of_one_it_is_ahead_of() {
    // Recorded by comparing the two commits the other way round.
    let behind = r#"{"status":"behind","ahead_by":0,"behind_by":21,"files":[]}"#;
    let request = "GET /repos/whmade/baseline/compare/ee8f4ee...5900f0f?per_page=1";
    let org = Replay::default().answer(request, 200, behind).org();

    let lacked = org.changes_lacked(&repo("baseline", Visibility::Public), "ee8f4ee", "5900f0f");

    assert_eq!(lacked.unwrap(), None);
}

#[test]
fn as_many_changed_files_as_github_lists_at_most_fail() {
    let files = vec![json!({"filename": "LICENSE", "status": "modified"}); 300];
    let full = json!({"status": "ahead", "ahead_by": 1, "behind_by": 0, "files": files});
    let request = "GET /repos/whmade/baseline/compare/a...b?per_page=1";
    let org = Replay::default()
        .answer(request, 200, &full.to_string())
        .org();

    let lacked = org.changes_lacked(&repo("baseline", Visibility::Public), "a", "b");

    let error = lacked.unwrap_err().to_string();
    assert!(error.contains("only some of the changed files"), "{error}");
}

#[test]
fn lists_the_check_runs_of_a_commit_page_by_page() {
    let first = format!("/repos/whmade/cssh-rs/commits/{HEAD}/check-runs?per_page=100");
    let next = format!("/repositories/1/commits/{HEAD}/check-runs?per_page=100&page=2");
    // A run still queued has no conclusion yet (REST docs).
    let queued = json!({
        "total_count": 3,
        "check_runs": [{"name": "Analyze", "conclusion": null, "app": {"id": 57789}}],
    });
    let org = Replay::default()
        .answer_page(&format!("GET {first}"), 200, CHECK_RUNS, Some(&next))
        .answer(&format!("GET {next}"), 200, &queued.to_string())
        .org();

    let runs = org.list_check_runs(&repo("cssh-rs", Visibility::Public), HEAD);

    let run = |name: &str, app_id, conclusion: Option<&str>| CheckRun {
        name: name.to_string(),
        app_id,
        conclusion: conclusion.map(str::to_string),
    };
    let expected = vec![
        run("ci / tests", 15368, Some("success")),
        run("build / build-stable", 15368, Some("success")),
        run("Analyze", 57789, None),
    ];
    assert_eq!(runs.unwrap(), expected);
}

#[test]
fn lists_the_statuses_of_a_commit_page_by_page_newest_first() {
    let first = format!("/repos/whmade/cssh-rs/commits/{HEAD}/statuses?per_page=100");
    let next = format!("/repositories/1/commits/{HEAD}/statuses?per_page=100&page=2");
    // An earlier status of a context, on the next page (made up after the REST docs).
    let older = json!([{"context": "tide", "state": "success"}]);
    let org = Replay::default()
        .answer_page(&format!("GET {first}"), 200, STATUSES, Some(&next))
        .answer(&format!("GET {next}"), 200, &older.to_string())
        .org();

    let statuses = org.list_statuses(&repo("cssh-rs", Visibility::Public), HEAD);

    let status = |context: &str, state: &str| CommitStatus {
        context: context.to_string(),
        state: state.to_string(),
    };
    let expected = vec![
        status("tide", "pending"),
        status("EasyCLA", "failure"),
        status("tide", "success"),
    ];
    assert_eq!(statuses.unwrap(), expected);
}

fn new_pull_request() -> NewPullRequest {
    NewPullRequest {
        head: "baseline/adopt".to_string(),
        title: "Adopt the baseline".to_string(),
        body: "<!-- baseline-report bundle -->".to_string(),
    }
}

#[test]
fn opens_a_pr_into_the_default_branch() {
    let replay =
        Replay::default().answer("POST /repos/whmade/cssh-rs/pulls", 201, r#"{"number":451}"#);
    let sent = replay.sent();
    let mut org = replay.org();

    let number = org.open_pull_request(&repo("cssh-rs", Visibility::Public), &new_pull_request());

    assert_eq!(number.unwrap(), 451);
    let pr = json!({
        "title": "Adopt the baseline",
        "head": "baseline/adopt",
        "base": "main",
        "body": "<!-- baseline-report bundle -->",
    });
    assert_eq!(
        *sent.borrow(),
        [("POST /repos/whmade/cssh-rs/pulls".to_string(), Some(pr))]
    );
}

/// GitHub's answer to adding `no-news-fragment-needed`: every label the PR
/// has now, shaped after the docs' example.
const LABELS: &str =
    r#"[{"id":1,"name":"no-news-fragment-needed","color":"7bb344","default":false}]"#;

#[test]
fn adds_labels_to_a_pr_through_its_issue() {
    let request = "POST /repos/whmade/cssh-rs/issues/451/labels";
    let replay = Replay::default().answer(request, 200, LABELS);
    let sent = replay.sent();
    let mut org = replay.org();

    let labeled = org.add_labels(
        &repo("cssh-rs", Visibility::Public),
        451,
        &["no-news-fragment-needed"],
    );

    labeled.unwrap();
    let labels = json!({"labels": ["no-news-fragment-needed"]});
    assert_eq!(*sent.borrow(), [(request.to_string(), Some(labels))]);
}

#[test]
fn edits_only_the_given_texts_of_a_pr() {
    let request = "PATCH /repos/whmade/cssh-rs/pulls/451";
    let replay = Replay::default().answer(request, 200, r#"{"number":451,"state":"open"}"#);
    let sent = replay.sent();
    let mut org = replay.org();
    let cssh_rs = repo("cssh-rs", Visibility::Public);

    org.edit_pull_request(&cssh_rs, 451, Some("Delete X"), Some("X is retired."))
        .unwrap();
    org.edit_pull_request(&cssh_rs, 451, None, Some("X is retired."))
        .unwrap();

    let both = json!({"title": "Delete X", "body": "X is retired."});
    let body = json!({"body": "X is retired."});
    let expected = [both, body].map(|json| (request.to_string(), json));
    assert_eq!(writes(&sent), expected);
}

#[test]
fn comments_on_a_pr_through_its_issue_and_closes_it() {
    let comment = "POST /repos/whmade/cssh-rs/issues/451/comments";
    let close = "PATCH /repos/whmade/cssh-rs/pulls/451";
    let replay = Replay::default()
        .answer(comment, 201, r#"{"id":1,"body":"Nothing left."}"#)
        .answer(close, 200, r#"{"number":451,"state":"closed"}"#);
    let sent = replay.sent();
    let mut org = replay.org();
    let cssh_rs = repo("cssh-rs", Visibility::Public);

    org.comment_on_pull_request(&cssh_rs, 451, "Nothing left.")
        .unwrap();
    org.close_pull_request(&cssh_rs, 451).unwrap();

    let expected = [
        (comment.to_string(), json!({"body": "Nothing left."})),
        (close.to_string(), json!({"state": "closed"})),
    ];
    assert_eq!(writes(&sent), expected);
}

#[test]
fn opens_an_issue() {
    let replay = Replay::default().answer(
        "POST /repos/whmade/cssh-rs/issues",
        201,
        r#"{"number":452}"#,
    );
    let sent = replay.sent();
    let mut org = replay.org();

    let number = org.create_issue(
        &repo("cssh-rs", Visibility::Public),
        "Set has_wiki to false",
        "Body",
    );

    assert_eq!(number.unwrap(), 452);
    let issue = json!({"title": "Set has_wiki to false", "body": "Body"});
    assert_eq!(
        *sent.borrow(),
        [("POST /repos/whmade/cssh-rs/issues".to_string(), Some(issue))]
    );
}

/// Answers each request creating or updating a branch of cssh-rs on `HEAD`
/// but the ref's: `main`'s head, `HEAD`'s tree, and the new tree and commit.
fn branch_writes() -> Replay {
    Replay::default()
        .answer("GET /repos/whmade/cssh-rs/git/ref/heads/main", 200, REF)
        .answer(
            &format!("GET /repos/whmade/cssh-rs/git/commits/{HEAD}"),
            200,
            COMMIT,
        )
        .answer(
            "POST /repos/whmade/cssh-rs/git/trees",
            201,
            r#"{"sha":"new-tree"}"#,
        )
        .answer(
            "POST /repos/whmade/cssh-rs/git/commits",
            201,
            r#"{"sha":"new-commit"}"#,
        )
}

/// The head of cssh-rs's `main` in `REF` and its tree in `COMMIT`.
const HEAD: &str = "f8ef60217cb4e1474c2448acbe8a6b073f0fcabb";
const TREE: &str = "0236204056f11cfe080b5c47d97c436899268da7";

fn adopt_commit() -> Commit {
    Commit {
        message: "Adopt the baseline".to_string(),
        files: BTreeMap::from([("LICENSE".to_string(), "Apache License\n".to_string())]),
    }
}

#[test]
fn creates_a_branch_with_one_commit_on_the_default_branch() {
    let replay = branch_writes().answer(
        "POST /repos/whmade/cssh-rs/git/refs",
        201,
        r#"{"ref":"refs/heads/baseline/adopt"}"#,
    );
    let sent = replay.sent();
    let mut org = replay.org();
    let deleted = ["LICENSE.txt".to_string()];

    let created = org.create_branch_deleting(
        &repo("cssh-rs", Visibility::Public),
        "baseline/adopt",
        &adopt_commit(),
        &deleted,
    );

    created.unwrap();
    let writes: Vec<_> = sent
        .borrow()
        .iter()
        .filter(|(request, _)| request.starts_with("POST "))
        .cloned()
        .collect();
    let tree = json!({"base_tree": TREE, "tree": [
        {"path": "LICENSE", "mode": "100644", "type": "blob", "content": "Apache License\n"},
        {"path": "LICENSE.txt", "mode": "100644", "type": "blob", "sha": null},
    ]});
    let message = "Adopt the baseline\n\nBaseline-Tree: new-tree";
    let commit = json!({"message": message, "tree": "new-tree", "parents": [HEAD]});
    let branch = json!({"ref": "refs/heads/baseline/adopt", "sha": "new-commit"});
    assert_eq!(
        writes,
        [
            (
                "POST /repos/whmade/cssh-rs/git/trees".to_string(),
                Some(tree)
            ),
            (
                "POST /repos/whmade/cssh-rs/git/commits".to_string(),
                Some(commit)
            ),
            (
                "POST /repos/whmade/cssh-rs/git/refs".to_string(),
                Some(branch)
            ),
        ]
    );
}

#[test]
fn creating_a_branch_that_exists_fails() {
    let exists = r#"{"message":"Reference already exists","status":"422"}"#;
    let mut org = branch_writes()
        .answer("POST /repos/whmade/cssh-rs/git/refs", 422, exists)
        .org();

    let created = org.create_branch_deleting(
        &repo("cssh-rs", Visibility::Public),
        "main",
        &adopt_commit(),
        &[],
    );

    assert_eq!(
        format!("{:#}", created.unwrap_err()),
        "POST /repos/whmade/cssh-rs/git/refs: GitHub answered 422: Reference already exists"
    );
}

/// A commit on `HEAD` for branch `baseline/file-LICENSE`.
fn branch_update() -> BranchUpdate {
    BranchUpdate {
        branch: "baseline/file-LICENSE".to_string(),
        head: HEAD.to_string(),
        merged: None,
        commit: Commit {
            message: "Refresh to the current baseline".to_string(),
            files: BTreeMap::from([("LICENSE".to_string(), "Apache License 2.0\n".to_string())]),
        },
        deleted: Vec::new(),
    }
}

const UPDATE_REF: &str = "PATCH /repos/whmade/cssh-rs/git/refs/heads/baseline/file-LICENSE";

#[test]
fn updates_a_branch_with_a_commit_on_the_head_it_inspected_without_force() {
    let replay = branch_writes().answer(
        UPDATE_REF,
        200,
        r#"{"ref":"refs/heads/baseline/file-LICENSE"}"#,
    );
    let sent = replay.sent();
    let mut org = replay.org();

    let updated = org.update_branch(&repo("cssh-rs", Visibility::Public), &branch_update());

    assert_eq!(updated.unwrap(), "new-commit");
    let writes: Vec<_> = sent
        .borrow()
        .iter()
        .filter(|(request, _)| !request.starts_with("GET "))
        .cloned()
        .collect();
    let tree = json!({"base_tree": TREE, "tree": [
        {"path": "LICENSE", "mode": "100644", "type": "blob", "content": "Apache License 2.0\n"},
    ]});
    let message = "Refresh to the current baseline\n\nBaseline-Tree: new-tree";
    let commit = json!({"message": message, "tree": "new-tree", "parents": [HEAD]});
    let moved = json!({"sha": "new-commit", "force": false});
    assert_eq!(
        writes,
        [
            (
                "POST /repos/whmade/cssh-rs/git/trees".to_string(),
                Some(tree)
            ),
            (
                "POST /repos/whmade/cssh-rs/git/commits".to_string(),
                Some(commit)
            ),
            (UPDATE_REF.to_string(), Some(moved)),
        ]
    );
}

#[test]
fn a_merge_that_changes_no_file_keeps_the_tree_and_has_the_merged_commit_as_second_parent() {
    let replay = branch_writes().answer(UPDATE_REF, 200, r#"{"ref":"refs/heads/x"}"#);
    let sent = replay.sent();
    let mut org = replay.org();
    let mut update = BranchUpdate {
        merged: Some("below".to_string()),
        ..branch_update()
    };
    update.commit.files.clear();

    org.update_branch(&repo("cssh-rs", Visibility::Public), &update)
        .unwrap();

    let sent = sent.borrow();
    let commit = "POST /repos/whmade/cssh-rs/git/commits";
    let (_, body) = sent.iter().find(|(request, _)| request == commit).unwrap();
    let body = body.as_ref().unwrap();
    assert_eq!(body["parents"], json!([HEAD, "below"]));
    assert_eq!(body["tree"], TREE);
}

#[test]
fn updating_a_branch_that_moved_since_fails() {
    let refused = r#"{"message":"Update is not a fast forward","status":"422"}"#;
    let mut org = branch_writes().answer(UPDATE_REF, 422, refused).org();

    let updated = org.update_branch(&repo("cssh-rs", Visibility::Public), &branch_update());

    assert_eq!(
        format!("{:#}", updated.unwrap_err()),
        format!("{UPDATE_REF}: GitHub answered 422: Update is not a fast forward")
    );
}

#[test]
fn a_dry_run_refuses_every_write_without_sending_it() {
    let replay = branch_writes();
    let sent = replay.sent();
    let mut org = replay.dry_run_org();
    let cssh_rs = repo("cssh-rs", Visibility::Public);

    let branch = org.create_branch_deleting(&cssh_rs, "baseline/adopt", &adopt_commit(), &[]);
    let update = org.update_branch(&cssh_rs, &branch_update());
    let pr = org.open_pull_request(&cssh_rs, &new_pull_request());
    let issue = org.create_issue(&cssh_rs, "Set has_wiki to false", "Body");
    let labels = org.add_labels(&cssh_rs, 451, &["no-news-fragment-needed"]);
    let merge = org.squash_merge(&cssh_rs, 451, HEAD);
    let edit = org.edit_pull_request(&cssh_rs, 451, Some("Title"), None);
    let comment = org.comment_on_pull_request(&cssh_rs, 451, "Comment");
    let close = org.close_pull_request(&cssh_rs, 451);

    for (refused, request) in [
        (edit, "PATCH /repos/whmade/cssh-rs/pulls/451"),
        (comment, "POST /repos/whmade/cssh-rs/issues/451/comments"),
        (close, "PATCH /repos/whmade/cssh-rs/pulls/451"),
    ] {
        assert_eq!(
            format!("{:#}", refused.unwrap_err()),
            format!("{request}: refused: a dry run changes nothing on GitHub")
        );
    }
    assert_eq!(
        format!("{:#}", branch.unwrap_err()),
        "POST /repos/whmade/cssh-rs/git/trees: refused: a dry run changes nothing on GitHub"
    );
    assert_eq!(
        format!("{:#}", update.unwrap_err()),
        "POST /repos/whmade/cssh-rs/git/trees: refused: a dry run changes nothing on GitHub"
    );
    assert_eq!(
        format!("{:#}", pr.unwrap_err()),
        "POST /repos/whmade/cssh-rs/pulls: refused: a dry run changes nothing on GitHub"
    );
    assert_eq!(
        format!("{:#}", issue.unwrap_err()),
        "POST /repos/whmade/cssh-rs/issues: refused: a dry run changes nothing on GitHub"
    );
    assert_eq!(
        format!("{:#}", labels.unwrap_err()),
        "POST /repos/whmade/cssh-rs/issues/451/labels: refused: a dry run changes nothing on GitHub"
    );
    assert_eq!(
        format!("{:#}", merge.unwrap_err()),
        "PUT /repos/whmade/cssh-rs/pulls/451/merge: refused: a dry run changes nothing on GitHub"
    );
    let reads = [
        "GET /repos/whmade/cssh-rs/git/ref/heads/main".to_string(),
        format!("GET /repos/whmade/cssh-rs/git/commits/{HEAD}"),
        format!("GET /repos/whmade/cssh-rs/git/commits/{HEAD}"),
    ];
    assert_eq!(*sent.borrow(), reads.map(|read| (read, None)));
}

const MERGE: &str = "PUT /repos/whmade/cssh-rs/pulls/451/merge";

#[test]
fn squash_merges_a_pr_at_the_head_it_was_asked_for() {
    let merged = r#"{"sha":"6dcb09b5b57875f334f61aebed695e2e4193db5e","merged":true,"message":"Pull Request successfully merged"}"#;
    let replay = Replay::default().answer(MERGE, 200, merged);
    let sent = replay.sent();
    let mut org = replay.org();

    let merge = org.squash_merge(&repo("cssh-rs", Visibility::Public), 451, HEAD);

    merge.unwrap();
    let body = json!({"merge_method": "squash", "sha": HEAD});
    assert_eq!(*sent.borrow(), [(MERGE.to_string(), Some(body))]);
}

#[test]
fn a_merge_github_refuses_for_a_moved_head_is_head_moved() {
    let moved = r#"{"message":"Head branch was modified. Review and try the merge again.","documentation_url":"https://docs.github.com/rest/pulls/pulls#merge-a-pull-request","status":"409"}"#;
    let mut org = Replay::default().answer(MERGE, 409, moved).org();

    let merge = org.squash_merge(&repo("cssh-rs", Visibility::Public), 451, HEAD);

    let error = merge.unwrap_err();
    assert!(error.is::<HeadMoved>(), "{error:#}");
    assert!(format!("{error:#}").starts_with(&format!("{MERGE}: ")));
}

#[test]
fn a_merge_github_wont_do_is_refused_with_its_message() {
    // GitHub's words for a ruleset's missing checks, not recorded from a merge.
    let rules = r#"{"message":"Repository rule violations found\n\n3 of 3 required status checks are expected.\n\n","documentation_url":"https://docs.github.com/rest/pulls/pulls#merge-a-pull-request","status":"405"}"#;
    let mut org = Replay::default().answer(MERGE, 405, rules).org();

    let merge = org.squash_merge(&repo("cssh-rs", Visibility::Public), 451, HEAD);

    let error = merge.unwrap_err();
    assert!(format!("{error:#}").starts_with(&format!("{MERGE}: ")));
    let refused = error.downcast_ref::<MergeRefused>();
    let refused = refused.unwrap_or_else(|| panic!("{error:#}"));
    assert_eq!(
        refused.reason,
        "Repository rule violations found\n\n3 of 3 required status checks are expected.\n\n"
    );
}

#[test]
fn any_other_answer_to_a_merge_is_an_error() {
    // Made up: any status but 405 and 409.
    let invalid = r#"{"message":"Validation Failed","status":"422"}"#;
    let mut org = Replay::default().answer(MERGE, 422, invalid).org();

    let merge = org.squash_merge(&repo("cssh-rs", Visibility::Public), 451, HEAD);

    let error = merge.unwrap_err();
    assert_eq!(
        format!("{error:#}"),
        format!("{MERGE}: GitHub answered 422: Validation Failed")
    );
}

/// A stack of two PRs for the files of a group, bottom first.
fn stack() -> Vec<StackedPullRequest> {
    let pr = |head: &str, file: &str| StackedPullRequest {
        pull_request: NewPullRequest {
            head: head.to_string(),
            title: format!("Sync {file}"),
            body: format!("<!-- baseline-report file {file} -->"),
        },
        commit: Commit {
            message: format!("Sync {file}"),
            files: BTreeMap::from([(file.to_string(), "synced\n".to_string())]),
        },
        deleted: Vec::new(),
    };
    vec![
        pr("baseline/file-news.yml", "news.yml"),
        pr("baseline/file-towncrier.toml", "towncrier.toml"),
    ]
}

/// GitHub's answer to linking PRs 451 and 452, shaped after the docs'
/// example and trimmed to its stack number and PRs.
const STACK: &str = r#"{"number":453,"pull_requests":[{"number":451},{"number":452}]}"#;

/// Answers each request opening `stack()` on cssh-rs except the stacks call:
/// each PR's branch, commit and PR in turn, the upper one on the lower one's
/// commit.
fn stack_writes() -> Replay {
    let path = "/repos/whmade/cssh-rs";
    let post = |api: &str| format!("POST {path}/{api}");
    Replay::default()
        .answer(&format!("GET {path}/git/ref/heads/main"), 200, REF)
        .answer(&format!("GET {path}/git/commits/{HEAD}"), 200, COMMIT)
        .answer(
            &format!("GET {path}/git/commits/commit-1"),
            200,
            r#"{"tree":{"sha":"tree-1"}}"#,
        )
        .answer(&post("git/trees"), 201, r#"{"sha":"tree-1"}"#)
        .answer(&post("git/trees"), 201, r#"{"sha":"tree-2"}"#)
        .answer(&post("git/commits"), 201, r#"{"sha":"commit-1"}"#)
        .answer(&post("git/commits"), 201, r#"{"sha":"commit-2"}"#)
        .answer(&post("git/refs"), 201, r#"{"ref":"x"}"#)
        .answer(&post("pulls"), 201, r#"{"number":451}"#)
        .answer(&post("pulls"), 201, r#"{"number":452}"#)
}

/// The requests in `sent` except reads, each with its body.
fn writes(sent: &Sent) -> Vec<(String, Value)> {
    let sent = sent.borrow();
    let writes = sent
        .iter()
        .filter(|(request, _)| !request.starts_with("GET "));
    let writes = writes.map(|(request, body)| (request.clone(), body.clone().unwrap()));
    writes.collect()
}

#[test]
fn opens_each_pr_of_a_stack_on_the_one_below_and_links_them() {
    let post = |api: &str| format!("POST /repos/whmade/cssh-rs/{api}");
    let replay = stack_writes().answer(&post("stacks"), 201, STACK);
    let sent = replay.sent();
    let mut org = replay.org();

    let opened = org
        .open_stack(&repo("cssh-rs", Visibility::Public), &stack())
        .unwrap();

    assert_eq!(opened.numbers, [451, 452]);
    assert!(!opened.chained);
    let tree = |base: &str, file: &str| {
        json!({"base_tree": base, "tree": [
            {"path": file, "mode": "100644", "type": "blob", "content": "synced\n"},
        ]})
    };
    let commit = |file: &str, tree: &str, parent: &str| {
        let message = format!("Sync {file}\n\nBaseline-Tree: {tree}");
        json!({"message": message, "tree": tree, "parents": [parent]})
    };
    let branch = |name: &str, sha: &str| json!({"ref": format!("refs/heads/{name}"), "sha": sha});
    let pr = |file: &str, head: &str, base: &str| {
        json!({
            "title": format!("Sync {file}"),
            "head": head,
            "base": base,
            "body": format!("<!-- baseline-report file {file} -->"),
        })
    };
    let lower = "baseline/file-news.yml";
    let upper = "baseline/file-towncrier.toml";
    let expected = [
        (post("git/trees"), tree(TREE, "news.yml")),
        (post("git/commits"), commit("news.yml", "tree-1", HEAD)),
        (post("git/refs"), branch(lower, "commit-1")),
        (post("pulls"), pr("news.yml", lower, "main")),
        (post("git/trees"), tree("tree-1", "towncrier.toml")),
        (
            post("git/commits"),
            commit("towncrier.toml", "tree-2", "commit-1"),
        ),
        (post("git/refs"), branch(upper, "commit-2")),
        (post("pulls"), pr("towncrier.toml", upper, lower)),
        (post("stacks"), json!({"pull_requests": [451, 452]})),
    ];
    assert_eq!(writes(&sent), expected);
}

#[test]
fn a_stack_of_fewer_than_2_or_more_than_100_prs_fails_before_writing() {
    let replay = Replay::default();
    let sent = replay.sent();
    let mut org = replay.org();
    let cssh_rs = repo("cssh-rs", Visibility::Public);
    let mut one = stack();
    one.truncate(1);
    let many: Vec<_> = (0..51).flat_map(|_| stack()).collect();

    let one = org.open_stack(&cssh_rs, &one);
    let many = org.open_stack(&cssh_rs, &many);

    assert_eq!(
        one.unwrap_err().to_string(),
        "a stack holds 2 to 100 PRs, not 1"
    );
    assert_eq!(
        many.unwrap_err().to_string(),
        "a stack holds 2 to 100 PRs, not 102"
    );
    assert!(sent.borrow().is_empty());
}

#[test]
fn a_stack_github_fails_to_link_is_an_error_naming_the_prs_opened() {
    let invalid = r#"{"message":"Validation Failed","status":"422"}"#;
    let link = "POST /repos/whmade/cssh-rs/stacks";
    let mut org = stack_writes().answer(link, 422, invalid).org();

    let numbers = org.open_stack(&repo("cssh-rs", Visibility::Public), &stack());

    assert_eq!(
        format!("{:#}", numbers.unwrap_err()),
        "opened #451, #452, but linking them failed; finish the stack by hand: \
         POST /repos/whmade/cssh-rs/stacks: GitHub answered 422: Validation Failed"
    );
}

#[test]
fn a_stack_that_fails_halfway_is_an_error_naming_the_prs_opened_and_the_branches_created() {
    let refused = r#"{"message":"Validation Failed","status":"422"}"#;
    for (call, branches) in [
        ("git/refs", "branch `baseline/file-news.yml`"),
        (
            "pulls",
            "branches `baseline/file-news.yml`, `baseline/file-towncrier.toml`",
        ),
    ] {
        let request = format!("POST /repos/whmade/cssh-rs/{call}");
        let mut replay = stack_writes();
        // The first call answers as recorded, the second fails.
        let answers = replay.answers.get_mut().get_mut(&request);
        answers.expect("answers to the call").truncate(1);
        let mut org = replay.answer(&request, 422, refused).org();

        let opened = org.open_stack(&repo("cssh-rs", Visibility::Public), &stack());

        assert_eq!(
            format!("{:#}", opened.unwrap_err()),
            format!(
                "opened #451 of the stack's 2 PRs and created the {branches}; finish the stack \
                 by hand or delete the branches without a PR: {request}: \
                 GitHub answered 422: Validation Failed"
            )
        );
    }
}

#[test]
fn a_dry_run_refuses_a_stack_at_its_first_write() {
    let replay = stack_writes();
    let sent = replay.sent();
    let mut org = replay.dry_run_org();

    let numbers = org.open_stack(&repo("cssh-rs", Visibility::Public), &stack());

    assert_eq!(
        format!("{:#}", numbers.unwrap_err()),
        "POST /repos/whmade/cssh-rs/git/trees: refused: a dry run changes nothing on GitHub"
    );
    assert!(writes(&sent).is_empty());
}

#[test]
fn a_repo_without_stacked_prs_keeps_the_prs_chained() {
    // No stacks call was seen answering 404, so this is another call's `Not Found`.
    let post = |api: &str| format!("POST /repos/whmade/cssh-rs/{api}");
    let replay = stack_writes().answer(&post("stacks"), 404, NOT_FOUND);
    let sent = replay.sent();
    let mut org = replay.org();

    let opened = org
        .open_stack(&repo("cssh-rs", Visibility::Public), &stack())
        .unwrap();

    assert_eq!(opened.numbers, [451, 452]);
    assert!(opened.chained);
    let link = (post("stacks"), json!({"pull_requests": [451, 452]}));
    assert_eq!(writes(&sent).last(), Some(&link));
}
