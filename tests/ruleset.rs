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
