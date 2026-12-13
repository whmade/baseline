#[allow(
    dead_code,
    reason = "each test crate uses its own subset of the helpers"
)]
mod common;

use std::fs;
use std::path::Path;

use baseline::github::fake::{FakeOrg, FakeRepo};
use common::{DefinitionDir, SummaryRow, run_check, summary_row};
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
                "required_status_checks": [{"context": "ci-summary"}, {"context": "news / check"}],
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
            "Would open bundle issue \"Adopt the baseline settings\" with 6 settings:\n\
             - ruleset:enforcement (missing)\n\
             - ruleset:conditions (missing)\n\
             - ruleset:deletion (missing)\n\
             - ruleset:pull_request (missing)\n\
             - ruleset:required_status_checks (missing)\n\
             - ruleset:bypass_actors (missing)\n"
        ),
        "{out}"
    );
    assert_eq!(summary_row(&out, "fresh"), Some(row(6)), "{out}");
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
         Expected `[\"ci-summary\",\"news / check\"]`, actual `none`.\n",
        "  - check: ruleset:deletion\n    reason: <why this repo differs>\n",
        "\n<!-- baseline-report bundle\n\
         ruleset:enforcement\n\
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
    FakeRepo::new(name).with_file(".github/baseline.yml", "release: v1.0.0\nlayers: [base]\n")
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
            "Add enforcement to the ruleset",
            "Add conditions to the ruleset",
            "Add deletion to the ruleset",
            "Add pull_request to the ruleset",
            "Add required_status_checks to the ruleset",
            "Add bypass_actors to the ruleset",
        ],
        "{out}"
    );
    let deletion = &issues[2].body;
    for expected in [
        "\n### `ruleset:deletion`\n\nExpected `true`, actual `none`.\n",
        "\n  - check: ruleset:deletion\n    reason: <why this repo differs>\n",
        "\n<!-- baseline-report item\nruleset:deletion\n-->\n",
    ] {
        assert!(deletion.contains(expected), "{expected}\n{deletion}");
    }
    assert!(
        out.contains("Opened #3: issue for ruleset:deletion (missing)\n"),
        "{out}"
    );
}

/// `ruleset` as GitHub returns it: with fields the baseline doesn't
/// prescribe, lists in another order, and a rule of the repo's own.
fn as_github_returns(mut ruleset: Value) -> Value {
    ruleset["rules"][1]["parameters"]["required_reviewers"] = json!([]);
    let checks = &mut ruleset["rules"][2]["parameters"]["required_status_checks"];
    checks.as_array_mut().expect("a list").reverse();
    let rules = ruleset["rules"].as_array_mut().expect("a list");
    rules.push(json!({"type": "creation"}));
    ruleset
}

#[test]
fn a_repo_with_the_standard_ruleset_reports_none_of_its_items() {
    let mut org = FakeOrg::new("whmade")
        .with_repo(adopted("tidy").with_ruleset(as_github_returns(standard())));
    let before = org.clone();

    let out = definition().check(&mut org, &[]);

    assert_eq!(org, before, "{out}");
    assert_eq!(summary_row(&out, "tidy"), Some(row(0)), "{out}");
}

#[test]
fn changing_one_rule_reports_exactly_that_item() {
    let mut ruleset = standard();
    ruleset["rules"][1]["parameters"]["required_approving_review_count"] = json!(1);
    let mut org = FakeOrg::new("whmade").with_repo(adopted("lax").with_ruleset(ruleset));

    let out = definition().check(&mut org, &[]);

    let [issue] = org.issues("lax") else {
        panic!("{out}")
    };
    assert_eq!(issue.title, "Update pull_request in the ruleset");
    for expected in [
        "\n### `ruleset:pull_request`\n\n\
         Expected `{\"required_approving_review_count\":0}`, \
         actual `{\"required_approving_review_count\":1}`.\n",
        "\n  - check: ruleset:pull_request\n\
         \x20   expected: {\"required_approving_review_count\":1}\n",
    ] {
        assert!(issue.body.contains(expected), "{expected}\n{}", issue.body);
    }
    let (_, snippet) = issue.body.split_once("```yaml\n").expect("a snippet");
    let (snippet, _) = snippet.split_once("```").expect("a closed snippet");
    serde_norway::from_str::<serde_norway::Value>(snippet).expect("valid YAML");
    assert!(
        out.contains("Opened #1: issue for ruleset:pull_request (differs)\n"),
        "{out}"
    );
    assert_eq!(summary_row(&out, "lax"), Some(row(1)), "{out}");
}

