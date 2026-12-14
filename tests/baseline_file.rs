#[allow(
    dead_code,
    reason = "each test crate uses its own subset of the helpers"
)]
mod common;

use baseline::github::fake::{FakeOrg, FakeRepo};
use common::{DefinitionDir, SummaryRow, summary_row};

/// LICENSE and `setting:has_wiki` differ on a fresh repo; a `rust` layer
/// adds `rustfmt.toml`.
fn license_and_wiki() -> DefinitionDir {
    DefinitionDir::new()
        .file("layers/base/synced/LICENSE", "Apache License\n")
        .file("layers/base/settings.yml", "has_wiki: false\n")
        .file("layers/rust/starter/rustfmt.toml", "edition = \"2024\"\n")
}

/// A repo whose default branch has the baseline file `text`.
fn adopted(name: &str, text: &str) -> FakeRepo {
    FakeRepo::new(name).with_file(".github/baseline.yml", text)
}

fn row(layers: &str, found: usize, newly: usize, already: usize) -> SummaryRow {
    SummaryRow {
        layers: layers.to_string(),
        drift_found: found,
        newly_reported: newly,
        already_reported: already,
        ignored_by_exception: 0,
        warnings: 0,
    }
}

/// Checks a repo with drift whose baseline file is `text`, asserts that the
/// only report it gets is one issue about that file, and returns its body.
fn invalid_file_issue(text: &str) -> String {
    let mut org = FakeOrg::new("whmade").with_repo(adopted("broken", text));

    let out = license_and_wiki().check(&mut org, &[]);

    let [issue] = org.issues("broken") else {
        panic!("{out}")
    };
    assert_eq!(issue.title, "Fix .github/baseline.yml");
    assert!(org.pull_requests("broken").is_empty(), "{out}");
    let invalid = row("invalid baseline file", 1, 1, 0);
    assert_eq!(summary_row(&out, "broken"), Some(invalid), "{out}");
    issue.body.clone()
}

#[test]
fn an_unreadable_baseline_file_gets_an_issue_naming_the_problem() {
    let body = invalid_file_issue("layers: [base\n");

    assert_eq!(
        body,
        "The baseline file `.github/baseline.yml` of whmade/broken is invalid, \
         so the check skips every other item of this repo until it is fixed:\n\
         \n\
         - unreadable: did not find expected ',' or ']' at line 2 column 1, \
         while parsing a flow sequence at line 1 column 9\n\
         \n\
         Fix the file on the default branch, then close this issue.\n\
         \n\
         <!-- baseline-report item\n\
         file:.github/baseline.yml\n\
         -->\n"
    );
}

#[test]
fn a_baseline_file_following_a_branch_instead_of_a_release_gets_an_issue() {
    let body = invalid_file_issue("release: main\nlayers: [base]\n");

    let problem = "- unreadable: `release: main` names no release of baseline; \
                   write one like `release: v1.2.3`\n";
    assert!(body.contains(problem), "{body}");
}

#[test]
fn a_baseline_file_naming_a_layer_the_baseline_lacks_gets_an_issue() {
    let body = invalid_file_issue("release: v1.0.0\nlayers: [base, rsut]\n");

    assert!(body.contains(":\n\n- unknown layer `rsut`\n\n"), "{body}");
}

#[test]
fn a_baseline_file_whose_layers_do_not_start_with_base_gets_an_issue() {
    let body = invalid_file_issue("release: v1.0.0\nlayers: [rust, base]\n");

    assert!(
        body.contains(":\n\n- the first layer must be `base`\n\n"),
        "{body}"
    );
}

#[test]
fn a_baseline_file_listing_a_layer_twice_gets_an_issue() {
    let body = invalid_file_issue("release: v1.0.0\nlayers: [base, rust, base]\n");

    assert!(body.contains(":\n\n- duplicate layer `base`\n\n"), "{body}");
}

#[test]
fn a_baseline_file_listing_a_target_the_workflows_do_not_build_gets_an_issue() {
    let body = invalid_file_issue("layers: [base, rust]\ntargets: [x86_64-unknown-linux-gnu]\n");

    assert!(
        body.contains(
            ":\n\n- unreadable: targets[0]: unknown variant `x86_64-unknown-linux-gnu`, \
             expected one of `x86_64-unknown-linux-musl`, `aarch64-unknown-linux-musl`, \
             `x86_64-apple-darwin`, `aarch64-apple-darwin`, `x86_64-pc-windows-msvc`, \
             `aarch64-pc-windows-msvc` at line 2 column 11\n\n"
        ),
        "{body}"
    );
}

