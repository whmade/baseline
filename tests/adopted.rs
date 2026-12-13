#[allow(
    dead_code,
    reason = "each test crate uses its own subset of the helpers"
)]
mod common;

use std::collections::BTreeMap;

use baseline::github::fake::{FakeOrg, FakeRepo};
use baseline::github::{GitHub, Setting};
use common::{DefinitionDir, SummaryRow, summary_row};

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
fn a_pr_that_fails_to_open_after_its_branch_was_created_names_the_branch() {
    let definition = DefinitionDir::new().file("layers/base/synced/LICENSE", "Apache License\n");
    for (repo, branch) in [
        (adopted("drifted"), "baseline/file-LICENSE"),
        (FakeRepo::new("drifted"), "baseline/adopt"),
    ] {
        let repo = repo.failing_pull_requests_after(0, "502 Bad Gateway");
        let mut org = FakeOrg::new("whmade").with_repo(repo);

        let error = definition.check_error(&mut org, &[]);

        assert_eq!(
            error,
            format!(
                "checking whmade/drifted: created the branch `{branch}`, but opening its PR \
                 failed; delete the branch: 502 Bad Gateway"
            )
        );
        assert!(org.branch("drifted", branch).is_some());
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
         Diverge by adding this exception with your reason to \
         `.github/baseline.yml`, under its `exceptions:` key if it already \
         has one:\n\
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

/// The check id in the `item` marker that ends a report's body.
fn item_check_id(body: &str) -> &str {
    let (_, marker) = body
        .rsplit_once("<!-- baseline-report item\n")
        .expect("an item marker");
    marker
        .strip_suffix("\n-->\n")
        .expect("the marker ends the body")
}

#[test]
fn an_adopted_repo_with_two_drifted_files_and_settings_gets_one_report_per_check_id() {
    let (file_definition, mut org) = two_drifted_files();
    let definition = file_definition.file(
        "layers/base/settings.yml",
        "has_wiki: false\nhas_projects: false\n",
    );

    let out = definition.check(&mut org, &[]);

    let prs = org.pull_requests("drifted");
    let pr_ids: Vec<&str> = prs.iter().map(|pr| item_check_id(&pr.body)).collect();
    assert_eq!(pr_ids, ["file:LICENSE", "file:SECURITY.md"], "{out}");
    let issues = org.issues("drifted");
    let issue_ids: Vec<&str> = issues
        .iter()
        .map(|issue| item_check_id(&issue.body))
        .collect();
    assert_eq!(
        issue_ids,
        ["setting:has_wiki", "setting:has_projects"],
        "{out}"
    );
    assert_eq!(summary_row(&out, "drifted"), Some(row(4, 4, 0)), "{out}");
}

#[test]
fn an_adopted_repo_without_drift_gets_nothing() {
    let definition = wiki_and_projects_off().file("layers/base/synced/LICENSE", "Apache License\n");
    let mut org = FakeOrg::new("whmade").with_repo(
        adopted("tidy")
            .with_file("LICENSE", "Apache License\n")
            .with_setting(Setting::HasWiki, false)
            .with_setting(Setting::HasProjects, false),
    );
    let before = org.clone();

    let out = definition.check(&mut org, &[]);

    assert_eq!(org, before, "{out}");
    assert!(
        out.contains("## whmade/tidy\n\nAdopted repo, layers: base\n\n## Summary\n"),
        "{out}"
    );
    assert_eq!(summary_row(&out, "tidy"), Some(row(0, 0, 0)), "{out}");
}

#[test]
fn reports_the_check_did_not_open_neither_hide_drift_nor_change() {
    let definition = wiki_and_projects_off().file("layers/base/synced/LICENSE", "Apache License\n");
    let mut org = FakeOrg::new("whmade").with_repo(
        adopted("busy")
            .with_branch("baseline/file-LICENSE", &[("LICENSE", "MIT License, v2\n")])
            .with_pull_request(
                "baseline/file-LICENSE",
                "Update LICENSE to the baseline",
                "Mine, about `file:LICENSE`.",
            )
            .with_issue("Set has_wiki to false", "Mine, about `setting:has_wiki`."),
    );
    let before = org.clone();

    let out = definition.check(&mut org, &[]);

    let repo = &org.list_repos().expect("repos")[0];
    let open_prs = org.list_open_pull_requests(repo).expect("open PRs");
    let [mine, license] = &open_prs[..] else {
        panic!("{out}")
    };
    assert_eq!(mine, before.pull_requests("busy")[0]);
    assert_eq!(license.head, "baseline/file-LICENSE-2");
    assert_eq!(item_check_id(&license.body), "file:LICENSE");
    let branch = "baseline/file-LICENSE";
    assert_eq!(org.branch("busy", branch), before.branch("busy", branch));
    let [mine, wiki, projects] = org.issues("busy") else {
        panic!("{out}")
    };
    assert_eq!(mine, &before.issues("busy")[0]);
    assert_eq!(item_check_id(&wiki.body), "setting:has_wiki");
    assert_eq!(item_check_id(&projects.body), "setting:has_projects");
    assert_eq!(summary_row(&out, "busy"), Some(row(3, 3, 0)), "{out}");
}

#[test]
fn a_setting_the_open_bundle_issue_lists_is_not_reported_again_once_adopted() {
    let definition = wiki_and_projects_off();
    let mut org = FakeOrg::new("whmade").with_repo(adopted("grown").with_issue(
        "Adopt the baseline settings",
        "<!-- baseline-report bundle\nsetting:has_wiki\n-->\n",
    ));

    let out = definition.check(&mut org, &[]);

    let [_, projects] = org.issues("grown") else {
        panic!("{out}")
    };
    assert_eq!(item_check_id(&projects.body), "setting:has_projects");
    assert!(
        out.contains("Already reported in #1:\n- setting:has_wiki (expected false, actual true)\n"),
        "{out}"
    );
    assert_eq!(summary_row(&out, "grown"), Some(row(2, 1, 1)), "{out}");
}