#[test]
fn a_new_repos_bundle_issue_lists_a_ruleset_besides_the_standard_one() {
    let mut ruleset = standard();
    ruleset["name"] = json!("main: protection #1");
    ruleset["source_type"] = json!("Repository");
    let mut org = FakeOrg::new("whmade").with_repo(FakeRepo::new("other").with_ruleset(ruleset));

    let out = definition().check(&mut org, &[]);

    assert!(
        out.contains(
            "with 7 settings:\n\
             - ruleset:extra:main: protection #1 (exists)\n\
             - ruleset:enforcement (missing)\n"
        ),
        "{out}"
    );
    assert_eq!(summary_row(&out, "other"), Some(row(7)), "{out}");
    let body = &org.issues("other")[0].body;
    let delete = "```sh\ngh api -X DELETE repos/whmade/other/rulesets/1\n```\n";
    assert!(body.contains(delete), "{body}");
    let quoted = "\n  - check: 'ruleset:extra:main: protection #1'\n";
    assert!(body.contains(quoted), "{body}");
}

#[test]
fn a_ruleset_without_a_rule_or_with_an_extra_check_reports_those_items() {
    let mut ruleset = standard();
    let checks = &mut ruleset["rules"][2]["parameters"]["required_status_checks"];
    checks
        .as_array_mut()
        .expect("a list")
        .push(json!({"context": "e2e"}));
    ruleset["rules"].as_array_mut().expect("a list").remove(0);
    let mut org = FakeOrg::new("whmade").with_repo(adopted("own").with_ruleset(ruleset));

    let out = definition().check(&mut org, &["--dry-run"]);

    for expected in [
        "Would open issue for ruleset:deletion (missing)\n",
        "Would open issue for ruleset:required_status_checks (differs)\n",
    ] {
        assert!(out.contains(expected), "{expected}\n{out}");
    }
    assert_eq!(summary_row(&out, "own"), Some(row(2)), "{out}");
}

#[test]
fn a_disabled_ruleset_reports_its_enforcement() {
    let mut ruleset = standard();
    ruleset["enforcement"] = json!("disabled");
    let mut org = FakeOrg::new("whmade").with_repo(adopted("off").with_ruleset(ruleset));

    let out = definition().check(&mut org, &["--dry-run"]);

    assert!(
        out.contains("Would open issue for ruleset:enforcement (differs)\n"),
        "{out}"
    );
    assert_eq!(summary_row(&out, "off"), Some(row(1)), "{out}");
}

/// The ruleset's `gh api` command in a report, the only one with a
/// heredoc: its command line up to the heredoc, and the JSON it sends.
fn gh_api_command(body: &str) -> (&str, Value) {
    let (before, rest) = body.split_once(" <<'EOF'\n").expect("a heredoc");
    let (_, line) = before.rsplit_once('\n').expect("a command line");
    let (json, _) = rest.split_once("\nEOF\n```\n").expect("the heredoc's end");
    (line, serde_json::from_str(json).expect("JSON"))
}

#[test]
fn the_command_in_the_report_creates_the_standard_ruleset() {
    let mut org = FakeOrg::new("whmade").with_repo(FakeRepo::new("fresh"));

    definition().check(&mut org, &[]);

    let body = &org.issues("fresh")[0].body;
    let comply = "\n### `ruleset:bypass_actors`\n\n\
                  Expected `[{\"actor_id\":1,\"actor_type\":\"User\",\"bypass_mode\":\"always\"}]`, \
                  actual `none`.\n\
                  \n\
                  ### All ruleset items\n\
                  \n\
                  Comply with the ruleset in the GitHub UI under Settings > Rules > \
                  Rulesets > New ruleset > New branch ruleset, or create the ruleset \
                  \"baseline\" by running:\n\
                  \n\
                  ```sh\n";
    assert!(body.contains(comply), "{body}");
    assert_eq!(body.matches("```sh\n").count(), 1, "{body}");
    let (line, ruleset) = gh_api_command(body);
    assert_eq!(line, "gh api -X POST repos/whmade/fresh/rulesets --input -");
    let mut created =
        FakeOrg::new("whmade").with_repo(FakeRepo::new("fresh").with_ruleset(ruleset));
    let out = definition().check(&mut created, &["--dry-run"]);
    assert_eq!(summary_row(&out, "fresh"), Some(row(0)), "{out}");
}

