//! The REST port against answers recorded from the whmade org
//! (`fixtures/`, trimmed to what the port reads; `release.json` is
//! cli/cli's, since no whmade repo has a release yet).

use std::collections::BTreeMap;

use serde_json::{Value, json};
use ureq::http::Method;

use super::{JSON, RAW, Response, RestOrg, Transport, next_page};
use crate::github::{GitHub, RefusedByPlan, Repo, Setting, SettingValue, Visibility};
use Setting::*;

const REPOS: &str = include_str!("fixtures/repos.json");
const RELEASE: &str = include_str!("fixtures/release.json");
const RULESETS: &str = include_str!("fixtures/rulesets.json");
const RULESET: &str = include_str!("fixtures/ruleset.json");
const REFUSED_BY_PLAN: &str = include_str!("fixtures/refused-by-plan.json");
const REPO: &str = include_str!("fixtures/repo.json");
const ALERTS_DISABLED: &str = include_str!("fixtures/vulnerability-alerts-disabled.json");
const NOT_FOUND: &str = include_str!("fixtures/not-found.json");

/// Answers each request (`GET /orgs/whmade/repos`, plus ` as <type>` unless
/// it accepts JSON) with a recorded status, body and next page; any other
/// request fails the test.
#[derive(Default)]
struct Replay {
    answers: BTreeMap<String, (u16, String, Option<String>)>,
}

impl Replay {
    fn answer(self, request: &str, status: u16, body: &str) -> Self {
        self.answer_page(request, status, body, None)
    }

    /// Answers `request` with one page of a list, linking to the `next`.
    fn answer_page(mut self, request: &str, status: u16, body: &str, next: Option<&str>) -> Self {
        let answer = (status, body.to_string(), next.map(str::to_string));
        self.answers.insert(request.to_string(), answer);
        self
    }

    fn org(self) -> RestOrg {
        RestOrg::with_transport("whmade", Box::new(self))
    }
}

impl Transport for Replay {
    fn send(
        &self,
        method: &Method,
        path: &str,
        accept: &str,
        _: Option<&Value>,
    ) -> anyhow::Result<Response> {
        let request = match accept {
            JSON => format!("{method} {path}"),
            _ => format!("{method} {path} as {accept}"),
        };
        let Some((status, body, next)) = self.answers.get(&request) else {
            panic!("no recorded answer for {request}");
        };
        Ok(Response {
            status: *status,
            body: body.clone(),
            next: next.clone(),
        })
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
