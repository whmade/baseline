//! The REST port against answers recorded from the whmade org
//! (`fixtures/`, trimmed to what the port reads).

use std::collections::BTreeMap;

use serde_json::Value;
use ureq::http::Method;

use super::{Response, RestOrg, Transport, next_page};
use crate::github::{GitHub, Repo, Visibility};

const REPOS: &str = include_str!("fixtures/repos.json");
const NOT_FOUND: &str = include_str!("fixtures/not-found.json");

/// Answers each request (`GET /orgs/whmade/repos`) with a recorded status,
/// body and next page; any other request fails the test.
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
        _: &str,
        _: Option<&Value>,
    ) -> anyhow::Result<Response> {
        let request = format!("{method} {path}");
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
