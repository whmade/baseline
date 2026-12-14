//! Renders the real definition in `layers/` and checks the files that tie a
//! repo to the shared workflows: the callers, the news fragment config, the
//! labels and the Dependabot config. Also checks that the release form, the
//! workflow reading it, its label and the agents doc on releases agree, and
//! that the Rust checks add the cargo flags a baseline file may list.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

use serde_norway::Value;

use super::{Definition, ExpectedFile, FileKind};
use crate::github::{Repo, Visibility};
use crate::{repo_file, reporter};

/// The latest `baseline` release the files are rendered with.
const RELEASE: &str = "v1.2.3";

/// The file a repo names labels of its own in.
const REPO_LABELS: &str = ".github/repo-labels.yml";

fn render(repo: &str, layers: &[&str]) -> Vec<ExpectedFile> {
    let definition =
        Definition::load(Path::new(env!("CARGO_MANIFEST_DIR"))).expect("the real definition loads");
    let repo = Repo {
        owner: "whmade".to_string(),
        name: repo.to_string(),
        visibility: Visibility::Public,
        archived: false,
        default_branch: "main".to_string(),
    };
    let layers: Vec<String> = layers.iter().map(ToString::to_string).collect();
    definition
        .render(&repo, &layers, Some(RELEASE), &BTreeMap::new())
        .expect("the real definition renders")
}

fn content<'a>(files: &'a [ExpectedFile], path: &str) -> &'a str {
    &files
        .iter()
        .find(|file| file.path == path)
        .unwrap_or_else(|| panic!("no {path} rendered"))
        .content
}

fn yaml(text: &str) -> Value {
    serde_norway::from_str(text).expect("valid YAML")
}

/// A reusable workflow of this repo, by file name.
fn reusable_workflow(file: &str) -> Value {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join(".github/workflows")
        .join(file);
    let text = fs::read_to_string(&path)
        .unwrap_or_else(|_| panic!("baseline has no workflow {}", path.display()));
    yaml(&text)
}

/// Every job of a rendered workflow that calls a workflow of
/// `whmade/baseline`, as (called file, pinned ref).
fn baseline_calls(files: &[ExpectedFile]) -> Vec<(String, String)> {
    let prefix = "whmade/baseline/.github/workflows/";
    let mut calls = Vec::new();
    for file in files {
        if !file.path.starts_with(".github/workflows/") {
            continue;
        }
        let workflow = yaml(&file.content);
        let jobs = workflow["jobs"].as_mapping().expect("jobs");
        for job in jobs.values() {
            let Some(called) = job["uses"]
                .as_str()
                .and_then(|uses| uses.strip_prefix(prefix))
            else {
                continue;
            };
            let (called, pin) = called.split_once('@').expect("a pinned call");
            calls.push((called.to_string(), pin.to_string()));
        }
    }
    calls
}

fn strings(value: &Value) -> Vec<&str> {
    value
        .as_sequence()
        .expect("a list")
        .iter()
        .map(|item| item.as_str().expect("a string"))
        .collect()
}

/// The `package-ecosystem` of every update block, sorted.
fn ecosystems(dependabot: &Value) -> Vec<&str> {
    let mut ecosystems: Vec<&str> = dependabot["updates"]
        .as_sequence()
        .expect("updates is a list")
        .iter()
        .map(|update| update["package-ecosystem"].as_str().expect("a name"))
        .collect();
    ecosystems.sort_unstable();
    ecosystems
}

/// The update block of `ecosystem`.
fn update<'a>(dependabot: &'a Value, ecosystem: &str) -> &'a Value {
    dependabot["updates"]
        .as_sequence()
        .expect("updates is a list")
        .iter()
        .find(|update| update["package-ecosystem"].as_str() == Some(ecosystem))
        .unwrap_or_else(|| panic!("no {ecosystem} updates"))
}

#[test]
fn callers_pin_baseline_workflows_to_the_release_from_the_template_context() {
    let files = render("rusty", &["base", "rust"]);

    let calls = baseline_calls(&files);

    let called: BTreeSet<&str> = calls.iter().map(|(file, _)| file.as_str()).collect();
    assert_eq!(
        called,
        BTreeSet::from([
            "reusable-news-fragment-check.yml",
            "reusable-port-release.yml",
            "reusable-rust-checks.yml",
            "reusable-rust-release.yml",
            "reusable-sticky-pr-comment.yml",
            "reusable-sync-labels.yml",
        ])
    );
    for (file, pin) in &calls {
        assert_eq!(pin, RELEASE, "{file} is pinned to the latest release");
        assert!(
            reusable_workflow(file)["on"].get("workflow_call").is_some(),
            "{file} is a reusable workflow"
        );
    }
}

