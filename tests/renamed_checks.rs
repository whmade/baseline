//! A PR that renames a check the repo's rulesets require says so, and how to
//! get it merged.

#[allow(
    dead_code,
    reason = "each test crate uses its own subset of the helpers"
)]
mod common;

use std::slice;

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
    - The ruleset \"CI gate\" requires `news` (now `news / check`).\n";

/// When to take the steps that follow.
const WHEN: &str = "\nDo this right before merging this PR, not earlier: from then on, the new \
    name blocks every other PR until this one is merged.\n";

/// What `comply` says after `SECTION` without the ruleset it sends, and that.
fn steps(comply: &str) -> (String, Value) {
    let steps = comply.strip_prefix(SECTION).expect("the section");
    let (before, rest) = steps.split_once("<<'EOF'\n").expect("a heredoc");
    let (sent, after) = rest.split_once("\nEOF\n").expect("the heredoc's end");
    let sent = serde_json::from_str(sent).expect("JSON");
    (format!("{before}{after}"), sent)
}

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

#[test]
fn a_bundle_pr_names_the_renamed_check_and_how_to_replace_the_ruleset_requiring_it() {
    let repo = repo(OWN, ruleset("CI gate", &["ci-summary", "news"]));
    let repo = repo.with_ruleset(ruleset("Other", &["ci-summary"]));
    let mut org = FakeOrg::new("whmade").with_repo(repo);

    definition().check(&mut org, &[]);

    let (steps, sent) = steps(comply(&org, 0));
    let expected = "\nCreate the ruleset \"baseline\":\n\n\
                    ```sh\ngh api -X POST repos/whmade/repo/rulesets --input - ```\n\n\
                    Once that has worked, delete the ruleset \"CI gate\":\n\n\
                    ```sh\ngh api -X DELETE repos/whmade/repo/rulesets/1\n```\n";
    assert_eq!(steps, format!("{WHEN}{expected}"));
    assert_eq!(sent, standard());
}

#[test]
fn an_open_pr_gains_the_section_unless_someone_edited_it() {
    let new = || repo(OWN, ruleset("CI gate", &["news"]));
    let adopted = new().with_file(".github/baseline.yml", ADOPTED);
    for repo in [new(), adopted] {
        let mut org = FakeOrg::new("whmade").with_repo(repo);
        definition().check(&mut org, &[]);
        let body = |org: &FakeOrg| org.pull_requests("repo")[0].body.clone();
        let with = body(&org);
        let section = format!("{}\n## Diverge\n", comply(&org, 0));
        let without = with.replace(&section, "\n## Diverge\n");
        assert_ne!(with, without);
        let edited = format!("Ours\n\n{without}");
        for (before, after) in [(&without, &with), (&edited, &edited), (&with, &with)] {
            edit(&mut org, before);
            definition().check(&mut org, &[]);
            assert_eq!(body(&org), *after);
        }
    }
}

#[test]
fn a_file_pr_names_the_renamed_check_and_in_a_stack_only_the_one_renaming_it_does() {
    let repo = repo(OWN, ruleset("CI gate", &["news"]));
    let repo = repo.with_file(".github/baseline.yml", ADOPTED);
    let mut org = FakeOrg::new("whmade").with_repo(repo);
    let mut stacked = org.clone();
    let groups = format!("- files: [below.toml, {WORKFLOW}, above.toml]\n");
    let grouped = definition()
        .file("layers/base/synced/below.toml", "")
        .file("layers/base/synced/above.toml", "")
        .file("layers/base/groups.yml", &groups);

    definition().check(&mut org, &[]);
    grouped.check(&mut stacked, &[]);

    assert!(comply(&org, 0).starts_with(SECTION), "{}", comply(&org, 0));
    assert_eq!(stacked.stacks("repo"), [[1, 2, 3]]);
    assert_eq!(
        [0, 1, 2].map(|index| comply(&stacked, index)),
        ["", comply(&org, 0), ""]
    );
}

#[test]
fn a_check_gets_a_new_name_only_if_it_is_certain() {
    let two = format!("{OWN}  lint:\n    runs-on: ubuntu-latest\n");
    let dynamic = format!("{OWN}  lint:\n    name: ${{{{ github.job }}}}\n");
    let one = "jobs:\n  lint: {}\n".to_string();
    let caller = "jobs:\n  ci:\n    uses: ./own.yml\n".to_string();
    let check = ["ci-summary", "news / check"];
    let checks = ["news / check", "news / lint"];
    for (workflow, required, baseline, listed) in [
        (
            two,
            ["news", "lint"],
            check,
            "`lint` and `news` (now `news / check`)",
        ),
        (
            one.clone(),
            ["lint", "ci"],
            check,
            "`lint` (now `news / check`)",
        ),
        (
            dynamic.replace("news", "own"),
            ["own", "ci"],
            check,
            "`own`",
        ),
        // Its workflow may have more jobs than the one that is required.
        (caller, ["ci / lint", "lint"], check, "`ci / lint`"),
        (one, ["lint", "ci"], checks, "`lint`"),
        (OWN.to_string(), ["news", "ci"], checks, "`news`"),
    ] {
        let repo = repo(&workflow, ruleset("CI gate", &required));
        let mut org = FakeOrg::new("whmade").with_repo(repo);
        let standard = ruleset("baseline", &baseline).to_string();
        let definition = definition().file("layers/base/ruleset.json", &standard);

        definition.check(&mut org, &[]);

        let expected = format!("- The ruleset \"CI gate\" requires {listed}.\n");
        assert!(comply(&org, 0).contains(&expected), "{}", comply(&org, 0));
    }
}

