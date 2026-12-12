#[allow(
    dead_code,
    reason = "each test crate uses its own subset of the helpers"
)]
mod common;

use std::collections::BTreeMap;

use baseline::github::fake::{FakeOrg, FakeRepo};
use common::{DefinitionDir, SummaryRow, summary_row};

const BASELINE_FILE: &str = "layers/base/starter/.github/baseline.yml.jinja";
const BASELINE_FILE_TEMPLATE: &str = "layers: [{{ layers | join(\", \") }}]\n";

fn files(entries: &[(&str, &str)]) -> BTreeMap<String, String> {
    entries
        .iter()
        .map(|(path, content)| (path.to_string(), content.to_string()))
        .collect()
}

#[test]
fn an_empty_new_repo_gets_one_bundle_pr_with_every_base_file_and_its_baseline_file() {
    let definition = DefinitionDir::new()
        .file("layers/base/synced/LICENSE", "Apache License\n")
        .file("layers/base/starter/README.md.jinja", "# {{ repo }}\n")
        .file(BASELINE_FILE, BASELINE_FILE_TEMPLATE);
    let mut org = FakeOrg::new("whmade").with_repo(FakeRepo::new("empty"));

    let out = definition.check(&mut org, &[]);

    assert!(
        out.contains("Opened #1: bundle PR \"Adopt the baseline\" with 3 files:"),
        "{out}"
    );
    let prs = org.pull_requests("empty");
    assert_eq!(prs.len(), 1, "{out}");
    assert_eq!(prs[0].title, "Adopt the baseline");
    assert_eq!(prs[0].base, "main");
    assert_ne!(prs[0].head, "main");
    assert_eq!(
        org.pull_request_files("empty", prs[0].number),
        files(&[
            (".github/baseline.yml", "layers: [base]\n"),
            ("LICENSE", "Apache License\n"),
            ("README.md", "# empty\n"),
        ])
    );
    assert_eq!(
        summary_row(&out, "empty"),
        Some(SummaryRow {
            layers: "base".to_string(),
            drift_found: 3,
            newly_reported: 3,
            already_reported: 0,
            ignored_by_exception: 0,
            warnings: 0,
        }),
        "{out}"
    );
}

#[test]
fn a_rust_new_repos_bundle_pr_also_has_the_rust_files_and_declares_both_layers() {
    let definition = DefinitionDir::new()
        .file("layers/base/synced/LICENSE", "Apache License\n")
        .file(BASELINE_FILE, BASELINE_FILE_TEMPLATE)
        .file(
            "layers/rust/starter/rustfmt.toml",
            "reorder_imports = true\n",
        );
    let mut org = FakeOrg::new("whmade")
        .with_repo(FakeRepo::new("rusty").with_file("Cargo.toml", "[package]\n"));

    let out = definition.check(&mut org, &[]);

    let prs = org.pull_requests("rusty");
    assert_eq!(prs.len(), 1, "{out}");
    assert_eq!(
        org.pull_request_files("rusty", prs[0].number),
        files(&[
            (".github/baseline.yml", "layers: [base, rust]\n"),
            ("LICENSE", "Apache License\n"),
            ("rustfmt.toml", "reorder_imports = true\n"),
        ])
    );
}

#[test]
fn the_bundle_pr_body_lists_each_check_id_explains_comply_and_diverge_and_carries_the_marker() {
    let definition = DefinitionDir::new()
        .file("layers/base/synced/LICENSE", "Apache License\n")
        .file("layers/base/starter/README.md", "Hello\n")
        .file(BASELINE_FILE, BASELINE_FILE_TEMPLATE);
    let mut org = FakeOrg::new("whmade")
        .with_repo(FakeRepo::new("mixed").with_file("LICENSE", "MIT License\n"));

    let out = definition.check(&mut org, &[]);

    let prs = org.pull_requests("mixed");
    assert_eq!(prs.len(), 1, "{out}");
    assert_eq!(
        prs[0].body,
        "This PR adopts the org baseline: it adds the files this repo lacks, \
         updates the synced files that differ, and adds `.github/baseline.yml`, \
         which records the repo's layers and exceptions.\n\
         \n\
         Files by check id:\n\
         \n\
         - file:.github/baseline.yml (missing)\n\
         - file:LICENSE (differs)\n\
         - file:README.md (missing)\n\
         \n\
         ## Comply\n\
         \n\
         Merge this PR.\n\
         \n\
         ## Diverge\n\
         \n\
         To keep a file as it is, drop its change from this PR, then add an \
         exception for its check id with your reason to `.github/baseline.yml` \
         in this PR before merging:\n\
         \n\
         ```yaml\n\
         exceptions:\n\
         \x20 - check: file:LICENSE\n\
         \x20   reason: <why this repo differs>\n\
         \x20 - check: file:README.md\n\
         \x20   reason: <why this repo differs>\n\
         ```\n\
         \n\
         <!-- baseline-report bundle\n\
         file:.github/baseline.yml\n\
         file:LICENSE\n\
         file:README.md\n\
         -->\n"
    );
}

#[test]
fn a_second_run_with_the_bundle_pr_open_opens_nothing_and_counts_the_drift_as_already_reported() {
    let definition = DefinitionDir::new()
        .file("layers/base/synced/LICENSE", "Apache License\n")
        .file(BASELINE_FILE, BASELINE_FILE_TEMPLATE);
    let mut org = FakeOrg::new("whmade").with_repo(FakeRepo::new("empty"));
    definition.check(&mut org, &[]);
    let after_first_run = org.clone();

    let out = definition.check(&mut org, &[]);

    assert_eq!(org, after_first_run, "{out}");
    assert!(
        out.contains(
            "Already reported in #1:\n\
             - file:.github/baseline.yml (missing)\n\
             - file:LICENSE (missing)\n"
        ),
        "{out}"
    );
    assert_eq!(
        summary_row(&out, "empty"),
        Some(SummaryRow {
            layers: "base".to_string(),
            drift_found: 2,
            newly_reported: 0,
            already_reported: 2,
            ignored_by_exception: 0,
            warnings: 0,
        }),
        "{out}"
    );
}

#[test]
fn a_bundle_pr_with_only_the_baseline_file_offers_no_diverge() {
    let definition = DefinitionDir::new()
        .file("layers/base/synced/LICENSE", "Apache License\n")
        .file(BASELINE_FILE, BASELINE_FILE_TEMPLATE);
    let mut org = FakeOrg::new("whmade")
        .with_repo(FakeRepo::new("aligned").with_file("LICENSE", "Apache License\n"));

    let out = definition.check(&mut org, &[]);

    let prs = org.pull_requests("aligned");
    assert_eq!(prs.len(), 1, "{out}");
    assert!(!prs[0].body.contains("## Diverge"), "{}", prs[0].body);
}
