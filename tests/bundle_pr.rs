#[allow(
    dead_code,
    reason = "each test crate uses its own subset of the helpers"
)]
mod common;

use std::collections::BTreeMap;
use std::path::Path;

use baseline::github::fake::{FakeOrg, FakeRepo};
use common::{DefinitionDir, SummaryRow, run_check, summary_row};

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
fn the_real_base_layer_gives_a_new_repo_a_baseline_file_declaring_its_layers() {
    let mut org = FakeOrg::new("whmade")
        .with_release("baseline", "v1.0.0")
        .with_repo(FakeRepo::new("empty"));

    let definition = Path::new(env!("CARGO_MANIFEST_DIR"));
    let (result, out) = run_check(definition, &mut org, &[]);

    result.expect("check succeeds");
    let prs = org.pull_requests("empty");
    assert_eq!(prs.len(), 1, "{out}");
    let files = org.pull_request_files("empty", prs[0].number);
    assert_eq!(
        files.get(".github/baseline.yml").map(String::as_str),
        Some("release: v1.0.0\nlayers: [base]\n")
    );
}

#[test]
fn a_definition_checked_out_with_crlf_line_endings_gives_repos_lf_files() {
    let definition = DefinitionDir::new()
        .file(
            "layers/base/synced/LICENSE",
            "Apache License\r\nVersion 2.0\r\n",
        )
        .file(BASELINE_FILE, &BASELINE_FILE_TEMPLATE.replace('\n', "\r\n"));
    let mut org = FakeOrg::new("whmade").with_repo(FakeRepo::new("empty"));

    let out = definition.check(&mut org, &[]);

    let prs = org.pull_requests("empty");
    assert_eq!(prs.len(), 1, "{out}");
    assert_eq!(
        org.pull_request_files("empty", prs[0].number),
        files(&[
            ("LICENSE", "Apache License\nVersion 2.0\n"),
            (".github/baseline.yml", "layers: [base]\n"),
        ])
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

#[test]
fn drift_the_open_bundle_pr_lacks_waits_for_it_instead_of_getting_a_second_bundle() {
    let definition_before = DefinitionDir::new()
        .file("layers/base/synced/LICENSE", "Apache License\n")
        .file(BASELINE_FILE, BASELINE_FILE_TEMPLATE);
    let definition_after = DefinitionDir::new()
        .file("layers/base/synced/LICENSE", "Apache License\n")
        .file("layers/base/synced/SECURITY.md", "Report privately.\n")
        .file(BASELINE_FILE, BASELINE_FILE_TEMPLATE);
    let mut org = FakeOrg::new("whmade").with_repo(FakeRepo::new("empty"));
    definition_before.check(&mut org, &[]);
    let after_first_run = org.clone();

    let out = definition_after.check(&mut org, &[]);

    assert_eq!(org, after_first_run, "{out}");
    assert!(
        out.contains("Waits for #1 to be merged or closed:\n- file:SECURITY.md (missing)\n"),
        "{out}"
    );
    assert_eq!(
        summary_row(&out, "empty"),
        Some(SummaryRow {
            layers: "base".to_string(),
            drift_found: 3,
            newly_reported: 0,
            already_reported: 2,
            ignored_by_exception: 0,
            warnings: 0,
        }),
        "{out}"
    );
}

#[test]
fn drift_that_waited_goes_into_the_next_bundle_pr_after_the_open_one_is_closed() {
    let definition_before = DefinitionDir::new()
        .file("layers/base/synced/LICENSE", "Apache License\n")
        .file(BASELINE_FILE, BASELINE_FILE_TEMPLATE);
    let definition_after = DefinitionDir::new()
        .file("layers/base/synced/LICENSE", "Apache License\n")
        .file("layers/base/synced/SECURITY.md", "Report privately.\n")
        .file(BASELINE_FILE, BASELINE_FILE_TEMPLATE);
    let mut org = FakeOrg::new("whmade").with_repo(FakeRepo::new("empty"));
    definition_before.check(&mut org, &[]);
    definition_after.check(&mut org, &[]);
    org.close_pull_request("empty", 1);

    let out = definition_after.check(&mut org, &[]);

    let prs = org.pull_requests("empty");
    assert_eq!(prs.len(), 2, "{out}");
    assert_eq!(
        org.pull_request_files("empty", prs[1].number),
        files(&[
            (".github/baseline.yml", "layers: [base]\n"),
            ("LICENSE", "Apache License\n"),
            ("SECURITY.md", "Report privately.\n"),
        ])
    );
}

#[test]
fn after_the_bundle_pr_is_closed_unmerged_the_next_run_opens_a_new_one() {
    let definition = DefinitionDir::new()
        .file("layers/base/synced/LICENSE", "Apache License\n")
        .file(BASELINE_FILE, BASELINE_FILE_TEMPLATE);
    let mut org = FakeOrg::new("whmade").with_repo(FakeRepo::new("empty"));
    definition.check(&mut org, &[]);
    let first = org.pull_requests("empty")[0].clone();
    let first_branch = org.branch("empty", &first.head).cloned();
    org.close_pull_request("empty", first.number);

    let out = definition.check(&mut org, &[]);

    let prs = org.pull_requests("empty");
    assert_eq!(prs.len(), 2, "{out}");
    let second = prs[1];
    let second_number = second.number;
    assert_ne!(second.head, first.head);
    assert_eq!(second.body, first.body);
    assert_eq!(
        org.pull_request_files("empty", second.number),
        files(&[
            (".github/baseline.yml", "layers: [base]\n"),
            ("LICENSE", "Apache License\n"),
        ])
    );
    assert_eq!(org.branch("empty", &first.head).cloned(), first_branch);
    assert_eq!(
        summary_row(&out, "empty").map(|row| (row.newly_reported, row.already_reported)),
        Some((2, 0)),
        "{out}"
    );

    org.close_pull_request("empty", second_number);
    let out = definition.check(&mut org, &[]);

    let heads: Vec<_> = org
        .pull_requests("empty")
        .iter()
        .map(|pr| pr.head.clone())
        .collect();
    assert_eq!(
        heads,
        ["baseline/adopt", "baseline/adopt-2", "baseline/adopt-3"],
        "{out}"
    );
}

#[test]
fn opening_the_bundle_pr_leaves_the_default_branch_and_other_branches_untouched() {
    let definition = DefinitionDir::new()
        .file("layers/base/synced/LICENSE", "Apache License\n")
        .file(BASELINE_FILE, BASELINE_FILE_TEMPLATE);
    let mut org = FakeOrg::new("whmade").with_repo(
        FakeRepo::new("busy")
            .with_file("LICENSE", "MIT License\n")
            .with_branch("baseline/adopt", &[("notes.md", "mine\n")])
            .with_branch("feature", &[("LICENSE", "MIT License, v2\n")]),
    );
    let before = org.clone();

    let out = definition.check(&mut org, &[]);

    let prs = org.pull_requests("busy");
    assert_eq!(prs.len(), 1, "{out}");
    assert_eq!(prs[0].head, "baseline/adopt-2");
    for branch in ["main", "baseline/adopt", "feature"] {
        assert_eq!(
            org.branch("busy", branch),
            before.branch("busy", branch),
            "{branch}"
        );
    }
}
