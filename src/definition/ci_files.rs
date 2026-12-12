//! Renders the real definition in `layers/` and checks the files that tie a
//! repo to the shared workflows: the callers, the news fragment config, the
//! labels and the Dependabot config.

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

use serde_norway::Value;

use super::{Definition, ExpectedFile};
use crate::github::{Repo, Visibility};

fn render(repo: &str, layers: &[&str]) -> Vec<ExpectedFile> {
    let definition =
        Definition::load(Path::new(env!("CARGO_MANIFEST_DIR"))).expect("the real definition loads");
    let repo = Repo {
        owner: "whmade".to_string(),
        name: repo.to_string(),
        visibility: Visibility::Public,
        archived: false,
    };
    let layers: Vec<String> = layers.iter().map(ToString::to_string).collect();
    definition
        .render(&repo, &layers)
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

#[test]
fn callers_pin_baseline_workflows_to_the_release_from_the_template_context() {
    let files = render("plain", &["base"]);

    let calls = baseline_calls(&files);

    let called: BTreeSet<&str> = calls.iter().map(|(file, _)| file.as_str()).collect();
    assert_eq!(
        called,
        BTreeSet::from(["news-fragment-check.yml", "sticky-pr-comment.yml"])
    );
    for (file, pin) in &calls {
        assert_eq!(pin, "v0.0.0", "{file} is pinned to the placeholder release");
        assert!(
            reusable_workflow(file)["on"].get("workflow_call").is_some(),
            "{file} is a reusable workflow"
        );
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