#[test]
fn a_baseline_file_adding_to_a_file_twice_or_nothing_gets_an_issue() {
    for (entries, problem) in [
        (
            "  a.yml: one\n  a.yml: two\n",
            "additions: duplicate entry with key \"a.yml\"",
        ),
        ("  a.yml: ~\n", "`additions` needs a text for each path: "),
    ] {
        let body = invalid_file_issue(&format!("layers: [base]\nadditions:\n{entries}"));

        assert!(body.contains(problem), "{body}");
    }
}

#[test]
fn a_baseline_file_listing_no_target_gets_an_issue() {
    let body = invalid_file_issue("layers: [base, rust]\ntargets: []\n");

    assert!(
        body.contains("- unreadable: `targets` is empty; "),
        "{body}"
    );
}

#[test]
fn a_repo_may_list_the_targets_it_builds_for() {
    let text = "release: v1.0.0\nlayers: [base, rust]\n\
                targets: [x86_64-unknown-linux-musl, aarch64-apple-darwin]\n";
    let mut org = FakeOrg::new("whmade").with_repo(adopted("app", text));

    let out = license_and_wiki().check(&mut org, &["--dry-run"]);

    assert_eq!(
        summary_row(&out, "app"),
        Some(row("base, rust", 3, 3, 0)),
        "{out}"
    );
}

#[test]
fn a_baseline_file_adding_flags_to_a_command_the_checks_do_not_run_gets_an_issue() {
    let body =
        invalid_file_issue("layers: [base, rust]\ncargo-flags:\n  build: [--all-features]\n");

    let problem = "- unreadable: cargo-flags: unknown field `build`, \
                   expected one of `fmt`, `clippy`, `test` at line 3 column 3\n";
    assert!(body.contains(problem), "{body}");
}

#[test]
fn a_baseline_file_giving_cargo_flags_as_a_text_gets_an_issue() {
    let body = invalid_file_issue("layers: [base, rust]\ncargo-flags:\n  clippy: --all-features\n");

    let problem = "- unreadable: cargo-flags.clippy: invalid type: \
                   string \"--all-features\", expected a sequence at line 3 column 11\n";
    assert!(body.contains(problem), "{body}");
}

#[test]
fn a_repo_may_add_flags_to_some_of_the_cargo_commands() {
    let text = "release: v1.0.0\nlayers: [base, rust]\n\
                cargo-flags:\n  clippy: [--all-features]\n  test: [--, --test-threads, 1]\n";
    let mut org = FakeOrg::new("whmade").with_repo(adopted("app", text));

    let out = license_and_wiki().check(&mut org, &["--dry-run"]);

    assert_eq!(
        summary_row(&out, "app"),
        Some(row("base, rust", 3, 3, 0)),
        "{out}"
    );
}

#[test]
fn a_repo_may_set_the_name_and_the_files_of_its_archives() {
    let archives = [
        "{ name: 'app-v{{VERSION}}-{{TARGET}}', files: [README.md, docs/guide.md] }",
        "{ name: 'app_{{TARGET}}' }",
        "{ files: [LICENSE] }",
    ];
    for archive in archives {
        let text = format!("release: v1.0.0\nlayers: [base, rust]\narchive: {archive}\n");
        let mut org = FakeOrg::new("whmade").with_repo(adopted("app", &text));

        let out = license_and_wiki().check(&mut org, &["--dry-run"]);

        let valid = row("base, rust", 3, 3, 0);
        assert_eq!(summary_row(&out, "app"), Some(valid), "{out}");
    }
}