#[test]
fn the_command_in_the_report_updates_the_repos_ruleset_of_that_name() {
    let mut ruleset = standard();
    ruleset["rules"][0] = json!({"type": "creation"});
    let mut org = FakeOrg::new("whmade").with_repo(
        adopted("lax")
            .with_ruleset(json!({"name": "tags", "target": "tag"}))
            .with_ruleset(ruleset),
    );

    definition().check(&mut org, &[]);

    let [issue] = org.issues("lax") else {
        panic!("{:#?}", org.issues("lax"))
    };
    let comply = "\n### `ruleset:deletion`\n\nExpected `true`, actual `none`.\n\n\
                  Comply with the ruleset in the GitHub UI under Settings > Rules > \
                  Rulesets > \"baseline\", or run this, which replaces that ruleset \
                  with the baseline's, keeps the items `.github/baseline.yml` \
                  ignores as they are, and drops whatever else the repo added to it:\n";
    assert!(issue.body.contains(comply), "{}", issue.body);
    let (line, sent) = gh_api_command(&issue.body);
    assert_eq!(line, "gh api -X PUT repos/whmade/lax/rulesets/2 --input -");
    assert_eq!(sent, standard());
}

/// A repo whose baseline file declares the base layer and `exceptions`,
/// the entries of its `exceptions:` key.
fn excepting(name: &str, exceptions: &str) -> FakeRepo {
    let file = format!("release: v1.0.0\nlayers: [base]\nexceptions:\n{exceptions}");
    FakeRepo::new(name).with_file(".github/baseline.yml", &file)
}

/// A repo whose baseline file declares the base layer and ignores the
/// ruleset items `ignored` by exception.
fn ignoring(name: &str, ignored: &[&str]) -> FakeRepo {
    let entries: String = ignored
        .iter()
        .map(|item| format!("  - check: ruleset:{item}\n    reason: this repo differs\n"))
        .collect();
    excepting(name, &entries)
}

#[test]
fn an_exception_without_expected_value_ignores_the_ruleset_item() {
    let mut org = FakeOrg::new("whmade").with_repo(ignoring("loose", &["deletion"]));

    let out = definition().check(&mut org, &[]);

    assert_eq!(org.issues("loose").len(), 5, "{out}");
    assert!(
        out.contains("Ignored by exception:\n- ruleset:deletion (missing)\n\n"),
        "{out}"
    );
    let ignored = SummaryRow {
        ignored_by_exception: 1,
        ..row(5)
    };
    assert_eq!(summary_row(&out, "loose"), Some(ignored), "{out}");
}

#[test]
fn an_ignored_ruleset_item_gives_no_warning_on_a_private_repo() {
    let mut org = FakeOrg::new("whmade").with_repo(ignoring("hidden", &["deletion"]).private());

    let out = definition().check(&mut org, &[]);

    assert!(!out.contains("Warning: ruleset:deletion"), "{out}");
    assert!(out.contains("Warning: ruleset:pull_request"), "{out}");
    let warned = SummaryRow {
        warnings: 5,
        ..row(0)
    };
    assert_eq!(summary_row(&out, "hidden"), Some(warned), "{out}");
}

