#[allow(
    dead_code,
    reason = "each test crate uses its own subset of the helpers"
)]
mod common;

use std::path::Path;

use baseline::github::fake::{FakeOrg, FakeRepo};
use common::{DefinitionDir, SummaryRow, run_check, summary_row};

const CONFIG: &str = "changelogging.toml";
const CHECK: &str = ".github/workflows/news-fragment-check.yml";
const COMMENT: &str = ".github/workflows/post-pr-comment.yml";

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

/// One group of three synced files, declared in another order than their
/// paths sort.
fn news_group() -> DefinitionDir {
    DefinitionDir::new()
        .file(&format!("layers/base/synced/{CONFIG}"), "config\n")
        .file(&format!("layers/base/synced/{CHECK}"), "check\n")
        .file(&format!("layers/base/synced/{COMMENT}"), "comment\n")
        .file(
            "layers/base/groups.yml",
            &format!("- files: [{CONFIG}, {CHECK}, {COMMENT}]\n"),
        )
}

#[test]
fn a_dry_run_shows_one_stack_for_the_drifted_files_of_a_group_in_the_groups_order() {
    let definition = news_group();
    let mut org = FakeOrg::new("whmade").with_repo(adopted("drifted").with_file(CHECK, "old\n"));
    let before = org.clone();

    let out = definition.check(&mut org, &["--dry-run"]);

    assert_eq!(org, before, "{out}");
    assert!(
        out.contains(&format!(
            "Would open stack of 3 PRs:\n\
             - file:{CONFIG} (missing)\n\
             - file:{CHECK} (differs)\n\
             - file:{COMMENT} (missing)\n\n"
        )),
        "{out}"
    );
    assert_eq!(summary_row(&out, "drifted"), Some(row(3, 3)), "{out}");
}

#[test]
fn a_rename_into_a_group_stacks_at_its_replacements_place_after_the_plain_prs() {
    let definition = news_group()
        .file("layers/base/synced/LICENSE", "Apache License\n")
        .file(
            "layers/base/retired.yml",
            &format!("- path: old.toml\n  replaced_by: {CONFIG}\n"),
        );
    let mut org = FakeOrg::new("whmade").with_repo(
        adopted("renamed")
            .with_file("old.toml", "config\n")
            .with_file(CHECK, "check\n"),
    );

    let out = definition.check(&mut org, &["--dry-run"]);

    assert!(
        out.contains(&format!(
            "Would open stack of 2 PRs:\n\
             - file:old.toml (retired) and file:{CONFIG} (missing)\n\
             - file:{COMMENT} (missing)\n\n"
        )),
        "{out}"
    );
    assert!(
        out.contains("Would open PR for file:LICENSE (missing)\n\nWould open stack"),
        "{out}"
    );
}

#[test]
fn a_group_file_a_later_layer_makes_a_starter_fails_the_run() {
    let definition = news_group().file(&format!("layers/rust/starter/{CHECK}"), "own\n");
    let mut org = FakeOrg::new("whmade").with_repo(FakeRepo::new("both").with_file(
        ".github/baseline.yml",
        "release: v1.0.0\nlayers: [base, rust]\n",
    ));

    let error = definition.check_error(&mut org, &[]);

    assert!(
        error.contains(&format!(
            "layer base groups {CHECK}, which layer rust makes a starter"
        )),
        "{error}"
    );
}

#[test]
fn a_group_naming_a_file_its_layer_does_not_sync_fails_the_run() {
    let definition = DefinitionDir::new()
        .file("layers/base/synced/LICENSE", "Apache License\n")
        .file(
            "layers/base/caller/.github/workflows/news.yml",
            "jobs: {}\n",
        )
        .file("layers/base/starter/README.md", "# Readme\n")
        .file(
            "layers/base/groups.yml",
            "- files: [LICENSE, .github/workflows/news.yml, README.md]\n",
        );
    let mut org = FakeOrg::new("whmade").with_repo(adopted("any"));

    let error = definition.check_error(&mut org, &[]);

    assert!(
        error.contains("groups.yml names README.md, which layer base doesn't sync"),
        "{error}"
    );
}

