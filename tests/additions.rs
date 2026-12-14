#[allow(
    dead_code,
    reason = "each test crate uses its own subset of the helpers"
)]
mod common;

use baseline::github::fake::{FakeOrg, FakeRepo};
use common::DefinitionDir;

const CALLER: &str = "uses: whmade/baseline/.github/workflows/ci.yml@";

/// A definition whose `list.yml` and caller `ci.yml` take additions.
fn definition(entry: &str) -> DefinitionDir {
    let place = "{% if additions %}\n{{ additions | indent(2, true) }}\n{% endif %}\n";
    let list = format!("list:\n  - {entry}\n{place}");
    let caller = format!("{CALLER}{{{{ baseline_release }}}}\n{place}");
    DefinitionDir::new()
        .file("layers/base/synced/list.yml.jinja", &list)
        .file("layers/base/caller/ci.yml.jinja", &caller)
        .file("layers/base/synced/plain.yml.jinja", "{{ repo }}\n")
        .file("layers/base/synced/LICENSE", "{{ additions }}\n")
}

/// A repo as v1.0.0 prescribes it without its `additions`.
fn repo(additions: &str) -> FakeRepo {
    let file = format!("release: v1.0.0\nlayers: [base]\nadditions:\n{additions}");
    FakeRepo::new("app")
        .with_file(".github/baseline.yml", &file)
        .with_file("list.yml", "list:\n  - ours\n")
        .with_file("ci.yml", &format!("{CALLER}v1.0.0\n"))
        .with_file("plain.yml", "app\n")
        .with_file("LICENSE", "{{ additions }}\n")
}

fn org_with(latest: &str, repo: FakeRepo) -> FakeOrg {
    FakeOrg::new("whmade")
        .with_release("baseline", latest)
        .with_repo(repo)
}

#[test]
fn an_addition_is_rendered_as_is_where_the_template_places_it() {
    for style in ["|", "|-", "|+"] {
        let text = "    - \"{{ repo }}\"\n\n    - b:\n        c\n\n";
        let mut org = org_with("v1.0.0", repo(&format!("  list.yml: {style}\n{text}")));

        let out = definition("ours").check(&mut org, &[]);

        assert_eq!(org.pull_requests("app").len(), 1, "{out}");
        let expected = "list:\n  - ours\n  - \"{{ repo }}\"\n\n  - b:\n      c\n";
        assert_eq!(org.pull_request_files("app", 1)["list.yml"], expected);
    }
}

#[test]
fn an_addition_of_nothing_but_whitespace_is_none() {
    let mut org = org_with("v1.0.0", repo("  list.yml: \" \\n  \"\n"));
    let before = org.clone();

    let out = definition("ours").check(&mut org, &[]);

    assert_eq!(org, before, "{out}");
}

#[test]
fn a_file_with_the_repos_additions_is_no_drift_until_the_baselines_part_changes() {
    let repo = repo("  list.yml: |\n    - theirs\n");
    let repo = repo.with_file("list.yml", "list:\n  - ours\n  - theirs\n");
    let mut org = org_with("v1.0.0", repo);
    let before = org.clone();

    let out = definition("ours").check(&mut org, &[]);
    assert_eq!(org, before, "{out}");

    // The second one refreshes the PR of the first.
    for entry in ["new", "newer"] {
        let out = definition(entry).check(&mut org, &[]);
        let files = org.pull_request_files("app", 1);
        let expected = format!("list:\n  - {entry}\n  - theirs\n");
        assert_eq!(files["list.yml"], expected, "{out}");
    }
}

#[test]
fn the_update_keeps_the_additions_of_a_caller() {
    let added = |release: &str| format!("{CALLER}{release}\n  with: theirs\n");
    let repo = repo("  ci.yml: |\n    with: theirs\n");
    let mut org = org_with("v1.1.0", repo.with_file("ci.yml", &added("v1.0.0")));
    let release = definition("ours");
    let releases = [("v1.0.0", &release), ("v1.1.0", &release)];

    let out = release.run_with_releases("check", &releases, &mut org, &[]);

    assert_eq!(org.pull_requests("app").len(), 1, "{out}");
    assert_eq!(org.pull_request_files("app", 1)["ci.yml"], added("v1.1.0"));
}