#[test]
fn the_command_keeps_each_ignored_item_as_the_repo_has_it() {
    let mut ruleset = standard();
    ruleset["enforcement"] = json!("disabled");
    ruleset["conditions"]["ref_name"]["include"] = json!(["main"]);
    ruleset["rules"][1]["parameters"]["required_approving_review_count"] = json!(2);
    ruleset["rules"].as_array_mut().expect("a list").remove(0);
    ruleset
        .as_object_mut()
        .expect("an object")
        .remove("bypass_actors");
    let ignored = ["enforcement", "conditions", "deletion", "pull_request"];
    let strict = ignoring("strict", &ignored).with_ruleset(ruleset.clone());
    let mut org = FakeOrg::new("whmade").with_repo(strict);

    definition().check(&mut org, &[]);

    let [issue] = org.issues("strict") else {
        panic!("{:#?}", org.issues("strict"))
    };
    assert_eq!(issue.title, "Add bypass_actors to the ruleset");
    let (line, sent) = gh_api_command(&issue.body);
    assert_eq!(
        line,
        "gh api -X PUT repos/whmade/strict/rulesets/1 --input -"
    );
    let mut complied = ruleset;
    complied["bypass_actors"] = standard()["bypass_actors"].clone();
    assert_eq!(sent, complied);
}

#[test]
fn the_command_creates_the_ruleset_without_an_ignored_item_but_with_its_targets() {
    let ignored = ["enforcement", "conditions", "bypass_actors"];
    let mut org = FakeOrg::new("whmade").with_repo(ignoring("fresh", &ignored));

    definition().check(&mut org, &[]);

    let issues = org.issues("fresh");
    assert_eq!(issues.len(), 3, "{issues:#?}");
    let (line, sent) = gh_api_command(&issues[0].body);
    assert_eq!(line, "gh api -X POST repos/whmade/fresh/rulesets --input -");
    let mut created = standard();
    created
        .as_object_mut()
        .expect("an object")
        .remove("bypass_actors");
    assert_eq!(sent, created);
}

/// Like the exception of the spec's example baseline file: the repo
/// requires an extra check.
const E2E: &str = "  - check: ruleset:required_status_checks\n    \
                   expected: [ci-summary, news / check, e2e]\n    \
                   reason: e2e must gate merges here\n";

/// The standard ruleset, but requiring the status checks `checks`.
fn requiring(checks: &[&str]) -> Value {
    let mut ruleset = standard();
    let checks: Vec<Value> = checks.iter().map(|name| json!({"context": name})).collect();
    ruleset["rules"][2]["parameters"]["required_status_checks"] = json!(checks);
    ruleset
}

#[test]
fn an_exception_expecting_the_repos_required_checks_reports_nothing() {
    let ruleset = requiring(&["e2e", "ci-summary", "news / check"]);
    let mut org = FakeOrg::new("whmade").with_repo(excepting("gated", E2E).with_ruleset(ruleset));
    let before = org.clone();

    let out = definition().check(&mut org, &[]);

    assert_eq!(org, before, "{out}");
    assert_eq!(summary_row(&out, "gated"), Some(row(0)), "{out}");
}

#[test]
fn required_checks_drifting_from_the_expected_ones_are_reported_with_them() {
    let mut org =
        FakeOrg::new("whmade").with_repo(excepting("gated", E2E).with_ruleset(standard()));

    let out = definition().check(&mut org, &[]);

    let [issue] = org.issues("gated") else {
        panic!("{out}")
    };
    assert_eq!(issue.title, "Update required_status_checks in the ruleset");
    let entry = "\n### `ruleset:required_status_checks`\n\n\
                 Expected `[\"ci-summary\",\"news / check\",\"e2e\"]`, \
                 actual `[\"ci-summary\",\"news / check\"]`.\n";
    assert!(issue.body.contains(entry), "{}", issue.body);
    assert!(
        out.contains("Opened #1: issue for ruleset:required_status_checks (differs)\n"),
        "{out}"
    );
}

