#[allow(
    dead_code,
    reason = "each test crate uses its own subset of the helpers"
)]
mod common;

use std::collections::BTreeMap;

use baseline::github::fake::{FakeOrg, FakeRepo};
use common::{DefinitionDir, SummaryRow, summary_row};

fn files(entries: &[(&str, &str)]) -> BTreeMap<String, String> {
    entries
        .iter()
        .map(|(path, content)| (path.to_string(), content.to_string()))
        .collect()
}

/// A repo whose default branch has a baseline file.
fn adopted(name: &str) -> FakeRepo {
    FakeRepo::new(name).with_file(".github/baseline.yml", "layers: [base]\n")
}

fn row(drift_found: usize, newly_reported: usize) -> SummaryRow {
    SummaryRow {
        layers: "base".to_string(),
        drift_found,
        newly_reported,
        already_reported: 0,
        ignored_by_exception: 0,
        warnings: 0,
    }
}

/// Retires `renovate.json`.
fn renovate_retired() -> DefinitionDir {
    DefinitionDir::new().file("layers/base/retired.yml", "- path: renovate.json\n")
}

#[test]
fn an_adopted_repo_with_a_retired_file_gets_one_pr_deleting_it() {
    let definition = renovate_retired();
    let mut org =
        FakeOrg::new("whmade").with_repo(adopted("old").with_file("renovate.json", "{}\n"));
    let before = org.clone();

    let out = definition.check(&mut org, &[]);

    let [pr] = org.pull_requests("old")[..] else {
        panic!("{out}")
    };
    assert_eq!(pr.title, "Delete renovate.json, retired from the baseline");
    assert_eq!(pr.head, "baseline/file-renovate-json");
    assert!(org.pull_request_files("old", pr.number).is_empty());
    assert_eq!(
        org.pull_request_deletions("old", pr.number),
        ["renovate.json"]
    );
    assert_eq!(
        pr.body,
        "`renovate.json` is retired from the baseline and must not exist.\n\
         \n\
         - Check id: `file:renovate.json`\n\
         - Expected: none\n\
         - Actual: the file this PR deletes\n\
         \n\
         ## Comply\n\
         \n\
         Merge this PR.\n\
         \n\
         ## Diverge\n\
         \n\
         To keep `renovate.json`, drop its deletion from this PR, then add \
         this exception with your reason to `.github/baseline.yml` in this PR \
         before merging, under its `exceptions:` key if it already has one:\n\
         \n\
         ```yaml\n\
         exceptions:\n\
         \x20 - check: file:renovate.json\n\
         \x20   reason: <why this repo differs>\n\
         ```\n\
         \n\
         <!-- baseline-report item\n\
         file:renovate.json\n\
         -->\n"
    );
    assert!(
        out.contains("Opened #1: PR for file:renovate.json (retired)\n"),
        "{out}"
    );
    assert_eq!(summary_row(&out, "old"), Some(row(1, 1)), "{out}");
    assert_eq!(org.branch("old", "main"), before.branch("old", "main"));
}

#[test]
fn a_new_repos_bundle_pr_deletes_the_retired_files_on_its_default_branch() {
    let definition = renovate_retired().file("layers/base/synced/LICENSE", "Apache License\n");
    let mut org =
        FakeOrg::new("whmade").with_repo(FakeRepo::new("fresh").with_file("renovate.json", "{}\n"));

    let out = definition.check(&mut org, &[]);

    let [bundle] = org.pull_requests("fresh")[..] else {
        panic!("{out}")
    };
    assert_eq!(
        org.pull_request_files("fresh", bundle.number),
        files(&[("LICENSE", "Apache License\n")])
    );
    assert_eq!(
        org.pull_request_deletions("fresh", bundle.number),
        ["renovate.json"]
    );
    for expected in [
        "it adds the files this repo lacks, updates the synced files that \
         differ, deletes the files the baseline retired, and adds",
        "\n- file:LICENSE (missing)\n- file:renovate.json (retired)\n",
        "\n  - check: file:renovate.json\n    reason: <why this repo differs>\n",
        "\nfile:LICENSE\nfile:renovate.json\n-->\n",
    ] {
        assert!(
            bundle.body.contains(expected),
            "{expected}\n{}",
            bundle.body
        );
    }
    assert!(
        out.contains(
            "Opened #1: bundle PR \"Adopt the baseline\" with 2 files:\n\
             - file:LICENSE (missing)\n\
             - file:renovate.json (retired)\n"
        ),
        "{out}"
    );
    assert_eq!(summary_row(&out, "fresh"), Some(row(2, 2)), "{out}");
}

#[test]
fn a_repo_without_retired_files_gets_nothing_for_them() {
    let definition = renovate_retired();
    let mut org = FakeOrg::new("whmade").with_repo(adopted("clean"));
    let before = org.clone();

    let out = definition.check(&mut org, &[]);

    assert_eq!(org, before, "{out}");
    assert_eq!(summary_row(&out, "clean"), Some(row(0, 0)), "{out}");
}
