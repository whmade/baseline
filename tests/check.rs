#[allow(
    dead_code,
    reason = "each test crate uses its own subset of the helpers"
)]
mod common;

use baseline::github::fake::{FakeOrg, FakeRepo};
use common::{DefinitionDir, SummaryRow, summary_row};

fn base_row(drift: usize) -> SummaryRow {
    SummaryRow {
        layers: "base".to_string(),
        drift_found: drift,
        newly_reported: drift,
        already_reported: 0,
        ignored_by_exception: 0,
        warnings: 0,
    }
}

fn rust_row(drift: usize) -> SummaryRow {
    SummaryRow {
        layers: "base, rust".to_string(),
        ..base_row(drift)
    }
}

#[test]
fn dry_run_on_an_empty_new_repo_lists_every_base_file_in_the_bundle_pr_and_writes_nothing() {
    let definition = DefinitionDir::new()
        .file("layers/base/synced/LICENSE", "Apache License\n")
        .file(
            "layers/base/synced/.github/SECURITY.md",
            "Report privately.\n",
        )
        .file("layers/base/starter/README.md", "Hello\n");
    let mut org = FakeOrg::new("whmade").with_repo(FakeRepo::new("empty"));
    let before = org.clone();

    let out = definition.check(&mut org, &["--dry-run"]);

    assert!(
        out.contains(
            "Would open bundle PR \"Adopt the baseline\" with 3 files:\n\
             - file:.github/SECURITY.md (missing)\n\
             - file:LICENSE (missing)\n\
             - file:README.md (missing)\n"
        ),
        "{out}"
    );
    assert_eq!(org, before);
}

#[test]
fn summary_shows_each_repo_with_its_counts() {
    let definition = DefinitionDir::new()
        .file("layers/base/synced/LICENSE", "Apache License\n")
        .file("layers/base/starter/README.md", "Hello\n");
    let mut org = FakeOrg::new("whmade")
        .with_repo(FakeRepo::new("empty"))
        .with_repo(FakeRepo::new("half").with_file("README.md", "# half\n"));

    let out = definition.check(&mut org, &["--dry-run"]);

    assert_eq!(summary_row(&out, "empty"), Some(base_row(2)), "{out}");
    assert_eq!(summary_row(&out, "half"), Some(base_row(1)), "{out}");
}

#[test]
fn a_differing_synced_file_is_drift_but_a_starter_file_with_any_content_is_not() {
    let definition = DefinitionDir::new()
        .file("layers/base/synced/LICENSE", "Apache License\n")
        .file("layers/base/synced/SECURITY.md", "Report privately.\n")
        .file("layers/base/starter/README.md", "Hello\n");
    let mut org = FakeOrg::new("whmade").with_repo(
        FakeRepo::new("mixed")
            .with_file("LICENSE", "MIT License\n")
            .with_file("SECURITY.md", "Report privately.\n")
            .with_file("README.md", "# mixed, my own words\n"),
    );

    let out = definition.check(&mut org, &["--dry-run"]);

    assert!(
        out.contains(
            "Would open bundle PR \"Adopt the baseline\" with 1 file:\n\
             - file:LICENSE (differs)\n\n"
        ),
        "{out}"
    );
    assert_eq!(summary_row(&out, "mixed"), Some(base_row(1)), "{out}");
}

#[test]
fn a_synced_file_differing_only_in_line_endings_is_not_drift() {
    let definition = DefinitionDir::new().file(
        "layers/base/synced/rust-toolchain.toml",
        "[toolchain]\nchannel = \"1.100\"\n",
    );
    let mut org = FakeOrg::new("whmade").with_repo(FakeRepo::new("crlf").with_file(
        "rust-toolchain.toml",
        "[toolchain]\r\nchannel = \"1.100\"\r\n",
    ));

    let out = definition.check(&mut org, &["--dry-run"]);

    assert!(!out.contains("Would open"), "{out}");
    assert_eq!(summary_row(&out, "crlf"), Some(base_row(0)), "{out}");
}

#[test]
fn rendered_files_contain_the_repo_name_where_the_template_asks_for_it() {
    let definition = DefinitionDir::new().file(
        "layers/base/synced/docs/agents/issue-tracker.md.jinja",
        "Issues live in GitHub issues on `{{ owner }}/{{ repo }}`.\n",
    );
    let alpha_tracker = "Issues live in GitHub issues on `whmade/alpha`.\n";
    let mut org = FakeOrg::new("whmade")
        .with_repo(FakeRepo::new("alpha").with_file("docs/agents/issue-tracker.md", alpha_tracker))
        .with_repo(FakeRepo::new("beta").with_file("docs/agents/issue-tracker.md", alpha_tracker));

    let out = definition.check(&mut org, &["--dry-run"]);

    assert_eq!(summary_row(&out, "alpha"), Some(base_row(0)), "{out}");
    assert!(
        out.contains(
            "## whmade/beta\n\nNew repo, layers: base\n\n\
             Would open bundle PR \"Adopt the baseline\" with 1 file:\n\
             - file:docs/agents/issue-tracker.md (differs)\n"
        ),
        "{out}"
    );
}

