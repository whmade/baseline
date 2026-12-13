#[allow(
    dead_code,
    reason = "each test crate uses its own subset of the helpers"
)]
mod common;

use std::collections::BTreeMap;
use std::path::Path;

use baseline::github::fake::{FakeOrg, FakeRepo};
use common::{DefinitionDir, SummaryRow, run_check, summary_row};

fn files(entries: &[(&str, &str)]) -> BTreeMap<String, String> {
    entries
        .iter()
        .map(|(path, content)| (path.to_string(), content.to_string()))
        .collect()
}

/// A repo whose default branch has a baseline file.
fn adopted(name: &str) -> FakeRepo {
    FakeRepo::new(name).with_file(".github/baseline.yml", "release: v1.0.0\nlayers: [base]\n")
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

#[test]
fn the_base_layer_retires_the_leftovers_the_spec_names() {
    let mut org = FakeOrg::new("whmade")
        .with_release("baseline", "v1.0.0")
        .with_repo(
            adopted("leftovers")
                .with_file(
                    ".github/workflows/delete-merged-branches.yml",
                    "on: delete\n",
                )
                .with_file(
                    ".github/workflows/dependabot-auto-merge.yml",
                    "on: pull_request\n",
                )
                .with_file("renovate.json", "{}\n")
                .with_file("LICENSE.txt", " Apache License"),
        );
    let definition = Path::new(env!("CARGO_MANIFEST_DIR"));

    let (result, out) = run_check(definition, &mut org, &["--dry-run"]);

    result.expect("check succeeds");
    for expected in [
        "Would open PR for file:.github/workflows/delete-merged-branches.yml (retired)\n",
        "Would open PR for file:.github/workflows/dependabot-auto-merge.yml (retired)\n",
        "Would open PR for file:LICENSE.txt (retired) and file:LICENSE (missing)\n",
        "Would open PR for file:renovate.json (retired)\n",
    ] {
        assert!(out.contains(expected), "{expected}\n{out}");
    }
}

/// Retires `LICENSE.txt` in favour of the synced `LICENSE`.
fn license_renamed() -> DefinitionDir {
    DefinitionDir::new()
        .file("layers/base/synced/LICENSE", "Apache License\n")
        .file(
            "layers/base/retired.yml",
            "- path: LICENSE.txt\n  replaced_by: LICENSE\n",
        )
}

#[test]
fn a_retired_file_whose_replacement_is_missing_gets_one_pr_adding_it_and_deleting_the_old() {
    let definition = license_renamed();
    let mut org = FakeOrg::new("whmade")
        .with_repo(adopted("old").with_file("LICENSE.txt", " Apache License"));

    let out = definition.check(&mut org, &[]);

    let [pr] = org.pull_requests("old")[..] else {
        panic!("{out}")
    };
    assert_eq!(
        pr.title,
        "Replace LICENSE.txt with LICENSE from the baseline"
    );
    assert_eq!(pr.head, "baseline/file-LICENSE-txt");
    assert_eq!(
        org.pull_request_files("old", pr.number),
        files(&[("LICENSE", "Apache License\n")])
    );
    assert_eq!(
        org.pull_request_deletions("old", pr.number),
        ["LICENSE.txt"]
    );
    assert_eq!(
        pr.body,
        "`LICENSE.txt` is retired from the baseline and replaced by `LICENSE`.\n\
         \n\
         - Check ids: `file:LICENSE.txt`, `file:LICENSE`\n\
         - Expected: the replacement this PR adds, and no retired file\n\
         - Actual: the retired file this PR deletes, and no replacement\n\
         \n\
         ## Comply\n\
         \n\
         Merge this PR.\n\
         \n\
         ## Diverge\n\
         \n\
         To keep `LICENSE.txt` instead of `LICENSE`, drop this PR's changes, \
         then add this exception with your reason to `.github/baseline.yml` \
         in this PR before merging, under its `exceptions:` key if it already \
         has one:\n\
         \n\
         ```yaml\n\
         exceptions:\n\
         \x20 - check: file:LICENSE\n\
         \x20   reason: <why this repo differs>\n\
         ```\n\
         \n\
         <!-- baseline-report item\n\
         file:LICENSE.txt\n\
         file:LICENSE\n\
         -->\n"
    );
    assert!(
        out.contains("Opened #1: PR for file:LICENSE.txt (retired) and file:LICENSE (missing)\n"),
        "{out}"
    );
    assert_eq!(summary_row(&out, "old"), Some(row(2, 2)), "{out}");
}

#[test]
fn an_open_rename_pr_covers_both_files() {
    let definition = license_renamed();
    let mut org = FakeOrg::new("whmade")
        .with_repo(adopted("old").with_file("LICENSE.txt", " Apache License"));
    definition.check(&mut org, &[]);
    let after_first_run = org.clone();

    let out = definition.check(&mut org, &[]);

    assert_eq!(org, after_first_run, "{out}");
}

#[test]
fn an_exception_for_the_replacement_keeps_the_retired_file() {
    let definition = license_renamed();
    let file = "release: v1.0.0\nlayers: [base]\n\
                exceptions:\n\
                \x20 - check: file:LICENSE\n\
                \x20   reason: MIT, matching the Claude plugin ecosystem\n";
    let mut org = FakeOrg::new("whmade").with_repo(
        adopted("mit")
            .with_file(".github/baseline.yml", file)
            .with_file("LICENSE.txt", "MIT License\n"),
    );
    let before = org.clone();

    let out = definition.check(&mut org, &[]);

    assert_eq!(org, before, "{out}");
    assert!(out.contains("- file:LICENSE.txt (retired)\n"), "{out}");
}

#[test]
fn a_retired_file_whose_replacement_exists_gets_deleted_on_its_own() {
    let definition = license_renamed();
    let mut org = FakeOrg::new("whmade").with_repo(
        adopted("both")
            .with_file("LICENSE", "MIT License\n")
            .with_file("LICENSE.txt", " Apache License"),
    );

    let out = definition.check(&mut org, &[]);

    let [update, delete] = org.pull_requests("both")[..] else {
        panic!("{out}")
    };
    assert_eq!(update.title, "Update LICENSE to the baseline");
    assert_eq!(
        delete.title,
        "Delete LICENSE.txt, retired from the baseline"
    );
    assert!(org.pull_request_files("both", delete.number).is_empty());
    assert_eq!(
        org.pull_request_deletions("both", delete.number),
        ["LICENSE.txt"]
    );
}

#[test]
fn an_ignore_exception_keeps_a_retired_file() {
    let definition = renovate_retired();
    let file = "release: v1.0.0\nlayers: [base]\n\
                exceptions:\n\
                \x20 - check: file:renovate.json\n\
                \x20   reason: Renovate also updates the Nix flake\n";
    let repo = FakeRepo::new("old")
        .with_file(".github/baseline.yml", file)
        .with_file("renovate.json", "{}\n");
    let mut org = FakeOrg::new("whmade").with_repo(repo);
    let before = org.clone();

    let out = definition.check(&mut org, &[]);

    assert_eq!(org, before, "{out}");
    let ignored = SummaryRow {
        ignored_by_exception: 1,
        ..row(0, 0)
    };
    assert_eq!(summary_row(&out, "old"), Some(ignored), "{out}");
}

#[test]
fn ignoring_only_the_old_file_of_a_rename_still_proposes_the_new_one() {
    let definition = license_renamed();
    let file = "release: v1.0.0\nlayers: [base]\n\
                exceptions:\n\
                \x20 - check: file:LICENSE.txt\n\
                \x20   reason: Holds the third party notices\n";
    let repo = FakeRepo::new("old")
        .with_file(".github/baseline.yml", file)
        .with_file("LICENSE.txt", " Apache License");
    let mut org = FakeOrg::new("whmade").with_repo(repo);

    let out = definition.check(&mut org, &[]);

    let [pr] = org.pull_requests("old")[..] else {
        panic!("{out}")
    };
    assert_eq!(pr.title, "Add LICENSE from the baseline");
    assert_eq!(
        org.pull_request_files("old", pr.number),
        files(&[("LICENSE", "Apache License\n")])
    );
    assert!(org.pull_request_deletions("old", pr.number).is_empty());
    let reported = SummaryRow {
        ignored_by_exception: 1,
        ..row(1, 1)
    };
    assert_eq!(summary_row(&out, "old"), Some(reported), "{out}");
}