#[test]
fn a_group_with_an_unknown_key_fails_the_run() {
    let definition = DefinitionDir::new()
        .file("layers/base/synced/LICENSE", "Apache License\n")
        .file("layers/base/groups.yml", "- file: [LICENSE]\n");
    let mut org = FakeOrg::new("whmade").with_repo(adopted("any"));

    let error = definition.check_error(&mut org, &[]);

    assert!(error.contains("unknown field `file`"), "{error}");
}

#[test]
fn a_file_in_two_groups_fails_the_run() {
    let definition = DefinitionDir::new()
        .file("layers/base/synced/LICENSE", "Apache License\n")
        .file(
            "layers/base/groups.yml",
            "- files: [LICENSE]\n- files: [LICENSE]\n",
        );
    let mut org = FakeOrg::new("whmade").with_repo(adopted("any"));

    let error = definition.check_error(&mut org, &[]);

    assert!(error.contains("groups.yml names LICENSE twice"), "{error}");
}

#[test]
fn only_the_drifted_files_of_a_group_stack_still_in_the_groups_order() {
    let definition = news_group();
    let mut org = FakeOrg::new("whmade").with_repo(adopted("drifted").with_file(CHECK, "check\n"));

    let out = definition.check(&mut org, &["--dry-run"]);

    assert!(
        out.contains(&format!(
            "Would open stack of 2 PRs:\n\
             - file:{CONFIG} (missing)\n\
             - file:{COMMENT} (missing)\n\n"
        )),
        "{out}"
    );
    assert!(!out.contains(CHECK), "{out}");
    assert_eq!(summary_row(&out, "drifted"), Some(row(2, 2)), "{out}");
}

#[test]
fn the_only_drifted_file_of_a_group_gets_a_plain_pr() {
    let definition = news_group();
    let mut org = FakeOrg::new("whmade").with_repo(
        adopted("drifted")
            .with_file(CHECK, "check\n")
            .with_file(COMMENT, "comment\n"),
    );

    let out = definition.check(&mut org, &["--dry-run"]);

    assert!(
        out.contains(&format!("Would open PR for file:{CONFIG} (missing)\n\n")),
        "{out}"
    );
    assert!(!out.contains("Would open stack"), "{out}");
    assert_eq!(summary_row(&out, "drifted"), Some(row(1, 1)), "{out}");
}

#[test]
fn an_exception_leaves_its_file_out_of_the_groups_stack() {
    let definition = news_group();
    let baseline_file = format!(
        "release: v1.0.0\nlayers: [base]\n\
         exceptions:\n\
         \x20 - check: file:{CHECK}\n\
         \x20   reason: this repo needs no news fragments\n"
    );
    let mut org = FakeOrg::new("whmade").with_repo(
        adopted("drifted")
            .with_file(".github/baseline.yml", &baseline_file)
            .with_file(CHECK, "old\n"),
    );

    let out = definition.check(&mut org, &["--dry-run"]);

    assert!(
        out.contains(&format!(
            "Ignored by exception:\n- file:{CHECK} (differs)\n\n\
             Would open stack of 2 PRs:\n\
             - file:{CONFIG} (missing)\n\
             - file:{COMMENT} (missing)\n\n"
        )),
        "{out}"
    );
    let expected = SummaryRow {
        ignored_by_exception: 1,
        ..row(2, 2)
    };
    assert_eq!(summary_row(&out, "drifted"), Some(expected), "{out}");
}

#[test]
fn an_open_report_leaves_its_file_out_of_the_groups_stack() {
    let definition = news_group();
    let marker = format!("<!-- baseline-report item\nfile:{CHECK}\n-->\n");
    let mut org = FakeOrg::new("whmade").with_repo(
        adopted("drifted")
            .with_file(CHECK, "old\n")
            .with_branch("baseline/file-check", &[(CHECK, "check\n")])
            .with_pull_request("baseline/file-check", "Update the check", &marker),
    );

    let out = definition.check(&mut org, &["--dry-run"]);

    assert!(
        out.contains(&format!(
            "Already reported in #1:\n- file:{CHECK} (differs)\n\n\
             Would open stack of 2 PRs:\n\
             - file:{CONFIG} (missing)\n\
             - file:{COMMENT} (missing)\n\n"
        )),
        "{out}"
    );
    let expected = SummaryRow {
        already_reported: 1,
        ..row(3, 2)
    };
    assert_eq!(summary_row(&out, "drifted"), Some(expected), "{out}");
}