#[test]
fn templates_see_the_active_layers() {
    let definition = DefinitionDir::new()
        .file(
            "layers/base/synced/.github/dependabot.yml.jinja",
            "version: 2\n\
             updates:\n\
             \x20 - package-ecosystem: github-actions\n\
             {% if \"rust\" in layers %}\n\
             \x20 - package-ecosystem: cargo\n\
             {% endif %}\n",
        )
        .file(
            "layers/rust/starter/rustfmt.toml",
            "reorder_imports = true\n",
        );
    let both_ecosystems = "version: 2\n\
         updates:\n\
         \x20 - package-ecosystem: github-actions\n\
         \x20 - package-ecosystem: cargo\n";
    let actions_only = "version: 2\n\
         updates:\n\
         \x20 - package-ecosystem: github-actions\n";
    let mut org = FakeOrg::new("whmade")
        .with_repo(
            FakeRepo::new("rusty")
                .with_file("Cargo.toml", "[package]\n")
                .with_file("rustfmt.toml", "")
                .with_file(".github/dependabot.yml", both_ecosystems),
        )
        .with_repo(FakeRepo::new("plain").with_file(".github/dependabot.yml", actions_only));

    let out = definition.check(&mut org, &["--dry-run"]);

    assert_eq!(summary_row(&out, "rusty"), Some(rust_row(0)), "{out}");
    assert_eq!(summary_row(&out, "plain"), Some(base_row(0)), "{out}");
}

#[test]
fn a_new_repo_with_cargo_toml_gets_the_base_and_rust_layers() {
    let definition = DefinitionDir::new()
        .file("layers/base/starter/README.md", "Hello\n")
        .file(
            "layers/rust/starter/rustfmt.toml",
            "reorder_imports = true\n",
        );
    let mut org = FakeOrg::new("whmade")
        .with_repo(FakeRepo::new("rusty").with_file("Cargo.toml", "[package]\nname = \"rusty\"\n"))
        .with_repo(FakeRepo::new("other").with_file("package.json", "{}\n"));

    let out = definition.check(&mut org, &["--dry-run"]);

    assert!(
        out.contains(
            "## whmade/rusty\n\nNew repo, layers: base, rust\n\n\
             Would open bundle PR \"Adopt the baseline\" with 2 files:\n\
             - file:README.md (missing)\n\
             - file:rustfmt.toml (missing)\n"
        ),
        "{out}"
    );
    assert_eq!(summary_row(&out, "rusty"), Some(rust_row(2)), "{out}");
    assert_eq!(summary_row(&out, "other"), Some(base_row(1)), "{out}");
}

#[test]
fn the_rust_layer_replaces_the_base_file_at_the_same_path() {
    let definition = DefinitionDir::new()
        .file("layers/base/synced/.gitattributes", "* text=auto\n")
        .file("layers/rust/synced/.gitattributes", "* text=auto eol=lf\n");
    let mut org = FakeOrg::new("whmade")
        .with_repo(
            FakeRepo::new("rust-current")
                .with_file("Cargo.toml", "[package]\n")
                .with_file(".gitattributes", "* text=auto eol=lf\n"),
        )
        .with_repo(
            FakeRepo::new("rust-with-base-file")
                .with_file("Cargo.toml", "[package]\n")
                .with_file(".gitattributes", "* text=auto\n"),
        );

    let out = definition.check(&mut org, &["--dry-run"]);

    assert_eq!(
        summary_row(&out, "rust-current"),
        Some(rust_row(0)),
        "{out}"
    );
    assert_eq!(
        summary_row(&out, "rust-with-base-file"),
        Some(rust_row(1)),
        "{out}"
    );
}

#[test]
fn a_starter_file_of_the_rust_layer_replaces_a_synced_base_file() {
    let definition = DefinitionDir::new()
        .file("layers/base/synced/ci.yml", "base CI\n")
        .file("layers/rust/starter/ci.yml", "rust CI\n");
    let mut org = FakeOrg::new("whmade").with_repo(
        FakeRepo::new("rusty")
            .with_file("Cargo.toml", "[package]\n")
            .with_file("ci.yml", "my own CI\n"),
    );

    let out = definition.check(&mut org, &["--dry-run"]);

    assert!(
        out.contains("## whmade/rusty\n\nNew repo, layers: base, rust\n"),
        "{out}"
    );
    assert!(!out.contains("ci.yml"), "{out}");
}

#[test]
fn a_file_both_synced_and_starter_in_one_layer_fails_the_run() {
    let definition = DefinitionDir::new()
        .file("layers/base/synced/README.md", "Hello\n")
        .file("layers/base/starter/README.md", "Hello\n");
    let mut org = FakeOrg::new("whmade").with_repo(FakeRepo::new("empty"));

    let error = definition.check_error(&mut org, &["--dry-run"]);

    assert!(
        error.contains("README.md is both synced and starter in "),
        "{error}"
    );
}

