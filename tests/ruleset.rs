#[allow(
    dead_code,
    reason = "each test crate uses its own subset of the helpers"
)]
mod common;

use baseline::github::fake::{FakeOrg, FakeRepo};
use common::{DefinitionDir, SummaryRow, summary_row};
use serde_json::{Value, json};

/// A small standard ruleset, in the shape GitHub's REST API takes and
/// returns it.
fn standard() -> Value {
    json!({
        "name": "baseline",
        "target": "branch",
        "enforcement": "active",
        "conditions": {"ref_name": {"include": ["~DEFAULT_BRANCH"], "exclude": []}},
        "rules": [
            {"type": "deletion"},
            {"type": "pull_request", "parameters": {"required_approving_review_count": 0}},
            {"type": "required_status_checks", "parameters": {
                "strict_required_status_checks_policy": false,
                "required_status_checks": [{"context": "ci-summary", "integration_id": 15368}],
            }},
        ],
        "bypass_actors": [{"actor_id": 1, "actor_type": "User", "bypass_mode": "always"}],
    })
}

fn definition() -> DefinitionDir {
    DefinitionDir::new().file("layers/base/ruleset.json", &standard().to_string())
}

fn row(drift_found: usize) -> SummaryRow {
    SummaryRow {
        layers: "base".to_string(),
        drift_found,
        newly_reported: drift_found,
        already_reported: 0,
        ignored_by_exception: 0,
        warnings: 0,
    }
}

#[test]
fn dry_run_on_a_repo_without_the_ruleset_lists_each_ruleset_item_by_check_id() {
    let mut org = FakeOrg::new("whmade").with_repo(FakeRepo::new("fresh"));
    let before = org.clone();

    let out = definition().check(&mut org, &["--dry-run"]);

    assert!(
        out.contains(
            "Would open bundle issue \"Adopt the baseline settings\" with 5 settings:\n\
             - ruleset:conditions (missing)\n\
             - ruleset:deletion (missing)\n\
             - ruleset:pull_request (missing)\n\
             - ruleset:required_status_checks (missing)\n\
             - ruleset:bypass_actors (missing)\n"
        ),
        "{out}"
    );
    assert_eq!(summary_row(&out, "fresh"), Some(row(5)), "{out}");
    assert_eq!(org, before);
}

#[test]
fn the_bundle_issue_shows_what_each_ruleset_item_expects_and_has() {
    let mut org = FakeOrg::new("whmade").with_repo(FakeRepo::new("fresh"));

    let out = definition().check(&mut org, &[]);

    let [issue] = org.issues("fresh") else {
        panic!("{out}")
    };
    for expected in [
        "\n### `ruleset:conditions`\n\n\
         Expected `{\"ref_name\":{\"exclude\":[],\"include\":[\"~DEFAULT_BRANCH\"]}}`, \
         actual `none`.\n",
        "\n### `ruleset:deletion`\n\nExpected `true`, actual `none`.\n",
        "\n### `ruleset:required_status_checks`\n\n\
         Expected `[\"ci-summary\"]`, actual `none`.\n",
        "  - check: ruleset:deletion\n    reason: <why this repo differs>\n",
        "\n<!-- baseline-report bundle\n\
         ruleset:conditions\n\
         ruleset:deletion\n\
         ruleset:pull_request\n\
         ruleset:required_status_checks\n\
         ruleset:bypass_actors\n\
         -->\n",
    ] {
        assert!(issue.body.contains(expected), "{expected}\n{}", issue.body);
    }
}

/// A repo whose default branch has a baseline file.
fn adopted(name: &str) -> FakeRepo {
    FakeRepo::new(name).with_file(".github/baseline.yml", "layers: [base]\n")
}

#[test]
fn an_adopted_repo_gets_one_issue_per_ruleset_item() {
    let mut org = FakeOrg::new("whmade").with_repo(adopted("grown"));

    let out = definition().check(&mut org, &[]);

    let issues = org.issues("grown");
    let titles: Vec<&str> = issues.iter().map(|issue| issue.title.as_str()).collect();
    assert_eq!(
        titles,
        [
            "Add conditions to the ruleset",
            "Add deletion to the ruleset",
            "Add pull_request to the ruleset",
            "Add required_status_checks to the ruleset",
            "Add bypass_actors to the ruleset",
        ],
        "{out}"
    );
    let deletion = &issues[1].body;
    for expected in [
        "\n### `ruleset:deletion`\n\nExpected `true`, actual `none`.\n",
        "\n  - check: ruleset:deletion\n    reason: <why this repo differs>\n",
        "\n<!-- baseline-report item\nruleset:deletion\n-->\n",
    ] {
        assert!(deletion.contains(expected), "{expected}\n{deletion}");
    }
    assert!(
        out.contains("Opened #2: issue for ruleset:deletion (missing)\n"),
        "{out}"
    );
}