#[test]
fn required_checks_differing_in_another_parameter_than_their_names_are_drift() {
    let parameters = json!({
        "strict_required_status_checks_policy": false,
        "do_not_enforce_on_create": true,
        "required_status_checks": [
            {"context": "ci-summary", "integration_id": 15368},
            {"context": "news / check"},
        ],
    });
    let with = |parameters: &Value| {
        let mut ruleset = standard();
        ruleset["rules"][2]["parameters"] = parameters.clone();
        ruleset
    };
    let definition =
        DefinitionDir::new().file("layers/base/ruleset.json", &with(&parameters).to_string());
    let pin = "/required_status_checks/0";
    for (object, key, value) in [
        ("", "do_not_enforce_on_create", Some(json!(false))),
        ("", "do_not_enforce_on_create", None),
        (
            "",
            "strict_required_status_checks_policy",
            Some(json!(true)),
        ),
        (pin, "integration_id", Some(json!(57789))),
        (pin, "integration_id", None),
    ] {
        let mut drifted = parameters.clone();
        let edited = drifted.pointer_mut(object).and_then(Value::as_object_mut);
        let edited = edited.expect("an object");
        match value {
            Some(value) => edited.insert(key.to_string(), value),
            None => edited.remove(key),
        };
        let repo = adopted("ui").with_ruleset(with(&drifted));
        let mut org = FakeOrg::new("whmade").with_repo(repo);

        let out = definition.check(&mut org, &[]);

        let [issue] = org.issues("ui") else {
            panic!("{out}")
        };
        assert_eq!(issue.title, "Update required_status_checks in the ruleset");
        let entry = format!(
            "\n### `ruleset:required_status_checks`\n\n\
             Expected `{parameters}`, actual `{drifted}`.\n"
        );
        assert!(issue.body.contains(&entry), "{entry}\n{}", issue.body);
        // An exception's check names can't allow it, so only ignoring the rule diverges.
        let exception = "  - check: ruleset:required_status_checks\n    \
                         reason: <why this repo differs>\n";
        assert!(issue.body.contains(exception), "{}", issue.body);
        let (_, sent) = gh_api_command(&issue.body);
        assert_eq!(sent, with(&parameters));
        assert_eq!(summary_row(&out, "ui"), Some(row(1)), "{out}");
    }
}

#[test]
fn the_command_sends_the_required_checks_the_repo_expects() {
    let mut pinned = standard();
    pinned["rules"][2]["parameters"]["required_status_checks"][0]["integration_id"] = json!(15368);
    let definition = DefinitionDir::new().file("layers/base/ruleset.json", &pinned.to_string());
    let mut org =
        FakeOrg::new("whmade").with_repo(excepting("gated", E2E).with_ruleset(pinned.clone()));

    definition.check(&mut org, &[]);

    let [issue] = org.issues("gated") else {
        panic!("{:#?}", org.issues("gated"))
    };
    let (_, sent) = gh_api_command(&issue.body);
    let mut expected = pinned;
    expected["rules"][2]["parameters"]["required_status_checks"] = json!([
        {"context": "ci-summary", "integration_id": 15368},
        {"context": "news / check"},
        {"context": "e2e"},
    ]);
    assert_eq!(sent, expected);
}

#[test]
fn an_exception_expecting_the_repos_rule_parameters_reports_nothing() {
    let exceptions = "  - check: ruleset:pull_request\n    \
                      expected: {required_approving_review_count: 1}\n    \
                      reason: a second maintainer reviews\n";
    let mut ruleset = standard();
    ruleset["rules"][1]["parameters"]["required_approving_review_count"] = json!(1);
    let repo = excepting("reviewed", exceptions).with_ruleset(ruleset);
    let mut org = FakeOrg::new("whmade").with_repo(repo);

    let out = definition().check(&mut org, &[]);

    assert_eq!(summary_row(&out, "reviewed"), Some(row(0)), "{out}");
}

#[test]
fn an_exception_expecting_a_disabled_ruleset_reports_nothing() {
    let exceptions = "  - check: ruleset:enforcement\n    \
                      expected: disabled\n    \
                      reason: not ready to gate merges\n";
    let mut ruleset = standard();
    ruleset["enforcement"] = json!("disabled");
    let mut org =
        FakeOrg::new("whmade").with_repo(excepting("paused", exceptions).with_ruleset(ruleset));

    let out = definition().check(&mut org, &[]);

    assert_eq!(summary_row(&out, "paused"), Some(row(0)), "{out}");
}

