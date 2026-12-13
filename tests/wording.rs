//! The title and body of an open PR follow the drift it fixes.

#[allow(
    dead_code,
    reason = "each test crate uses its own subset of the helpers"
)]
mod common;

use baseline::github::GitHub;
use baseline::github::fake::{FakeOrg, FakeRepo};
use common::DefinitionDir;

/// A definition whose base layer syncs `X`.
fn syncing_x() -> DefinitionDir {
    DefinitionDir::new().file("layers/base/synced/X", "baseline\n")
}

/// A definition whose base layer retires `X`.
fn retiring_x() -> DefinitionDir {
    DefinitionDir::new().file("layers/base/retired.yml", "- path: X\n")
}

/// An org whose only repo has a baseline file and `files`.
fn adopted(files: &[(&str, &str)]) -> FakeOrg {
    let repo = FakeRepo::new("repo")
        .with_file(".github/baseline.yml", "release: v1.0.0\nlayers: [base]\n");
    let files = files.iter();
    FakeOrg::new("whmade").with_repo(files.fold(repo, |repo, (p, c)| repo.with_file(p, c)))
}

/// The title and body of the repo's PR #1.
fn text(org: &FakeOrg) -> (String, String) {
    let pr = org.pull_requests("repo")[0];
    (pr.title.clone(), pr.body.clone())
}

#[test]
fn an_update_pr_whose_file_the_baseline_retires_deletes_it_and_says_so() {
    let mut org = adopted(&[("X", "own\n")]);
    syncing_x().check(&mut org, &[]);
    let definition = retiring_x();
    let before = org.clone();

    let dry = definition.check(&mut org, &["--dry-run"]);

    assert_eq!(org, before, "{dry}");
    let updated = "the title and body of #1: PR for file:X (retired)\n\n";
    assert!(dry.contains(&format!("Would update {updated}")), "{dry}");

    let out = definition.check(&mut org, &[]);

    assert!(out.contains(&format!("Updated {updated}")), "{out}");
    assert_eq!(org.pull_request_deletions("repo", 1), ["X"]);
    // The same text as a PR opened for the retired file gets.
    let mut opened = adopted(&[("X", "own\n")]);
    definition.check(&mut opened, &[]);
    assert_eq!(text(&org), text(&opened));

    let again = definition.check(&mut org, &[]);
    assert!(!again.contains("Updated"), "{again}");
}

#[test]
fn a_title_or_body_someone_edited_stays_while_the_other_follows() {
    for (title, body) in [(Some("Ours"), None), (None, Some("Ours"))] {
        let mut org = adopted(&[("X", "own\n")]);
        syncing_x().check(&mut org, &[]);
        let (_, written) = text(&org);
        let body = body.map(|note| format!("{note}\n\n{written}"));
        let repo = org.list_repos().expect("repos").remove(0);
        let edited = org.edit_pull_request(&repo, 1, title, body.as_deref());
        edited.expect("PR #1");

        let out = retiring_x().check(&mut org, &[]);

        let (title_now, body_now) = text(&org);
        let expected = title.unwrap_or("Delete X, retired from the baseline");
        assert_eq!(title_now, expected, "{out}");
        match body {
            Some(body) => assert_eq!(body_now, body, "{out}"),
            None => assert!(body_now.starts_with("`X` is retired"), "{body_now}"),
        }
        assert_eq!(org.pull_request_deletions("repo", 1), ["X"], "{out}");
    }
}

#[test]
fn the_title_follows_a_drift_that_changed_on_the_default_branch_and_back() {
    let mut org = adopted(&[]);
    let definition = syncing_x();
    definition.check(&mut org, &[]);
    let added = text(&org);
    assert_eq!(added.0, "Add X from the baseline");

    org.commit("repo", &[("X", Some("own\n"))]);
    definition.check(&mut org, &[]);
    assert_eq!(text(&org).0, "Update X to the baseline");

    org.commit("repo", &[("X", None)]);
    definition.check(&mut org, &[]);
    assert_eq!(text(&org), added);
}

#[test]
fn a_pr_someone_else_committed_to_keeps_its_title_and_body() {
    let mut org = adopted(&[("X", "own\n")]);
    syncing_x().check(&mut org, &[]);
    org.push("repo", "baseline/file-X", &[("X", "ours\n")]);
    let before = org.clone();

    let out = retiring_x().check(&mut org, &[]);

    assert_eq!(org, before, "{out}");
}

/// A definition whose base layer syncs `New` and retires `Old`, which it
/// replaces.
fn renaming() -> DefinitionDir {
    let retired = "- path: Old\n  replaced_by: New\n";
    let definition = DefinitionDir::new().file("layers/base/synced/New", "baseline\n");
    definition.file("layers/base/retired.yml", retired)
}