#[test]
fn additions_for_a_path_that_takes_none_make_the_baseline_file_invalid() {
    let paths = ["LICENSE", "NOTES.md", "gone.yml", "plain.yml"];
    let additions = paths.map(|path| format!("  {path}: more\n")).concat();
    let mut org = org_with("v1.0.0", repo(&additions));
    // A starter file, whose content is never compared, takes none either.
    let starter = "layers/base/starter/NOTES.md.jinja";
    let definition = definition("ours").file(starter, "{{ additions }}\n");

    let out = definition.check(&mut org, &[]);

    let [issue] = org.issues("app") else {
        panic!("{out}")
    };
    for path in paths {
        let problem = format!(
            "- `{path}` takes no additions in the release and layers of this repo: fix the \
             path, move to a release where it does, or remove it from `additions`\n"
        );
        assert!(issue.body.contains(&problem), "{}", issue.body);
    }
}

/// How a PR that rewrites `files` says to keep what the repo adds to them.
fn hint(files: &str, entries: &str) -> String {
    format!(
        "\n## Keep additions\n\n\
         If this PR drops something this repo added to {files}, put it back into \
         the file and add it to `.github/baseline.yml`, both in this PR before \
         merging. Extend its `additions:` key or the file's entry there if it \
         already has one, and leave out an entry you don't need:\n\n\
         ```yaml\nadditions:\n{entries}```\n\n\
         Indent the text's first line like the placeholder and shift its other \
         lines as far.\n\n\
         The rest of the file then stays in sync. The check has a fixed place for \
         the text in the file: if it is elsewhere, the next check opens a PR that \
         moves it.\n\n\
         ## Diverge\n\n\
         To keep "
    )
}

const LIST_ENTRY: &str = "  list.yml: |\n    <what this repo adds>\n";
const THEIRS: &str = "list:\n  - ours\n  - theirs\n";

#[test]
fn a_file_pr_says_how_to_keep_additions_only_if_the_file_takes_them() {
    let repo = repo("").with_file("list.yml", THEIRS);
    let mut org = org_with("v1.0.0", repo.with_file("plain.yml", "theirs\n"));

    let out = definition("ours").check(&mut org, &[]);

    let [list, plain] = org.pull_requests("app")[..] else {
        panic!("{out}")
    };
    let expected = hint("`list.yml`", LIST_ENTRY);
    assert!(list.body.contains(&expected), "{}", list.body);
    assert!(!plain.body.contains("additions"), "{}", plain.body);
}

#[test]
fn the_bundle_pr_says_how_to_keep_additions_to_the_files_it_rewrites() {
    let caller = format!("{CALLER}main\n");
    let repo = FakeRepo::new("app").with_file("ci.yml", &caller);
    let mut org = org_with("v1.0.0", repo.with_file("list.yml", THEIRS));
    let mut lacking = org_with("v1.0.0", FakeRepo::new("app"));

    definition("ours").check(&mut org, &[]);
    definition("ours").check(&mut lacking, &[]);

    let entries = format!("  ci.yml: |\n    <what this repo adds>\n{LIST_ENTRY}");
    let body = &org.pull_requests("app")[0].body;
    let expected = hint("`ci.yml` or `list.yml`", &entries);
    assert!(body.contains(&expected), "{body}");
    let body = &lacking.pull_requests("app")[0].body;
    assert!(!body.contains("additions"), "{body}");
}

#[test]
fn an_open_pr_gains_and_loses_the_hint_with_the_place_for_additions() {
    let none = definition("ours").file("layers/base/synced/list.yml.jinja", "list:\n  - ours\n");
    let takes = definition("ours");
    for repo in [FakeRepo::new("app"), repo("")] {
        let repo = repo.with_file("list.yml", THEIRS);
        let body = |org: &FakeOrg| org.pull_requests("app")[0].body.clone();
        let opened = |definition: &DefinitionDir| {
            let mut org = org_with("v1.0.0", repo.clone());
            definition.check(&mut org, &[]);
            org
        };
        let mut org = opened(&none);

        for definition in [&takes, &none] {
            let out = definition.check(&mut org, &[]);
            assert_eq!(body(&org), body(&opened(definition)), "{out}");
        }
        assert_ne!(body(&opened(&takes)), body(&opened(&none)));
    }
}

#[test]
fn an_addition_left_as_the_hints_placeholder_makes_the_baseline_file_invalid() {
    let mut org = org_with("v1.0.0", repo(LIST_ENTRY));

    let out = definition("ours").check(&mut org, &[]);

    let problem = "- the additions to `list.yml` still have the placeholder text\n";
    assert!(out.contains(problem), "{out}");
}