#[test]
fn an_expected_value_the_ruleset_item_cant_have_makes_the_file_invalid() {
    for (item, expected) in [
        ("required_status_checks", "e2e"),
        ("deletion", "false"),
        ("pull_request", "{}"),
        ("bypass_actors", "[whme]"),
    ] {
        let exceptions =
            format!("  - check: ruleset:{item}\n    expected: {expected}\n    reason: typo\n");
        let mut org = FakeOrg::new("whmade").with_repo(excepting("typo", &exceptions));

        let out = definition().check(&mut org, &["--dry-run"]);

        let problem = format!(
            "Invalid baseline file:\n\
             - the exception for `ruleset:{item}` expects a value this item can't have\n\n"
        );
        assert!(out.contains(&problem), "{out}");
    }
}

#[test]
fn a_private_repo_whose_rulesets_the_plan_refuses_gets_warnings_not_issue_entries() {
    let mut org = FakeOrg::new("whmade").with_repo(FakeRepo::new("hidden").private());

    let out = definition().check(&mut org, &[]);

    assert!(org.issues("hidden").is_empty(), "{out}");
    for item in [
        "enforcement",
        "conditions",
        "deletion",
        "pull_request",
        "required_status_checks",
        "bypass_actors",
    ] {
        let warning = format!(
            "Warning: ruleset:{item} not checked: \
             GitHub Free doesn't offer it on private repos\n"
        );
        assert!(out.contains(&warning), "{out}");
    }
    let warned = SummaryRow {
        warnings: 6,
        ..row(0)
    };
    assert_eq!(summary_row(&out, "hidden"), Some(warned), "{out}");
}

#[test]
fn rulesets_the_plan_refuses_on_a_public_repo_fail_the_run() {
    let mut org = FakeOrg::new("whmade").with_repo(FakeRepo::new("open").refusing_rulesets());

    let error = definition().check_error(&mut org, &[]);

    assert!(
        error.starts_with("checking whmade/open: reading the rulesets: GitHub refused"),
        "{error}"
    );
    assert!(org.issues("open").is_empty(), "{:#?}", org.issues("open"));
}

#[test]
fn once_a_private_repo_goes_public_its_ruleset_items_are_reported() {
    let mut org = FakeOrg::new("whmade").with_repo(FakeRepo::new("hidden").private());
    definition().check(&mut org, &[]);
    org.make_public("hidden");

    let out = definition().check(&mut org, &[]);

    assert!(
        out.contains("Opened #1: bundle issue \"Adopt the baseline settings\" with 6 settings:\n"),
        "{out}"
    );
    assert_eq!(summary_row(&out, "hidden"), Some(row(6)), "{out}");
}

/// Runs the check with the repo's own definition on a new repo without a
/// ruleset, and returns the output and the bundle issue's body.
fn check_with_the_real_definition() -> (String, String) {
    let mut org = FakeOrg::new("whmade")
        .with_release("baseline", "v1.0.0")
        .with_repo(FakeRepo::new("fresh"));
    let (result, out) = run_check(Path::new(env!("CARGO_MANIFEST_DIR")), &mut org, &[]);
    result.expect("check succeeds");
    let issue = org.issues("fresh").first().expect("a bundle issue");
    (out, issue.body.clone())
}

#[test]
fn the_base_layer_prescribes_the_ruleset_of_the_spec() {
    let (out, body) = check_with_the_real_definition();

    assert!(
        out.contains(
            "- ruleset:enforcement (missing)\n\
             - ruleset:conditions (missing)\n\
             - ruleset:deletion (missing)\n\
             - ruleset:non_fast_forward (missing)\n\
             - ruleset:pull_request (missing)\n\
             - ruleset:required_status_checks (missing)\n\
             - ruleset:bypass_actors (missing)\n\n"
        ),
        "{out}"
    );
    let (_, ruleset) = gh_api_command(&body);
    let github_actions = 15368;
    let whme = 43786929;
    let spec = json!({
        "name": "baseline",
        "target": "branch",
        "enforcement": "active",
        "conditions": {"ref_name": {
            "include": ["~DEFAULT_BRANCH", "refs/heads/*-maintenance"],
            "exclude": [],
        }},
        "rules": [
            {"type": "deletion"},
            {"type": "non_fast_forward"},
            {"type": "pull_request", "parameters": {
                "required_approving_review_count": 0,
                "required_review_thread_resolution": true,
                "dismiss_stale_reviews_on_push": false,
                "require_code_owner_review": false,
                "require_last_push_approval": false,
                "allowed_merge_methods": ["squash"],
            }},
            {"type": "required_status_checks", "parameters": {
                "strict_required_status_checks_policy": false,
                "do_not_enforce_on_create": true,
                "required_status_checks": [
                    {"context": "ci-summary", "integration_id": github_actions},
                    {"context": "news-fragment-check / check", "integration_id": github_actions},
                ],
            }},
        ],
        "bypass_actors": [{"actor_id": whme, "actor_type": "User", "bypass_mode": "always"}],
    });
    assert_eq!(ruleset, spec);
}

