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
fn a_ruleset_under_another_name_is_not_the_standard_one() {
    let mut ruleset = standard();
    ruleset["name"] = json!("main protection");
    let mut org = FakeOrg::new("whmade").with_repo(FakeRepo::new("other").with_ruleset(ruleset));

    let out = definition().check(&mut org, &["--dry-run"]);

    assert!(out.contains("with 6 settings:\n"), "{out}");
    assert_eq!(summary_row(&out, "other"), Some(row(6)), "{out}");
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

/// The `gh api` command in a report: its command line up to the heredoc,
/// and the JSON it sends.
fn gh_api_command(body: &str) -> (&str, Value) {
    let (_, command) = body.split_once("```sh\n").expect("a command");
    let (line, rest) = command.split_once(" <<'EOF'\n").expect("a heredoc");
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

/// A repo whose baseline file declares the base layer and ignores the
/// ruleset items `ignored` by exception.
fn ignoring(name: &str, ignored: &[&str]) -> FakeRepo {
    let entries: String = ignored
        .iter()
        .map(|item| format!("  - check: ruleset:{item}\n    reason: this repo differs\n"))
        .collect();
    let file = format!("layers: [base]\nexceptions:\n{entries}");
    FakeRepo::new(name).with_file(".github/baseline.yml", &file)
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