#[test]
fn an_archive_the_release_cannot_build_gets_an_issue_naming_the_problem() {
    let characters = "`archive.name` may hold only letters, digits, `.`, `_` and `-` \
                      besides `{{VERSION}}` and `{{TARGET}}`";
    let path = "`archive.files` has a path that is empty or has control characters";
    let cases = [
        ("name: 'v{{VERSION}}'", "`archive.name` lacks `{{TARGET}}`"),
        ("name: 'my app-{{TARGET}}'", characters),
        ("name: '{{VERSON}}-{{TARGET}}'", characters),
        ("files: ['']", path),
        (r#"files: ["a\tb"]"#, path),
        ("files: [a/b.md, b.md]", "has two files named `b.md`"),
        ("flies: [README.md]", "archive: unknown field `flies`"),
    ];
    for (archive, problem) in cases {
        let body = invalid_file_issue(&format!("layers: [base, rust]\narchive: {{ {archive} }}\n"));

        assert!(body.contains(problem), "{archive}: {body}");
    }
}

#[test]
fn a_repo_may_name_a_template_for_its_release_notes() {
    let text = "release: v1.0.0\nlayers: [base, rust]\nrelease-notes: templates/notes.md\n";
    let mut org = FakeOrg::new("whmade").with_repo(adopted("app", text));

    let out = license_and_wiki().check(&mut org, &["--dry-run"]);

    let valid = row("base, rust", 3, 3, 0);
    assert_eq!(summary_row(&out, "app"), Some(valid), "{out}");
}

#[test]
fn release_notes_without_a_usable_path_get_an_issue() {
    for path in ["''", r#""a\nb""#] {
        let body = invalid_file_issue(&format!("layers: [base, rust]\nrelease-notes: {path}\n"));

        let problem = "`release-notes` is empty or has control characters";
        assert!(body.contains(problem), "{path}: {body}");
    }
}

#[test]
fn an_exception_expecting_a_value_the_setting_cannot_have_gets_an_issue() {
    let body = invalid_file_issue(
        "release: v1.0.0\nlayers: [base]\n\
         exceptions:\n  - check: setting:has_wiki\n    expected: [on]\n    reason: why\n",
    );

    assert!(
        body.contains(
            ":\n\n- the exception for `setting:has_wiki` expects a value this item can't \
             have: a setting is true, false or a text\n\n"
        ),
        "{body}"
    );
}

/// A base layer baseline file whose `exceptions:` are `- check: {entries}`.
fn with_exceptions(entries: &str) -> String {
    format!("release: v1.0.0\nlayers: [base]\nexceptions:\n  - check: {entries}\n")
}

#[test]
fn an_exception_for_an_item_the_layers_lack_gets_an_issue() {
    let body = invalid_file_issue(&with_exceptions("file:rustfmt.toml\n    reason: why"));

    assert!(
        body.contains(
            ":\n\n- unknown check id `file:rustfmt.toml`: no item of this repo's layers has it\n\n"
        ),
        "{body}"
    );
}

#[test]
fn an_exception_without_a_reason_gets_an_issue() {
    let body = invalid_file_issue(&with_exceptions(
        "file:LICENSE\n  - check: setting:has_wiki\n    reason: ' '",
    ));

    assert!(
        body.contains(
            ":\n\n- the exception for `file:LICENSE` has no reason\n\
             - the exception for `setting:has_wiki` has no reason\n\n"
        ),
        "{body}"
    );
}

#[test]
fn two_exceptions_for_one_item_get_an_issue() {
    let body = invalid_file_issue(&with_exceptions(
        "setting:has_wiki\n    reason: why\n  - check: setting:has_wiki\n    \
         expected: true\n    reason: why",
    ));

    assert!(
        body.contains(":\n\n- more than one exception for `setting:has_wiki`\n\n"),
        "{body}"
    );
}

#[test]
fn an_exception_with_a_blank_expected_value_gets_an_issue() {
    let body = invalid_file_issue(&with_exceptions(
        "setting:has_wiki\n    expected:\n    reason: why",
    ));

    assert!(
        body.contains(
            ":\n\n- the exception for `setting:has_wiki` expects a value this item can't \
             have: a setting is true, false or a text\n\n"
        ),
        "{body}"
    );
}

#[test]
fn an_exception_expecting_a_file_content_gets_an_issue() {
    let body = invalid_file_issue(&with_exceptions(
        "file:LICENSE\n    expected: MIT License\n    reason: why",
    ));

    assert!(
        body.contains(
            ":\n\n- the exception for `file:LICENSE` has an `expected` value, \
             but a file can only be ignored\n\n"
        ),
        "{body}"
    );
}

#[test]
fn an_exception_expecting_a_release_gets_an_issue() {
    let body = invalid_file_issue(&with_exceptions(
        "release:v1.1.0\n    expected: v1.0.0\n    reason: why",
    ));

    assert!(
        body.contains(
            ":\n\n- the exception for `release:v1.1.0` has an `expected` value, \
             but a release can only be ignored\n\n"
        ),
        "{body}"
    );
}

#[test]
fn an_exception_with_a_misspelled_key_gets_an_issue() {
    let body = invalid_file_issue(&with_exceptions(
        "setting:has_wiki\n    expectd: true\n    reason: why",
    ));

    assert!(
        body.contains(":\n\n- unreadable: exceptions[0]: unknown field `expectd`"),
        "{body}"
    );
}

#[test]
fn a_repo_with_an_invalid_baseline_file_does_not_stop_the_other_repos() {
    let mut org = FakeOrg::new("whmade")
        .with_repo(adopted("broken", "layers: base\n"))
        .with_repo(adopted("fine", "release: v1.0.0\nlayers: [base]\n"));

    let out = license_and_wiki().check(&mut org, &[]);

    assert!(
        out.contains(
            "## whmade/broken\n\n\
             Invalid baseline file:\n\
             - unreadable: layers: invalid type: string \"base\", expected a sequence"
        ),
        "{out}"
    );
    assert!(
        out.contains("\nOpened #1: issue for file:.github/baseline.yml (invalid)\n\n"),
        "{out}"
    );
    let fine = row("base", 2, 2, 0);
    assert_eq!(summary_row(&out, "fine"), Some(fine), "{out}");
}

#[test]
fn an_open_issue_about_the_invalid_baseline_file_suppresses_a_new_one() {
    let definition = license_and_wiki();
    let mut org = FakeOrg::new("whmade").with_repo(adopted("broken", "layers: [base\n"));
    definition.check(&mut org, &[]);
    let after_first_run = org.clone();

    let out = definition.check(&mut org, &[]);

    assert_eq!(org, after_first_run, "{out}");
    assert!(
        out.contains("Already reported in #1:\n- file:.github/baseline.yml (invalid)\n\n"),
        "{out}"
    );
    let invalid = row("invalid baseline file", 1, 0, 1);
    assert_eq!(summary_row(&out, "broken"), Some(invalid), "{out}");
}

#[test]
fn an_open_issue_about_an_invalid_baseline_file_does_not_keep_the_file_out_of_a_bundle_pr() {
    let marker = "<!-- baseline-report item\nfile:.github/baseline.yml\n-->\n";
    let repo = FakeRepo::new("deleted").with_issue("Fix .github/baseline.yml", marker);
    let mut org = FakeOrg::new("whmade").with_repo(repo);
    let definition =
        DefinitionDir::new().file("layers/base/starter/.github/baseline.yml.jinja", "");

    let out = definition.check(&mut org, &[]);

    let files = org.pull_request_files("deleted", 2);
    assert!(files.contains_key(".github/baseline.yml"), "{out}");
}

#[test]
fn a_repo_declaring_no_layers_opts_out_and_gets_nothing() {
    let mut org = FakeOrg::new("whmade").with_repo(adopted("brand", "layers: []\n"));
    let before = org.clone();

    let out = license_and_wiki().check(&mut org, &[]);

    assert_eq!(org, before, "{out}");
    assert!(
        out.contains("## whmade/brand\n\nAdopted repo, layers: none (opted out)\n\n## Summary"),
        "{out}"
    );
    let opted_out = row("none (opted out)", 0, 0, 0);
    assert_eq!(summary_row(&out, "brand"), Some(opted_out), "{out}");
}

#[test]
fn a_blank_layers_key_is_invalid_instead_of_opting_out() {
    let body = invalid_file_issue("layers:\n");

    let problem = "- unreadable: `layers` has no value; write `layers: []` to opt out\n";
    assert!(body.contains(problem), "{body}");
}

#[test]
fn dry_run_on_an_invalid_baseline_file_writes_nothing() {
    let mut org = FakeOrg::new("whmade").with_repo(adopted("broken", "layers: [base\n"));
    let before = org.clone();

    let out = license_and_wiki().check(&mut org, &["--dry-run"]);

    assert_eq!(org, before, "{out}");
    assert!(
        out.contains("\nWould open issue for file:.github/baseline.yml (invalid)\n\n"),
        "{out}"
    );
}