#[test]
fn archived_repos_are_skipped() {
    let definition = DefinitionDir::new().file("layers/base/synced/LICENSE", "Apache License\n");
    let mut org = FakeOrg::new("whmade")
        .with_repo(FakeRepo::new("live"))
        .with_repo(FakeRepo::new("old").archived());

    let out = definition.check(&mut org, &["--dry-run"]);

    assert_eq!(summary_row(&out, "live"), Some(base_row(1)), "{out}");
    assert!(!out.contains("old"), "{out}");
}

#[test]
#[should_panic(expected = "extra in the baseline definition")]
fn an_unexpected_entry_in_a_layer_fails_the_run() {
    let definition = DefinitionDir::new().file("layers/base/extra/LICENSE", "Apache License\n");
    definition.check(&mut FakeOrg::new("whmade"), &["--dry-run"]);
}

#[test]
fn repo_option_limits_the_run_to_one_repo() {
    let definition = DefinitionDir::new().file("layers/base/synced/LICENSE", "Apache License\n");
    let mut org = FakeOrg::new("whmade")
        .with_repo(FakeRepo::new("one"))
        .with_repo(FakeRepo::new("two"));

    let out = definition.check(&mut org, &["--dry-run", "--repo", "two"]);

    assert_eq!(summary_row(&out, "two"), Some(base_row(1)), "{out}");
    assert_eq!(summary_row(&out, "one"), None, "{out}");
}

#[test]
fn repo_option_naming_no_repo_of_the_org_fails() {
    let definition = DefinitionDir::new().file("layers/base/synced/LICENSE", "Apache License\n");
    let mut org = FakeOrg::new("whmade").with_repo(FakeRepo::new("one"));

    let error = definition.check_error(&mut org, &["--dry-run", "--repo", "typo"]);

    assert_eq!(error, "--repo names no repo of the org");
}

#[test]
fn repo_option_naming_an_archived_repo_fails() {
    let definition = DefinitionDir::new().file("layers/base/synced/LICENSE", "Apache License\n");
    let mut org = FakeOrg::new("whmade").with_repo(FakeRepo::new("old").archived());

    let error = definition.check_error(&mut org, &["--dry-run", "--repo", "old"]);

    assert_eq!(error, "--repo names an archived repo");
}

#[test]
fn a_repo_with_a_baseline_file_uses_its_layers_and_gets_one_pr_per_drifted_file() {
    let definition = DefinitionDir::new()
        .file("layers/base/synced/LICENSE", "Apache License\n")
        .file("layers/base/synced/SECURITY.md", "Report privately.\n")
        .file(
            "layers/rust/starter/rustfmt.toml",
            "reorder_imports = true\n",
        );
    let mut org = FakeOrg::new("whmade")
        .with_repo(
            FakeRepo::new("adopted")
                .with_file(
                    ".github/baseline.yml",
                    "release: v1.0.0\nlayers: [base, rust]\n",
                )
                .with_file("SECURITY.md", "Report privately.\n")
                .with_file("LICENSE", "MIT License\n"),
        )
        .with_repo(
            FakeRepo::new("adopted-rust-repo-without-rust-layer")
                .with_file(".github/baseline.yml", "release: v1.0.0\nlayers: [base]\n")
                .with_file("Cargo.toml", "[package]\n"),
        );

    let out = definition.check(&mut org, &["--dry-run"]);

    assert!(
        out.contains(
            "## whmade/adopted\n\nAdopted repo, layers: base, rust\n\n\
             Would open PR for file:LICENSE (differs)\n\n\
             Would open PR for file:rustfmt.toml (missing)\n\n"
        ),
        "{out}"
    );
    assert!(
        out.contains(
            "## whmade/adopted-rust-repo-without-rust-layer\n\nAdopted repo, layers: base\n"
        ),
        "{out}"
    );
    assert_eq!(summary_row(&out, "adopted"), Some(rust_row(2)), "{out}");
}

#[test]
fn an_error_while_checking_a_repo_names_the_repo_and_prints_the_summary_of_the_repos_before() {
    // A `Cargo.toml` asks for a `rust` layer this definition lacks.
    let definition = DefinitionDir::new().file("layers/base/synced/LICENSE", "Apache License\n");
    let mut org = FakeOrg::new("whmade")
        .with_repo(FakeRepo::new("plain"))
        .with_repo(FakeRepo::new("rusty").with_file("Cargo.toml", "[package]\n"));

    let (result, out) = definition.run_check(&mut org, &["--dry-run"]);

    let error = format!("{:#}", result.expect_err("check fails"));
    assert!(error.starts_with("checking whmade/rusty: "), "{error}");
    assert_eq!(summary_row(&out, "plain"), Some(base_row(1)), "{out}");
    assert_eq!(summary_row(&out, "rusty"), None, "{out}");
}
