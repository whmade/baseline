//! The REST port against answers recorded from the whmade org
//! (`fixtures/`, trimmed to what the port reads).

use std::collections::BTreeMap;

use serde_json::Value;
use ureq::http::Method;

use super::{Response, RestOrg, Transport};
use crate::github::{GitHub, Repo, Visibility};

const REPOS: &str = include_str!("fixtures/repos.json");
const NOT_FOUND: &str = include_str!("fixtures/not-found.json");

/// Answers each request (`GET /orgs/whmade/repos`) with a recorded status
/// and body; any other request fails the test.
#[derive(Default)]
struct Replay {
    answers: BTreeMap<String, (u16, String)>,
}

impl Replay {
    fn answer(mut self, request: &str, status: u16, body: &str) -> Self {
        let answer = (status, body.to_string());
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
        let Some((status, body)) = self.answers.get(&request) else {
            panic!("no recorded answer for {request}");
        };
        Ok(Response {
            status: *status,
            body: body.clone(),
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