#[test]
fn a_ruleset_named_as_the_baselines_is_replaced_and_one_besides_a_current_one_deleted() {
    let definition = definition();
    let mut org = FakeOrg::new("whmade").with_repo(repo(OWN, ruleset("baseline", &["news"])));
    let current = repo(OWN, ruleset("CI gate", &["news"])).with_ruleset(standard());
    let mut applied = FakeOrg::new("whmade").with_repo(current);

    definition.check(&mut org, &[]);
    definition.check(&mut applied, &[]);

    let section = comply(&org, 0).replace("\"baseline\" requires", "\"CI gate\" requires");
    let (steps, sent) = steps(&section);
    let expected = "\nReplace the ruleset \"baseline\" with the baseline's:\n\n\
                    ```sh\ngh api -X PUT repos/whmade/repo/rulesets/1 --input - ```\n";
    assert_eq!(steps, format!("{WHEN}{expected}"));
    assert_eq!(sent, standard());
    // The new name blocks the other PRs already.
    let expected = "\nDo this right before merging this PR, not earlier.\n\n\
                    Delete the ruleset \"CI gate\":\n\n\
                    ```sh\ngh api -X DELETE repos/whmade/repo/rulesets/1\n```\n";
    assert_eq!(comply(&applied, 0), format!("{SECTION}{expected}"));
}

#[test]
fn a_check_the_baseline_requires_under_no_new_name_is_named_without_one() {
    let standard = ruleset("baseline", &["ci-summary"]).to_string();
    let definition = definition().file("layers/base/ruleset.json", &standard);
    let mut org = FakeOrg::new("whmade").with_repo(repo(OWN, ruleset("CI gate", &["news"])));

    definition.check(&mut org, &[]);

    let comply = comply(&org, 0);
    let expected = "requires `news`.\n\nDo this right before merging this PR, not earlier.\n";
    assert!(comply.contains(expected), "{comply}");
}

#[test]
fn the_new_name_blocks_other_prs_only_if_a_ruleset_then_requires_it() {
    let ignoring = "exceptions: [{check: ruleset:required_status_checks, reason: ours}]\n";
    let repo = repo(OWN, ruleset("CI gate", &["news"]));
    let repo = repo.with_file(".github/baseline.yml", &format!("{ADOPTED}{ignoring}"));
    let mut org = FakeOrg::new("whmade").with_repo(repo);

    definition().check(&mut org, &[]);

    let comply = comply(&org, 0);
    assert!(comply.contains("not earlier.\n\nCreate"), "{comply}");

    // By hand, too, the new name blocks nothing more if it is required already.
    let keeping = "{check: 'ruleset:extra:CI gate', reason: ours}";
    let org = excepting(keeping, &[ruleset("CI gate", &["news"]), standard()]);
    let comply = self::comply(&org, 0);
    assert!(comply.contains("not earlier.\n\nChange this"), "{comply}");
}

/// An org after the check of its repo, which has `exceptions` and `rulesets`
/// and whose workflow also reports `lint`.
fn excepting(exceptions: &str, rulesets: &[Value]) -> FakeOrg {
    let file = format!("{ADOPTED}exceptions: [{exceptions}]\n");
    let workflow = format!("{OWN}  lint:\n    runs-on: ubuntu-latest\n");
    let repo = FakeRepo::new("repo").with_file(WORKFLOW, &workflow);
    let repo = repo.with_file(".github/baseline.yml", &file);
    let repo = rulesets.iter().cloned().fold(repo, FakeRepo::with_ruleset);
    let mut org = FakeOrg::new("whmade").with_repo(repo);
    definition().check(&mut org, &[]);
    org
}

/// What the PR of `excepting` says after `WHEN`.
fn excepted(exceptions: &str, rulesets: &[Value]) -> String {
    let org = excepting(exceptions, rulesets);
    let (_, steps) = comply(&org, 0).split_once(WHEN).expect("steps");
    steps.to_string()
}