/// The YAML file at `path` in this repo.
fn yaml(path: &str) -> serde_norway::Value {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(path);
    let text = fs::read_to_string(&path).unwrap_or_else(|_| panic!("{}", path.display()));
    serde_norway::from_str(&text).expect("valid YAML")
}

/// The jobs of `workflow`, each with the name GitHub reports it by: its
/// `name`, or else its id.
fn jobs(workflow: &serde_norway::Value) -> Vec<(&str, &serde_norway::Value)> {
    let jobs = workflow["jobs"].as_mapping().expect("jobs");
    jobs.iter()
        .map(|(id, job)| (job["name"].as_str().or(id.as_str()).expect("a name"), job))
        .collect()
}

#[test]
fn the_ruleset_requires_the_checks_the_ci_and_the_news_fragment_check_report() {
    let caller = yaml("layers/base/caller/.github/workflows/news-fragment-check.yml.jinja");
    let caller_jobs: Vec<&str> = jobs(&caller)
        .into_iter()
        .filter(|(_, job)| {
            let uses = job["uses"].as_str().unwrap_or_default();
            uses.starts_with("whmade/baseline/.github/workflows/reusable-news-fragment-check.yml@")
        })
        .map(|(name, _)| name)
        .collect();
    let called = yaml(".github/workflows/reusable-news-fragment-check.yml");
    let [caller_job] = caller_jobs[..] else {
        panic!("one job calls the news fragment check: {caller_jobs:?}")
    };
    let [(called_job, _)] = jobs(&called)[..] else {
        panic!("the news fragment check has one job")
    };
    for ci in [
        "layers/base/starter/.github/workflows/pre-submit.yml",
        "layers/rust/starter/.github/workflows/pre-submit.yml",
    ] {
        let has_ci_summary = jobs(&yaml(ci))
            .iter()
            .any(|(name, _)| *name == "ci-summary");
        assert!(has_ci_summary, "{ci}");
    }

    let (_, body) = check_with_the_real_definition();

    let (_, ruleset) = gh_api_command(&body);
    let rule = ruleset["rules"]
        .as_array()
        .expect("rules")
        .iter()
        .find(|rule| rule["type"] == "required_status_checks")
        .expect("a rule that requires status checks");
    let contexts: Vec<&str> = rule["parameters"]["required_status_checks"]
        .as_array()
        .expect("required status checks")
        .iter()
        .map(|check| check["context"].as_str().expect("a name"))
        .collect();
    let news_check = format!("{caller_job} / {called_job}");
    assert_eq!(contexts, ["ci-summary", news_check.as_str()]);
}

/// A branch ruleset of the repo's own, as GitHub's REST API returns it.
fn own_ruleset(name: &str) -> Value {
    json!({"name": name, "target": "branch", "source_type": "Repository", "enforcement": "active"})
}