#[test]
fn a_rename_pr_follows_once_only_one_of_its_files_is_drift_and_still_covers_both() {
    let mut org = adopted(&[("Old", "baseline\n")]);
    renaming().check(&mut org, &[]);
    let renamed = text(&org);
    assert_eq!(renamed.0, "Replace Old with New from the baseline");

    org.commit("repo", &[("Old", None)]);
    renaming().check(&mut org, &[]);

    let (title, body) = text(&org);
    assert_eq!(title, "Add New from the baseline");
    let marker = "<!-- baseline-report item\nfile:Old\nfile:New\n-->\n";
    assert!(body.ends_with(marker), "{body}");

    org.commit("repo", &[("Old", Some("baseline\n"))]);
    renaming().check(&mut org, &[]);

    assert_eq!(text(&org), renamed);
}

#[test]
fn a_rename_prs_title_follows_once_its_new_file_is_on_the_default_branch() {
    let mut org = adopted(&[("Old", "baseline\n")]);
    renaming().check(&mut org, &[]);
    let renamed = text(&org);

    org.commit("repo", &[("New", Some("baseline\n"))]);
    renaming().check(&mut org, &[]);
    assert_eq!(text(&org).0, "Delete Old, retired from the baseline");

    org.commit("repo", &[("New", None)]);
    renaming().check(&mut org, &[]);
    assert_eq!(text(&org), renamed);
}

#[test]
fn a_rename_pr_keeps_its_text_while_an_exception_ignores_one_of_its_files() {
    let mut org = adopted(&[("Old", "baseline\n")]);
    renaming().check(&mut org, &[]);
    let file = "release: v1.0.0\nlayers: [base]\nexceptions:\n  - check: file:Old\n    reason: still read\n";
    org.commit("repo", &[(".github/baseline.yml", Some(file))]);
    let before = org.clone();

    let out = renaming().check(&mut org, &[]);

    assert_eq!(org, before, "{out}");
}

#[test]
fn the_bundle_prs_body_lists_what_it_still_changes_unless_someone_edited_it() {
    let license = |definition: DefinitionDir| definition.file("layers/base/synced/LICENSE", "A\n");
    for (on_main, listed) in [
        (None, "- file:LICENSE (missing)\n\n"),
        (
            Some("own\n"),
            "- file:LICENSE (missing)\n- file:X (retired)\n\n",
        ),
    ] {
        let mut repo = FakeRepo::new("repo");
        if let Some(content) = on_main {
            repo = repo.with_file("X", content);
        }
        let mut org = FakeOrg::new("whmade").with_repo(repo);
        license(syncing_x()).check(&mut org, &[]);
        let mut edited = org.clone();
        let repo = org.list_repos().expect("repos").remove(0);
        let saved_in_ui = text(&org).1.replace('\n', "\r\n");
        let body = format!("Ours\n\n{saved_in_ui}").replace("-->", "setting:has_wiki\n-->");
        for (org, body) in [(&mut edited, &body), (&mut org, &saved_in_ui)] {
            let edit = org.edit_pull_request(&repo, 1, None, Some(body));
            edit.expect("PR #1");
        }

        let out = license(retiring_x()).check(&mut org, &[]);
        let with_setting = retiring_x().file("layers/base/settings.yml", "has_wiki: false\n");
        license(with_setting).check(&mut edited, &[]);

        assert!(
            out.contains("Updated the body of #1: bundle PR \"Adopt the baseline\"\n\n"),
            "{out}"
        );
        let (title, now) = text(&org);
        assert_eq!(title, "Adopt the baseline");
        assert!(
            now.contains(&format!("Files by check id:\n\n{listed}")),
            "{now}"
        );
        let excepted = now.contains("  - check: file:X\n");
        assert_eq!(excepted, on_main.is_some(), "{now}");
        let marker = "<!-- baseline-report bundle\nfile:LICENSE\nfile:X\n-->\n";
        assert!(now.ends_with(marker), "{now}");
        assert_eq!(text(&edited).1, body);

        let again = license(retiring_x()).check(&mut org, &[]);
        assert!(!again.contains("Updated"), "{again}");
    }
}

#[test]
fn the_bundle_prs_body_lists_no_dropped_file_while_an_exception_ignores_the_rest() {
    let mut org = FakeOrg::new("whmade").with_repo(FakeRepo::new("repo"));
    let license = |definition: DefinitionDir| definition.file("layers/base/synced/LICENSE", "A\n");
    license(syncing_x()).check(&mut org, &[]);
    let file = "release: v1.0.0\nlayers: [base]\nexceptions:\n  - check: file:LICENSE\n    \
                reason: none yet\n";
    org.commit("repo", &[(".github/baseline.yml", Some(file))]);

    license(DefinitionDir::new()).check(&mut org, &[]);

    let (_, body) = text(&org);
    let listed = "check id:\n\n- file:LICENSE (missing)\n\n";
    assert!(body.contains(listed), "{body}");
}