#[test]
fn a_name_an_exception_keeps_is_to_be_replaced_by_hand() {
    let keeping = "{check: 'ruleset:extra:CI gate', reason: ours}";
    let ignoring = "{check: ruleset:required_status_checks, reason: ours}";
    let listing = "{check: ruleset:required_status_checks, expected: [news], reason: ours}";
    let both =
        "{check: ruleset:required_status_checks, expected: [news, news / check], reason: ours}";
    // No ruleset requires `lint` yet, but the baseline's would.
    let other =
        "{check: ruleset:required_status_checks, expected: [lint, news / check], reason: ours}";
    let [gate, baseline] = ["CI gate", "baseline"].map(|name| ruleset(name, &["news"]));
    let by_hand = "\nChange this by hand:\n\n";
    let outdated = "\nDon't run the command that settings issues give for the ruleset \
                    \"baseline\": it still requires an old name. Close those issues once this PR \
                    is merged; the next check reports what still differs then, with a new \
                    command.\n";
    let in_ruleset = |name| {
        format!(
            "- The ruleset \"{name}\" under Settings > Rules > Rulesets: replace `news` with \
             `news / check`.\n"
        )
    };
    let in_exception = "- The exception for `ruleset:required_status_checks` in \
                        `.github/baseline.yml`, in this PR: ";
    let replace = format!("{in_exception}replace `news` with `news / check`.\n");
    let remove = format!("{in_exception}remove `news`.\n");
    let uncertain = "replace `lint` with its new name, or remove it if it has none";
    let unsure = format!("{in_exception}{uncertain}.\n");
    // Its command keeps the checks, as they are ignored.
    let mut all = baseline.clone();
    all["conditions"]["ref_name"]["include"] = json!(["~ALL"]);
    for (exceptions, ruleset, name, first, last) in [
        (keeping, &gate, "CI gate", "", ""),
        (ignoring, &baseline, "baseline", "", ""),
        (ignoring, &all, "baseline", "", outdated),
        (listing, &baseline, "baseline", &replace, ""),
        // The baseline's ruleset would require the old name again.
        (listing, &gate, "CI gate", &replace, outdated),
        (both, &gate, "CI gate", &remove, outdated),
        (other, &gate, "CI gate", &unsure, outdated),
    ] {
        let steps = excepted(exceptions, slice::from_ref(ruleset));
        let expected = format!("{by_hand}{first}{}{last}", in_ruleset(name));
        assert_eq!(steps, expected, "{exceptions}");
    }

    let steps = excepted(keeping, &[gate, baseline]);
    let command = "\nReplace the ruleset \"baseline\" with the baseline's:\n\n\
                   ```sh\ngh api -X PUT repos/whmade/repo/rulesets/2 ";
    assert!(steps.starts_with(command), "{steps}");
    let expected = format!("\n```\n{by_hand}{}", in_ruleset("CI gate"));
    assert!(steps.ends_with(&expected), "{steps}");
}

#[test]
fn a_pr_that_renames_no_required_check_says_nothing_about_it() {
    let gate = || ruleset("CI gate", &["news"]);
    let with = |key: &str, value: &str| {
        let mut gate = gate();
        gate[key] = json!(value);
        gate
    };
    let job = |line: &str| format!("jobs:\n  news:\n    {line}\n");
    for (workflow, ruleset) in [
        (OWN.to_string(), with("enforcement", "disabled")),
        (OWN.to_string(), with("target", "tag")),
        (OWN.to_string(), ruleset("CI gate", &["lint"])),
        (
            job("uses: ./own.yml"),
            ruleset("CI gate", &["news / check"]),
        ),
        (job("name: News"), gate()),
        (job("name: ${{ github.job }}"), gate()),
        ("name: No jobs\n".to_string(), gate()),
        ("jobs: [\n".to_string(), gate()),
    ] {
        let mut org = FakeOrg::new("whmade").with_repo(repo(&workflow, ruleset));
        definition().check(&mut org, &[]);
        assert_eq!(comply(&org, 0), "", "{workflow}");
    }
    // Another workflow of the same PR reports the old name.
    let mut org = FakeOrg::new("whmade").with_repo(repo(OWN, gate()));
    let other = "layers/base/synced/.github/workflows/other.yml";
    definition().file(other, OWN).check(&mut org, &[]);
    assert_eq!(comply(&org, 0), "");
}

#[test]
fn only_a_ruleset_targeting_the_default_branch_counts() {
    for (include, exclude, counts) in [
        ("~ALL", "refs/heads/old", true),
        ("refs/heads/main", "refs/heads/old", true),
        ("refs/heads/*-maintenance", "refs/heads/old", false),
        ("~ALL", "~DEFAULT_BRANCH", false),
        ("~ALL", "refs/heads/main", false),
    ] {
        let mut gate = ruleset("CI gate", &["news"]);
        gate["conditions"]["ref_name"] = json!({"include": [include], "exclude": [exclude]});
        let mut org = FakeOrg::new("whmade").with_repo(repo(OWN, gate));

        definition().check(&mut org, &[]);

        assert_eq!(comply(&org, 0).starts_with(SECTION), counts, "{include}");
    }
}