#[test]
fn an_adopted_repo_gets_a_pr_per_drifted_file_of_a_group_linked_as_one_stack_in_order() {
    let definition = news_group();
    let mut org = FakeOrg::new("whmade").with_repo(adopted("drifted").with_file(CHECK, "old\n"));
    let before = org.clone();

    let out = definition.check(&mut org, &[]);

    let [config, check, comment] = org.pull_requests("drifted")[..] else {
        panic!("{out}")
    };
    let stack = vec![config.number, check.number, comment.number];
    assert_eq!(org.stacks("drifted"), [stack]);
    assert_eq!(config.title, format!("Add {CONFIG} from the baseline"));
    assert_eq!(config.head, "baseline/file-changelogging-toml");
    assert_eq!(config.base, "main");
    assert_eq!(check.title, format!("Update {CHECK} to the baseline"));
    assert_eq!(check.base, config.head);
    assert_eq!(comment.title, format!("Add {COMMENT} from the baseline"));
    assert_eq!(comment.base, check.head);
    for (pr, path, content) in [
        (config, CONFIG, "config\n"),
        (check, CHECK, "check\n"),
        (comment, COMMENT, "comment\n"),
    ] {
        let files_of_pr = org.pull_request_files("drifted", pr.number);
        let expected = [(path.to_string(), content.to_string())].into();
        assert_eq!(files_of_pr, expected, "{}", pr.title);
        let marker = format!("<!-- baseline-report item\nfile:{path}\n-->\n");
        assert!(pr.body.ends_with(&marker), "{}", pr.body);
    }
    assert!(
        out.contains(&format!(
            "Opened #1, #2, #3: stack of 3 PRs:\n\
             - file:{CONFIG} (missing)\n\
             - file:{CHECK} (differs)\n\
             - file:{COMMENT} (missing)\n\n"
        )),
        "{out}"
    );
    assert_eq!(summary_row(&out, "drifted"), Some(row(3, 3)), "{out}");
    assert_eq!(
        org.branch("drifted", "main"),
        before.branch("drifted", "main")
    );
}

#[test]
fn a_repo_without_stacked_prs_gets_the_groups_prs_chained_with_a_warning() {
    let definition = news_group();
    let drifted = adopted("drifted")
        .with_file(CHECK, "old\n")
        .without_stacked_prs();
    let mut org = FakeOrg::new("whmade").with_repo(drifted);

    let out = definition.check(&mut org, &[]);

    let [config, check, comment] = org.pull_requests("drifted")[..] else {
        panic!("{out}")
    };
    assert_eq!(check.base, config.head);
    assert_eq!(comment.base, check.head);
    assert!(org.stacks("drifted").is_empty(), "{out}");
    assert!(
        out.contains(
            "Opened #1, #2, #3: stack of 3 PRs:\n\
             - file:changelogging.toml (missing)\n\
             - file:.github/workflows/news-fragment-check.yml (differs)\n\
             - file:.github/workflows/post-pr-comment.yml (missing)\n\n\
             Warning: #1, #2, #3 opened chained, without a native stack: GitHub answered \
             404 to linking them, so the repo seems to have no stacked PRs\n\n"
        ),
        "{out}"
    );
    let row = SummaryRow {
        warnings: 1,
        ..row(3, 3)
    };
    assert_eq!(summary_row(&out, "drifted"), Some(row), "{out}");
}

#[test]
fn a_chained_stack_left_unlabeled_fails_the_run_saying_it_is_chained() {
    let drifted = adopted("drifted")
        .with_file(CHECK, "old\n")
        .without_stacked_prs()
        .failing_labels("422 Validation Failed");
    let mut org = FakeOrg::new("whmade").with_repo(drifted);

    let error = news_group().check_error(&mut org, &[]);

    assert_eq!(
        error,
        "checking whmade/drifted: opened #1, #2, #3 chained, without a native stack, \
         but labeling failed; add `no-news-fragment-needed` by hand: 422 Validation Failed"
    );
}