#[test]
fn an_adopted_repo_gets_one_issue_per_branch_ruleset_besides_the_standard_one() {
    let repo = adopted("gated")
        .with_ruleset(standard())
        .with_ruleset(own_ruleset("CI gate"))
        .with_ruleset(own_ruleset("main - require validate"));
    let mut org = FakeOrg::new("whmade").with_repo(repo);

    let out = definition().check(&mut org, &[]);

    let issues = org.issues("gated");
    let titles: Vec<&str> = issues.iter().map(|issue| issue.title.as_str()).collect();
    assert_eq!(
        titles,
        [
            "Delete the ruleset \"CI gate\"",
            "Delete the ruleset \"main - require validate\"",
        ],
        "{out}"
    );
    let body = &issues[0].body;
    for expected in [
        "\n### `ruleset:extra:CI gate`\n\n\
         Expected only the standard ruleset, actual also the branch ruleset \"CI gate\".\n\n\
         Comply in the GitHub UI under Settings > Rules > Rulesets > \"CI gate\", then the \
         menu next to its name > \"Delete ruleset\", or run:\n\n\
         ```sh\ngh api -X DELETE repos/whmade/gated/rulesets/2\n```\n",
        "\n  - check: ruleset:extra:CI gate\n    reason: <why this repo differs>\n",
        "\n<!-- baseline-report item\nruleset:extra:CI gate\n-->\n",
    ] {
        assert!(body.contains(expected), "{expected}\n{body}");
    }
    assert!(
        out.contains("Opened #1: issue for ruleset:extra:CI gate (exists)\n"),
        "{out}"
    );

    let again = definition().check(&mut org, &[]);

    assert_eq!(org.issues("gated").len(), 2, "{again}");
    assert!(
        again.contains("Already reported in #1:\n- ruleset:extra:CI gate (exists)\n"),
        "{again}"
    );
}

#[test]
fn rulesets_of_the_org_or_for_tags_are_not_besides_the_standard_one() {
    let mut tags = own_ruleset("release tags");
    tags["target"] = json!("tag");
    let mut org_wide = own_ruleset("org gate");
    org_wide["source_type"] = json!("Organization");
    let repo = adopted("tidy")
        .with_ruleset(standard())
        .with_ruleset(tags)
        .with_ruleset(org_wide);
    let mut org = FakeOrg::new("whmade").with_repo(repo);

    let out = definition().check(&mut org, &["--dry-run"]);

    assert_eq!(summary_row(&out, "tidy"), Some(row(0)), "{out}");
}

#[test]
fn an_exception_keeps_a_ruleset_besides_the_standard_one() {
    let exceptions = "  - check: ruleset:extra:CI gate\n    reason: gates merges on e2e\n";
    let repo = excepting("gated", exceptions)
        .with_ruleset(standard())
        .with_ruleset(own_ruleset("CI gate"));
    let mut org = FakeOrg::new("whmade").with_repo(repo);

    let out = definition().check(&mut org, &[]);

    assert!(org.issues("gated").is_empty(), "{out}");
    assert!(
        out.contains("Ignored by exception:\n- ruleset:extra:CI gate (exists)\n\n"),
        "{out}"
    );
    let ignored = SummaryRow {
        ignored_by_exception: 1,
        ..row(0)
    };
    assert_eq!(summary_row(&out, "gated"), Some(ignored), "{out}");
}

#[test]
fn an_exception_can_only_ignore_a_ruleset_besides_the_standard_one() {
    let exceptions = "  - check: ruleset:extra:CI gate\n    expected: {}\n    reason: typo\n";
    let mut org = FakeOrg::new("whmade").with_repo(excepting("gated", exceptions));

    let out = definition().check(&mut org, &["--dry-run"]);

    let problem = "- the exception for `ruleset:extra:CI gate` has an `expected` value, \
                   but a ruleset besides the standard one can only be ignored\n";
    assert!(out.contains(problem), "{out}");
}

#[test]
fn without_a_standard_ruleset_an_exception_for_a_ruleset_besides_it_is_unknown() {
    let exceptions = "  - check: ruleset:extra:CI gate\n    reason: gates merges on e2e\n";
    let mut org = FakeOrg::new("whmade").with_repo(excepting("gated", exceptions));
    let definition = DefinitionDir::new().file("layers/base/settings.yml", "has_wiki: true\n");

    let out = definition.check(&mut org, &["--dry-run"]);

    let problem =
        "- unknown check id `ruleset:extra:CI gate`: no item of this repo's layers has it\n";
    assert!(out.contains(problem), "{out}");
}
