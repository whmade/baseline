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

fn row(drift_found: usize, newly_reported: usize, already_reported: usize) -> SummaryRow {
    SummaryRow {
        layers: "base".to_string(),
        drift_found,
        newly_reported,
        already_reported,
        ignored_by_exception: 0,
        warnings: 0,
    }
}

/// An adopted repo whose LICENSE differs and which lacks SECURITY.md.
fn two_drifted_files() -> (DefinitionDir, FakeOrg) {
    let definition = DefinitionDir::new()
        .file("layers/base/synced/LICENSE", "Apache License\n")
        .file("layers/base/synced/SECURITY.md", "Report privately.\n");
    let org =
        FakeOrg::new("whmade").with_repo(adopted("drifted").with_file("LICENSE", "MIT License\n"));
    (definition, org)
}

#[test]
fn an_adopted_repo_gets_one_pr_per_drifted_file() {
    let (definition, mut org) = two_drifted_files();
    let before = org.clone();

    let out = definition.check(&mut org, &[]);

    let [license, security] = org.pull_requests("drifted")[..] else {
        panic!("{out}")
    };
    assert_eq!(license.title, "Update LICENSE to the baseline");
    assert_eq!(license.head, "baseline/file-LICENSE");
    assert_eq!(license.base, "main");
    assert_eq!(
        org.pull_request_files("drifted", license.number),
        files(&[("LICENSE", "Apache License\n")])
    );
    assert_eq!(security.title, "Add SECURITY.md from the baseline");
    assert_eq!(security.head, "baseline/file-SECURITY-md");
    assert_eq!(
        org.pull_request_files("drifted", security.number),
        files(&[("SECURITY.md", "Report privately.\n")])
    );
    assert!(
        out.contains(
            "Opened #1: PR for file:LICENSE (differs)\n\n\
             Opened #2: PR for file:SECURITY.md (missing)\n\n"
        ),
        "{out}"
    );
    assert_eq!(summary_row(&out, "drifted"), Some(row(2, 2, 0)), "{out}");
    assert_eq!(
        org.branch("drifted", "main"),
        before.branch("drifted", "main")
    );
}

#[test]
fn a_file_pr_states_the_drift_and_check_id_and_explains_comply_and_diverge() {
    let (definition, mut org) = two_drifted_files();

    let out = definition.check(&mut org, &[]);

    let [license, security] = org.pull_requests("drifted")[..] else {
        panic!("{out}")
    };
    assert_eq!(
        license.body,
        "`LICENSE` differs from the baseline.\n\
         \n\
         - Check id: `file:LICENSE`\n\
         - Expected: the baseline's version, which this PR writes\n\
         - Actual: another version, as the diff shows\n\
         \n\
         ## Comply\n\
         \n\
         Merge this PR.\n\
         \n\
         ## Diverge\n\
         \n\
         To keep `LICENSE` as it is, drop this PR's change to it, then add \
         this exception with your reason to `.github/baseline.yml` in this PR \
         before merging, under its `exceptions:` key if it already has one:\n\
         \n\
         ```yaml\n\
         exceptions:\n\
         \x20 - check: file:LICENSE\n\
         \x20   reason: <why this repo differs>\n\
         ```\n\
         \n\
         <!-- baseline-report item\n\
         file:LICENSE\n\
         -->\n"
    );
    for expected in [
        "`SECURITY.md` is missing.\n",
        "- Check id: `file:SECURITY.md`\n\
         - Expected: the file this PR adds\n\
         - Actual: none\n",
        "To go without `SECURITY.md`, drop it from this PR, then add",
        "  - check: file:SECURITY.md\n    reason: <why this repo differs>\n",
        "<!-- baseline-report item\nfile:SECURITY.md\n-->\n",
    ] {
        assert!(
            security.body.contains(expected),
            "{expected}\n{}",
            security.body
        );
    }
}

#[test]
fn an_open_file_pr_suppresses_a_new_one_for_its_check_id() {
    let (definition, mut org) = two_drifted_files();
    definition.check(&mut org, &[]);
    let after_first_run = org.clone();

    let out = definition.check(&mut org, &[]);

    assert_eq!(org, after_first_run, "{out}");
    assert!(
        out.contains(
            "Already reported in #1:\n- file:LICENSE (differs)\n\n\
             Already reported in #2:\n- file:SECURITY.md (missing)\n\n"
        ),
        "{out}"
    );
    assert_eq!(summary_row(&out, "drifted"), Some(row(2, 0, 2)), "{out}");
}