#[test]
fn a_stack_failing_partway_names_the_prs_it_opened_and_every_branch_it_created() {
    let config = "`baseline/file-changelogging-toml`";
    let check = "`baseline/file-github-workflows-news-fragment-check-yml`";
    for (opened, named) in [
        (
            0,
            format!("opened none of the stack's 3 PRs and created the branch {config}"),
        ),
        (
            1,
            format!("opened #1 of the stack's 3 PRs and created the branches {config}, {check}"),
        ),
    ] {
        let drifted = adopted("drifted").failing_pull_requests_after(opened, "502 Bad Gateway");
        let mut org = FakeOrg::new("whmade").with_repo(drifted);

        let error = news_group().check_error(&mut org, &[]);

        assert_eq!(
            error,
            format!(
                "checking whmade/drifted: {named}; finish the stack by hand or delete the \
                 branches without a PR: 502 Bad Gateway"
            )
        );
        assert_eq!(org.pull_requests("drifted").len(), opened);
    }
}

#[test]
fn a_closed_pr_of_a_stack_is_reported_again_alone_and_the_others_stay_reported() {
    let definition = news_group();
    let mut org = FakeOrg::new("whmade").with_repo(adopted("drifted").with_file(CHECK, "old\n"));
    definition.check(&mut org, &[]);
    let check = org.pull_requests("drifted")[1].clone();
    org.close_pull_request("drifted", check.number);

    let out = definition.check(&mut org, &[]);

    let prs = org.pull_requests("drifted");
    let [_, _, _, again] = prs[..] else {
        panic!("{out}")
    };
    assert_eq!(again.title, check.title);
    assert_eq!(again.head, format!("{}-2", check.head));
    assert_eq!(again.base, "main");
    assert_eq!(org.stacks("drifted").len(), 1);
    assert!(
        out.contains(&format!(
            "Already reported in #1:\n- file:{CONFIG} (missing)\n\n\
             Already reported in #3:\n- file:{COMMENT} (missing)\n\n\
             Opened #4: PR for file:{CHECK} (differs)\n\n"
        )),
        "{out}"
    );
    let row = SummaryRow {
        already_reported: 2,
        ..row(3, 1)
    };
    assert_eq!(summary_row(&out, "drifted"), Some(row), "{out}");
}

#[test]
fn the_base_layer_stacks_the_news_fragment_config_then_comment_then_check() {
    let mut org = FakeOrg::new("whmade")
        .with_release("baseline", "v1.0.0")
        .with_repo(adopted("drifted"));

    let definition = Path::new(env!("CARGO_MANIFEST_DIR"));
    let (result, out) = run_check(definition, &mut org, &["--dry-run"]);

    result.expect("check succeeds");
    assert!(
        out.contains(&format!(
            "Would open stack of 3 PRs:\n\
             - file:{CONFIG} (missing)\n\
             - file:{COMMENT} (missing)\n\
             - file:{CHECK} (missing)\n\n"
        )),
        "{out}"
    );
}

#[test]
fn a_new_repo_gets_the_files_of_a_group_in_its_bundle_pr_like_any_other_file() {
    let mut org = FakeOrg::new("whmade")
        .with_release("baseline", "v1.0.0")
        .with_repo(FakeRepo::new("fresh"));

    let definition = Path::new(env!("CARGO_MANIFEST_DIR"));
    let (result, out) = run_check(definition, &mut org, &[]);

    result.expect("check succeeds");
    let [bundle] = org.pull_requests("fresh")[..] else {
        panic!("{out}")
    };
    assert_eq!(bundle.title, "Adopt the baseline");
    let files_of_bundle = org.pull_request_files("fresh", bundle.number);
    for path in [CONFIG, CHECK, COMMENT, "LICENSE"] {
        assert!(files_of_bundle.contains_key(path), "{path}\n{out}");
    }
    assert!(org.stacks("fresh").is_empty(), "{out}");
    assert!(!out.contains("stack"), "{out}");
}