#[test]
fn exactly_the_files_calling_baseline_workflows_are_callers() {
    let files = render("rusty", &["base", "rust"]);

    for file in &files {
        let calls_baseline = file
            .content
            .contains("uses: whmade/baseline/.github/workflows/");
        let is_caller = file.kind == FileKind::Caller;
        assert_eq!(calls_baseline, is_caller, "{} is a caller", file.path);
    }
}

#[test]
fn the_news_fragment_config_names_the_repo_and_leaves_the_version_to_releases() {
    let files = render("plain", &["base"]);

    let config = content(&files, "changelogging.toml");

    assert!(config.contains("\nname = \"plain\"\n"), "{config}");
    assert!(
        config.contains("\nurl = \"https://github.com/whmade/plain\"\n"),
        "{config}"
    );
    assert!(config.contains("\nversion = \"unreleased\"\n"), "{config}");
    let kind = |path: &str| {
        files
            .iter()
            .find(|file| file.path == path)
            .map(|file| file.kind)
    };
    assert_eq!(kind("changelogging.toml"), Some(super::FileKind::Synced));
    assert_eq!(kind("news/.gitkeep"), Some(super::FileKind::Starter));
}

#[test]
fn a_base_repo_gets_updates_of_every_action_but_baselines_own_workflows() {
    let files = render("plain", &["base"]);

    let dependabot = yaml(content(&files, ".github/dependabot.yml"));

    assert_eq!(ecosystems(&dependabot), ["github-actions"]);
    let ignored = &update(&dependabot, "github-actions")["ignore"][0];
    assert_eq!(
        ignored["dependency-name"].as_str(),
        Some("whmade/baseline*"),
        "the baseline file decides the release the callers pin"
    );
    assert_eq!(ignored.as_mapping().map(|rule| rule.len()), Some(1));
}

#[test]
fn the_labels_file_defines_every_label_the_baseline_applies() {
    let files = render("rusty", &["base", "rust"]);

    let labels = yaml(content(&files, ".github/labels.yml"));

    let defined: BTreeSet<&str> = labels
        .as_sequence()
        .expect("a list of labels")
        .iter()
        .map(|label| label["name"].as_str().expect("a name"))
        .collect();
    let dependabot = yaml(content(&files, ".github/dependabot.yml"));
    let news_check = reusable_workflow("reusable-news-fragment-check.yml");
    let override_label = news_check["env"]["OVERRIDE_LABEL"]
        .as_str()
        .expect("a label");
    let mut applied = BTreeSet::from([override_label]);
    for update in dependabot["updates"].as_sequence().expect("updates") {
        applied.extend(strings(&update["labels"]));
    }
    for file in &files {
        if file.path.starts_with(".github/ISSUE_TEMPLATE/") {
            let labels = file
                .content
                .lines()
                .find_map(|line| line.strip_prefix("labels:"))
                .expect("a labels line");
            applied.insert(labels.trim());
        }
    }
    let triage = content(&files, "docs/agents/triage-labels.md");
    for row in triage.lines().filter(|line| line.starts_with("| `")) {
        let tracker_label = row.split('|').nth(2).expect("a tracker label");
        applied.insert(tracker_label.trim().trim_matches('`'));
    }
    let missing: Vec<&str> = applied.difference(&defined).copied().collect();
    assert!(
        missing.is_empty(),
        "labels missing from labels.yml: {missing:?}"
    );
}

#[test]
fn a_change_to_either_file_the_label_sync_reads_starts_it() {
    let files = render("plain", &["base"]);
    let sync = reusable_workflow("reusable-sync-labels.yml");
    let job = &sync["jobs"]["sync-labels"];
    let repo_labels = job["env"]["REPO_LABELS"].as_str().expect("a path");
    let read = job["steps"]
        .as_sequence()
        .expect("steps")
        .iter()
        .find_map(|step| step["with"]["files"].as_str())
        .expect("a list of files")
        .replace("${{ steps.repo-labels.outputs.path }}", repo_labels);
    let read: Vec<&str> = read.lines().collect();
    let path = ".github/workflows/sync-labels.yml";

    assert_eq!(read, [".github/labels.yml", REPO_LABELS]);
    for caller in [content(&files, path), &baseline_file(path)] {
        assert_eq!(strings(&yaml(caller)["on"]["push"]["paths"]), read);
    }
}

