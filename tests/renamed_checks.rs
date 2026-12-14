//! A PR that renames a check the repo's rulesets require says so.

#[allow(
    dead_code,
    reason = "each test crate uses its own subset of the helpers"
)]
mod common;

use baseline::github::GitHub;
use baseline::github::fake::{FakeOrg, FakeRepo};
use common::DefinitionDir;
use serde_json::{Value, json};

const WORKFLOW: &str = ".github/workflows/news.yml";

/// The repo's own workflow, which reports `news`.
const OWN: &str = "jobs:\n  news:\n    runs-on: ubuntu-latest\n";

/// The baseline's, which reports `news / check`.
const CALLER: &str = "jobs:\n  news:\n    uses: whmade/baseline/news.yml@v1.0.0\n";

/// An active ruleset of the repo for the default branch that requires `checks`.
fn ruleset(name: &str, checks: &[&str]) -> Value {
    let checks: Vec<Value> = checks.iter().map(|it| json!({"context": it})).collect();
    json!({
        "name": name,
        "target": "branch",
        "source_type": "Repository",
        "enforcement": "active",
        "conditions": {"ref_name": {"include": ["~DEFAULT_BRANCH"], "exclude": []}},
        "rules": [{
            "type": "required_status_checks",
            "parameters": {"required_status_checks": checks},
        }],
    })
}

/// The baseline's ruleset.
fn standard() -> Value {
    ruleset("baseline", &["ci-summary", "news / check"])
}

/// A definition whose base layer has `CALLER` and requires its check.
fn definition() -> DefinitionDir {
    DefinitionDir::new()
        .file(&format!("layers/base/synced/{WORKFLOW}"), CALLER)
        .file("layers/base/ruleset.json", &standard().to_string())
}

/// A new repo that has `workflow` and `ruleset`.
fn repo(workflow: &str, ruleset: Value) -> FakeRepo {
    let repo = FakeRepo::new("repo").with_ruleset(ruleset);
    repo.with_file(WORKFLOW, workflow)
}

/// What the body of the repo's PR at `index` says after "Merge this PR.".
fn comply(org: &FakeOrg, index: usize) -> &str {
    let body = &org.pull_requests("repo")[index].body;
    let (_, rest) = body.split_once("\nMerge this PR.\n").expect("comply");
    rest.split_once("\n## Diverge\n").expect("diverge").0
}

/// The section of a PR whose ruleset "CI gate" requires `news`.
const SECTION: &str = "\n### Renamed required checks\n\n\
    This repo's rulesets require checks that no longer report under these names once \
    this PR changes their workflow, so GitHub blocks its merge:\n\n\
    - The ruleset \"CI gate\" requires `news`.\n";

/// The baseline file of an adopted repo.
const ADOPTED: &str = "release: v1.0.0\nlayers: [base]\n";

/// Gives PR #1 of the only repo another body.
fn edit(org: &mut FakeOrg, body: &str) {
    let repo = org.list_repos().expect("repos").remove(0);
    let edited = org.edit_pull_request(&repo, 1, None, Some(body));
    edited.expect("PR #1");
}

#[test]
fn an_open_pr_loses_the_section_once_it_renames_no_required_check_unless_someone_edited_it() {
    let new = || repo(OWN, ruleset("CI gate", &["lint"]));
    let adopted = new().with_file(".github/baseline.yml", ADOPTED);
    for repo in [new(), adopted] {
        let mut org = FakeOrg::new("whmade").with_repo(repo);
        definition().check(&mut org, &[]);
        let body = |org: &FakeOrg| org.pull_requests("repo")[0].body.clone();
        let without = body(&org);
        assert_eq!(comply(&org, 0), "");
        let with = without.replace("\n## Diverge\n", &format!("{SECTION}\n## Diverge\n"));
        let noted = with.replace("\n## Diverge\n", "\n### Our notes\n\nWait.\n\n## Diverge\n");
        let inside = with.replace("\n## Diverge\n", "\nWait.\n\n## Diverge\n");
        // As GitHub's UI saves it.
        edit(&mut org, &inside.replace('\n', "\r\n"));

        let out = definition().check(&mut org, &[]);

        assert!(out.contains("Updated the body of #1: "), "{out}");
        assert_eq!(body(&org), without);
        for edited in [format!("Ours\n\n{with}"), noted] {
            edit(&mut org, &edited);
            definition().check(&mut org, &[]);
            assert_eq!(body(&org), edited);
        }
    }
}
