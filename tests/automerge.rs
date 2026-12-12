#[allow(
    dead_code,
    reason = "each test crate uses its own subset of the helpers"
)]
mod common;

use baseline::github::fake::{FakeOrg, FakeRepo};
use common::DefinitionDir;
use serde_json::{Value, json};

/// A ruleset that requires the checks `contexts`.
fn ruleset(contexts: &[&str]) -> String {
    let checks: Vec<Value> = contexts.iter().map(|c| json!({"context": c})).collect();
    let ruleset = json!({
        "name": "baseline",
        "rules": [{"type": "required_status_checks", "parameters": {
            "strict_required_status_checks_policy": false,
            "required_status_checks": checks,
        }}],
    });
    ruleset.to_string()
}

/// A definition whose ruleset requires `ci-summary` and `news / check`.
fn definition() -> DefinitionDir {
    DefinitionDir::new().file(
        "layers/base/ruleset.json",
        &ruleset(&["ci-summary", "news / check"]),
    )
}

/// A baseline file with layer `base` and the exception `exception`.
fn baseline_file(exception: &str) -> String {
    format!("layers: [base]\nexceptions:\n  - check: ruleset:required_status_checks\n{exception}")
}

#[test]
fn each_repo_requires_the_checks_of_the_standard_ruleset_of_its_layers() {
    let definition = definition().file("layers/rust/ruleset.json", &ruleset(&["ci-summary"]));
    let mut org = FakeOrg::new("whmade")
        .with_repo(FakeRepo::new("app"))
        .with_repo(FakeRepo::new("rusty").with_file("Cargo.toml", "[package]\n"))
        .with_repo(FakeRepo::new("old").archived());

    let out = definition.automerge(&mut org, &[]);

    let expected = "## whmade/app\n\nRequired checks: ci-summary, news / check\n\n\
                    ## whmade/rusty\n\nRequired checks: ci-summary\n\n";
    assert_eq!(out, expected);
}

#[test]
fn a_repo_requires_the_checks_its_exception_expects() {
    let exception = "    expected: [ci-summary, e2e]\n    reason: e2e must gate merges here\n";
    let file = baseline_file(exception);
    let mut org = FakeOrg::new("whmade")
        .with_repo(FakeRepo::new("app").with_file(".github/baseline.yml", &file));

    let out = definition().automerge(&mut org, &[]);

    assert!(
        out.contains("## whmade/app\n\nRequired checks: ci-summary, e2e\n"),
        "{out}"
    );
}

#[test]
fn a_repo_that_ignores_the_required_checks_or_opts_out_requires_none() {
    let ignoring = baseline_file("    reason: no CI here\n");
    let mut org = FakeOrg::new("whmade")
        .with_repo(FakeRepo::new("ignoring").with_file(".github/baseline.yml", &ignoring))
        .with_repo(FakeRepo::new("opted-out").with_file(".github/baseline.yml", "layers: []\n"));

    let out = definition().automerge(&mut org, &[]);

    assert!(
        out.contains("## whmade/ignoring\n\nRequired checks: none\n"),
        "{out}"
    );
    assert!(
        out.contains("## whmade/opted-out\n\nRequired checks: none\n"),
        "{out}"
    );
}

#[test]
fn a_repo_with_an_invalid_baseline_file_requires_unknown_checks() {
    let mut org = FakeOrg::new("whmade")
        .with_repo(FakeRepo::new("unreadable").with_file(".github/baseline.yml", "layers: ["))
        .with_repo(
            FakeRepo::new("unknown-layer")
                .with_file(".github/baseline.yml", "layers: [base, go]\n"),
        )
        .with_repo(FakeRepo::new("wrong-value").with_file(
            ".github/baseline.yml",
            &baseline_file("    expected: true\n    reason: no CI here\n"),
        ))
        .with_repo(FakeRepo::new("no-reason").with_file(
            ".github/baseline.yml",
            &baseline_file("    expected: [ci-summary]\n"),
        ));

    let out = definition().automerge(&mut org, &[]);

    for repo in ["unreadable", "unknown-layer", "wrong-value", "no-reason"] {
        let expected =
            format!("## whmade/{repo}\n\nRequired checks: unknown, the baseline file is invalid\n");
        assert!(out.contains(&expected), "{expected}\n{out}");
    }
}