#[test]
fn the_labels_a_repo_keeps_of_its_own_are_never_synced() {
    let files = render("rusty", &["base", "rust"]);

    assert!(files.iter().all(|file| file.path != REPO_LABELS));
}

fn baseline_file(path: &str) -> String {
    fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join(path))
        .unwrap_or_else(|_| panic!("baseline has no {path}"))
}

#[test]
fn the_release_workflow_reads_the_release_form_of_the_maintainers_issues_only() {
    let form = yaml(&baseline_file(".github/ISSUE_TEMPLATE/release.yml"));
    let labels: Vec<&str> = form["body"]
        .as_sequence()
        .expect("a list of elements")
        .iter()
        .filter_map(|element| element["attributes"]["label"].as_str())
        .collect();
    let ruleset = yaml(&baseline_file("layers/base/ruleset.json"));
    let maintainer = ruleset["bypass_actors"][0]["actor_id"]
        .as_u64()
        .expect("a user id");

    let text = baseline_file(".github/workflows/release-on-issue.yml");
    let workflow = yaml(&text);

    let start_label = workflow["env"]["START_LABEL"].as_str().expect("a label");
    let expected = format!(
        "github.event.issue.user.id == {maintainer} \
         && github.event.issue.state == 'open' \
         && startsWith(github.event.issue.body, '### {}') \
         && github.event.label.name == '{start_label}'",
        labels[0]
    );
    assert_eq!(workflow["jobs"]["read-request"]["if"], expected);
    let expected = format!(
        "github.event.action == 'opened' \
         && github.event.issue.user.id == {maintainer} \
         && startsWith(github.event.issue.body, '### {}') \
         && !contains(github.event.issue.labels.*.name, '{start_label}')",
        labels[0]
    );
    assert_eq!(workflow["jobs"]["explain-start"]["if"], expected);
    for label in labels {
        let reads = format!("$(field \"{label}\")");
        assert!(text.contains(&reads), "no {reads}");
    }
}

#[test]
fn the_issue_prepare_release_names_in_its_pr_is_the_one_read_from_it() {
    let prepare = baseline_file(".github/workflows/prepare-release.yml");
    let port = baseline_file(".github/workflows/reusable-port-release.yml");
    let progress = baseline_file(".github/workflows/release-progress.yml");

    let (_, sentence) = prepare
        .split_once("requested=${ISSUE:+ ")
        .expect("a sentence");
    let (words, _) = sentence
        .split_once("$GITHUB_REPOSITORY#$ISSUE")
        .expect("an issue");
    let reads = format!("capture(\"{words}(?<issue>whmade/baseline#[0-9]+)\")");
    for workflow in [&prepare, &port, &progress] {
        assert!(workflow.contains(&reads), "no {reads}");
    }
    assert!(prepare.contains("release_branch=release-$version"));
    assert!(port.contains("--head \"release-$VERSION\""));
    assert!(progress.contains("test(\"^release-[0-9]+[.][0-9]+[.][0-9]+$\")"));
}

#[test]
fn the_release_progress_follows_the_job_that_drafts_baselines_releases() {
    let text = baseline_file(".github/workflows/release-progress.yml");
    let release = yaml(&baseline_file(".github/workflows/release.yml"));
    let called = reusable_workflow("reusable-rust-release.yml");

    let followed = &yaml(&text)["on"]["workflow_run"];

    assert_eq!(followed["workflows"][0], release["name"]);
    assert_eq!(followed["branches"], release["on"]["push"]["branches"]);
    assert_eq!(
        release["jobs"]["release"]["uses"],
        "./.github/workflows/reusable-rust-release.yml"
    );
    let drafts = called["jobs"]["release"]["steps"]
        .as_sequence()
        .expect("steps")
        .iter()
        .any(|step| step["name"] == "Draft the release");
    assert!(drafts, "the job \"release\" drafts the release");
    assert!(text.contains("select(.name == \"release / release\")"));
}