#[test]
fn a_closed_file_pr_whose_drift_persists_is_reported_again_from_a_new_branch() {
    let (definition, mut org) = two_drifted_files();
    definition.check(&mut org, &[]);
    let first = org.pull_requests("drifted")[0].clone();
    let first_branch = org.branch("drifted", &first.head).cloned();
    org.close_pull_request("drifted", first.number);

    let out = definition.check(&mut org, &[]);

    let prs = org.pull_requests("drifted");
    let [_, _, again] = prs[..] else {
        panic!("{out}")
    };
    assert_eq!(again.title, first.title);
    assert_eq!(again.body, first.body);
    assert_eq!(again.head, "baseline/file-LICENSE-2");
    assert_eq!(
        org.pull_request_files("drifted", again.number),
        files(&[("LICENSE", "Apache License\n")])
    );
    assert_eq!(org.branch("drifted", &first.head).cloned(), first_branch);
    assert_eq!(summary_row(&out, "drifted"), Some(row(2, 1, 1)), "{out}");
}

/// Prescribes two settings that differ on a fresh repo.
fn wiki_and_projects_off() -> DefinitionDir {
    DefinitionDir::new().file(
        "layers/base/settings.yml",
        "has_wiki: false\nhas_projects: false\n",
    )
}

#[test]
fn an_adopted_repo_gets_one_issue_per_drifted_setting() {
    let definition = wiki_and_projects_off();
    let mut org = FakeOrg::new("whmade").with_repo(adopted("drifted"));
    let settings = org.settings("drifted").clone();

    let out = definition.check(&mut org, &[]);

    let [wiki, projects] = org.issues("drifted") else {
        panic!("{out}")
    };
    assert_eq!(wiki.title, "Set has_wiki to false");
    assert!(wiki.open);
    assert_eq!(
        wiki.body,
        "This setting of whmade/drifted differs from the baseline. Either \
         comply by changing it, or diverge by declaring an exception with the \
         reason this repo differs. Once this issue is closed, the next check \
         reports the setting again if it still differs.\n\
         \n\
         ### `setting:has_wiki`\n\
         \n\
         Expected `false`, actual `true`.\n\
         \n\
         Comply in the GitHub UI under Settings > General > Features > \"Wikis\", or run:\n\
         \n\
         ```sh\n\
         gh api -X PATCH repos/whmade/drifted -F has_wiki=false\n\
         ```\n\
         \n\
         Diverge by adding this exception to `.github/baseline.yml`:\n\
         \n\
         ```yaml\n\
         exceptions:\n\
         \x20 - check: setting:has_wiki\n\
         \x20   expected: true\n\
         \x20   reason: <why this repo differs>\n\
         ```\n\
         \n\
         <!-- baseline-report item\n\
         setting:has_wiki\n\
         -->\n"
    );
    assert_eq!(projects.title, "Set has_projects to false");
    for expected in [
        "\n### `setting:has_projects`\n\nExpected `false`, actual `true`.\n",
        "\ngh api -X PATCH repos/whmade/drifted -F has_projects=false\n",
        "  - check: setting:has_projects\n    expected: true\n",
        "\n<!-- baseline-report item\nsetting:has_projects\n-->\n",
    ] {
        assert!(
            projects.body.contains(expected),
            "{expected}\n{}",
            projects.body
        );
    }
    assert!(
        out.contains(
            "Opened #1: issue for setting:has_wiki (expected false, actual true)\n\n\
             Opened #2: issue for setting:has_projects (expected false, actual true)\n\n"
        ),
        "{out}"
    );
    assert_eq!(summary_row(&out, "drifted"), Some(row(2, 2, 0)), "{out}");
    assert_eq!(org.settings("drifted"), &settings);
}

#[test]
fn an_open_setting_issue_suppresses_a_new_one_but_a_closed_one_is_reported_again() {
    let definition = wiki_and_projects_off();
    let mut org = FakeOrg::new("whmade").with_repo(adopted("drifted"));
    definition.check(&mut org, &[]);
    org.close_issue("drifted", 1);

    let out = definition.check(&mut org, &[]);

    let [closed, open, again] = org.issues("drifted") else {
        panic!("{out}")
    };
    assert!(!closed.open);
    assert!(open.open);
    assert!(again.open);
    assert_eq!(again.title, closed.title);
    assert_eq!(again.body, closed.body);
    assert!(
        out.contains(
            "Already reported in #2:\n\
             - setting:has_projects (expected false, actual true)\n\n\
             Opened #3: issue for setting:has_wiki (expected false, actual true)\n"
        ),
        "{out}"
    );
    assert_eq!(summary_row(&out, "drifted"), Some(row(2, 1, 1)), "{out}");
}