#[test]
fn the_label_that_starts_a_release_is_baselines_own_and_the_one_the_agents_doc_adds() {
    let workflow = yaml(&baseline_file(".github/workflows/release-on-issue.yml"));
    let start_label = workflow["env"]["START_LABEL"].as_str().expect("a label");

    let labels = yaml(&baseline_file(REPO_LABELS));
    let files = render("plain", &["base"]);
    let doc = content(&files, "docs/agents/releases.md");

    let mut own = labels.as_sequence().expect("a list of labels").iter();
    assert!(own.any(|label| label["name"] == start_label));
    let command = format!("--add-label {start_label}`");
    assert!(doc.contains(&command), "no {command}");
}

#[test]
fn the_agents_doc_on_releases_fits_the_release_form() {
    let files = render("plain", &["base"]);
    let form = yaml(&baseline_file(".github/ISSUE_TEMPLATE/release.yml"));
    let (ids, labels): (Vec<&str>, Vec<&str>) = form["body"]
        .as_sequence()
        .expect("a list of elements")
        .iter()
        .filter_map(|field| {
            Some((
                field["id"].as_str()?,
                field["attributes"]["label"].as_str()?,
            ))
        })
        .unzip();

    let doc = content(&files, "docs/agents/releases.md");

    let link = format!(
        "https://github.com/whmade/baseline/issues/new\
         ?template=release.yml&title=Release%20plain&{}=plain",
        ids[0]
    );
    assert!(doc.contains(&link), "no {link}");
    let headings: Vec<&str> = doc
        .lines()
        .filter_map(|line| line.trim_start().strip_prefix("### "))
        .collect();
    assert_eq!(headings, labels);
}

#[test]
fn the_news_fragment_check_accepts_the_label_of_the_checks_prs_instead_of_a_fragment() {
    let news_check = reusable_workflow("reusable-news-fragment-check.yml");

    let override_label = news_check["env"]["OVERRIDE_LABEL"].as_str();

    assert_eq!(override_label, Some(reporter::PR_LABEL));
}

#[test]
fn the_rust_checks_add_the_flags_of_a_baseline_file_to_each_cargo_command() {
    let action = yaml(&baseline_file(".github/actions/cargo-flags/action.yml"));
    let checks = reusable_workflow("reusable-rust-checks.yml");
    let commands = [
        ("fmt", "fmt", "${{ steps.cargo-flags.outputs.fmt }}"),
        (
            "clippy",
            "clippy-and-test",
            "${{ needs.targets.outputs.clippy-flags }} -- -D warnings",
        ),
        (
            "test",
            "clippy-and-test",
            "${{ needs.targets.outputs.test-flags }}",
        ),
    ];

    let outputs = action["outputs"].as_mapping().expect("outputs");
    let outputs: Vec<&str> = outputs.keys().filter_map(Value::as_str).collect();
    assert_eq!(outputs, commands.map(|(command, ..)| command));
    for (command, job, flags) in commands {
        let file = format!("layers: [base]\ncargo-flags: {{ {command}: [--verbose] }}\n");
        assert_eq!(repo_file::parse(&file).err(), None);
        let run = checks["jobs"][job]["steps"]
            .as_sequence()
            .expect("steps")
            .iter()
            .filter_map(|step| step["run"].as_str())
            .find(|run| run.starts_with(&format!("cargo {command} ")))
            .unwrap_or_else(|| panic!("no step runs cargo {command}"));
        assert!(run.contains(flags), "{run}");
    }
    let shell = &checks["jobs"]["clippy-and-test"]["defaults"]["run"]["shell"];
    assert_eq!(shell, "bash", "the flags are quoted for bash");
    for command in ["clippy", "test"] {
        assert_eq!(
            checks["jobs"]["targets"]["outputs"][format!("{command}-flags")],
            format!("${{{{ steps.cargo-flags.outputs.{command} }}}}")
        );
    }
}

#[test]
fn a_rust_repo_also_gets_crate_and_toolchain_updates() {
    let files = render("rusty", &["base", "rust"]);

    let dependabot = yaml(content(&files, ".github/dependabot.yml"));

    assert_eq!(
        ecosystems(&dependabot),
        ["cargo", "github-actions", "rust-toolchain"]
    );
}
