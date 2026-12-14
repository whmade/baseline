//! The real `base` and `rust` layers at the repo root, rendered for a
//! sample repo. The CLI shows only paths, so these tests render through
//! the definition directly.

use std::collections::BTreeMap;
use std::path::Path;

use super::{Definition, FileKind};
use crate::github::{Repo, Visibility};

/// The real layers rendered for `whmade/sample-repo`, by path.
fn render(layers: &[&str]) -> BTreeMap<String, (FileKind, String)> {
    render_with(layers, &BTreeMap::new())
}

/// Like [`render`], with the repo's `additions`.
fn render_with(
    layers: &[&str],
    additions: &BTreeMap<String, String>,
) -> BTreeMap<String, (FileKind, String)> {
    let definition =
        Definition::load(Path::new(env!("CARGO_MANIFEST_DIR"))).expect("the layers load");
    let repo = Repo {
        owner: "whmade".to_string(),
        name: "sample-repo".to_string(),
        visibility: Visibility::Public,
        archived: false,
        default_branch: "main".to_string(),
    };
    let layers: Vec<String> = layers.iter().map(|layer| layer.to_string()).collect();
    definition
        .render(&repo, &layers, Some("v1.0.0"), additions)
        .expect("the layers render")
        .into_iter()
        .map(|file| (file.path, (file.kind, file.content)))
        .collect()
}

fn content<'a>(files: &'a BTreeMap<String, (FileKind, String)>, path: &str) -> &'a str {
    &files.get(path).unwrap_or_else(|| panic!("no {path}")).1
}

/// Whether `content` still holds Jinja syntax once GitHub expressions
/// (`${{ ... }}`) are taken out.
fn has_template_syntax(content: &str) -> bool {
    let mut rest = content;
    let mut outside_expressions = String::new();
    while let Some(start) = rest.find("${{") {
        outside_expressions.push_str(&rest[..start]);
        rest = rest[start..]
            .split_once("}}")
            .map_or("", |(_, after)| after);
    }
    outside_expressions.push_str(rest);
    ["{{", "}}", "{%", "%}", "{#", "#}"]
        .iter()
        .any(|syntax| outside_expressions.contains(syntax))
}

#[test]
fn the_base_layer_names_the_repo_where_it_should_and_leaves_no_template_syntax() {
    let files = render(&["base"]);

    for (path, expected) in [
        ("README.md", "# sample-repo\n"),
        ("AGENTS.md", "# sample-repo - Agent Instructions\n"),
        ("AGENTS.md", "GitHub issues on `whmade/sample-repo`."),
        ("GLOSSARY.md", "# sample-repo\n"),
        (
            "docs/agents/issue-tracker.md",
            "GitHub issues on `whmade/sample-repo`.",
        ),
        (
            "docs/agents/issue-tracker.md",
            "repos/whmade/sample-repo/issues/<parent>/sub_issues",
        ),
        (
            ".github/ISSUE_TEMPLATE/bug_report.md",
            "- sample-repo Version: [e.g. 0.1.0]\n",
        ),
        (
            "SECURITY.md",
            "https://github.com/whmade/sample-repo/security/advisories/new",
        ),
    ] {
        let file = content(&files, path);
        assert!(
            file.contains(expected),
            "{path} lacks {expected:?}:\n{file}"
        );
    }
    for (path, (_, content)) in &files {
        assert!(!has_template_syntax(content), "{path}:\n{content}");
    }
}

#[test]
fn the_rust_layer_adds_its_starters_and_its_ci_calls_the_rust_checks_caller() {
    let base = render(&["base"]);
    let rust = render(&["base", "rust"]);

    let added: Vec<(&str, FileKind)> = rust
        .iter()
        .filter(|(path, _)| !base.contains_key(*path))
        .map(|(path, (kind, _))| (path.as_str(), *kind))
        .collect();
    assert_eq!(
        added,
        [
            (".github/workflows/port-release.yml", FileKind::Caller),
            (".github/workflows/release.yml", FileKind::Caller),
            (".github/workflows/rust-checks.yml", FileKind::Caller),
            ("clippy.toml", FileKind::Starter),
            ("rust-toolchain.toml", FileKind::Starter),
            ("rustfmt.toml", FileKind::Starter),
        ]
    );
    let ci = ".github/workflows/pre-submit.yml";
    assert_eq!(rust[ci].0, FileKind::Starter);
    for expected in [
        "uses: ./.github/workflows/rust-checks.yml\n",
        "needs: [rust-checks]\n",
    ] {
        let file = content(&rust, ci);
        assert!(file.contains(expected), "{ci} lacks {expected:?}:\n{file}");
    }
    for (path, (_, content)) in &rust {
        assert!(!has_template_syntax(content), "{path}:\n{content}");
    }
}

#[test]
fn the_rust_layer_replaces_the_claude_settings_and_the_gitignore() {
    let base = render(&["base"]);
    let rust = render(&["base", "rust"]);

    let settings = ".claude/settings.json";
    assert_eq!(rust[settings].0, FileKind::Synced);
    assert!(!content(&base, settings).contains("rust-analyzer-lsp"));
    for plugin in [
        "workflows@whmade",
        "mattpocock-skills@claude-plugins-official",
        "rust-analyzer-lsp@whmade",
    ] {
        let enabled = format!("\"{plugin}\": true");
        assert!(content(&rust, settings).contains(&enabled), "{plugin}");
    }
    let official = "\"rust-analyzer-lsp@claude-plugins-official\": false";
    assert!(content(&rust, settings).contains(official));
    assert_eq!(content(&base, ".gitignore"), "/.scratch/\n");
    assert_eq!(content(&rust, ".gitignore"), "/target\n/.scratch/\n");
}

#[test]
fn the_dependabot_config_and_the_bug_report_take_additions() {
    let dependabot = ".github/dependabot.yml";
    let bug_report = ".github/ISSUE_TEMPLATE/bug_report.md";
    let fields = "- Windows\n    - Edition: [e.g. Windows 10 Pro]\n";
    let pip = "- package-ecosystem: pip\n  directory: /automation\n";
    let additions =
        [(dependabot, pip), (bug_report, fields)].map(|(path, text)| (path.into(), text.into()));

    let plain = render(&["base", "rust"]);
    let added = render_with(&["base", "rust"], &additions.into());

    let config = content(&plain, dependabot);
    let entry = "\n  - package-ecosystem: pip\n    directory: /automation\n";
    assert_eq!(content(&added, dependabot), format!("{config}{entry}"));
    let version = "- sample-repo Version: [e.g. 0.1.0]\n";
    let next_section = "\n**Additional context**\n";
    assert!(content(&plain, bug_report).contains(&format!("{version}{next_section}")));
    assert!(content(&added, bug_report).contains(&format!("{version}{fields}{next_section}")));
}

#[test]
fn no_file_mentions_the_maintainers_personal_workflow() {
    for (path, (_, content)) in render(&["base", "rust"]) {
        let content = content.to_lowercase();
        for personal in ["paseo", "sandbox", "karpathy", "whme"] {
            assert!(!content.contains(personal), "{path} mentions {personal}");
        }
    }
}

#[test]
fn configuration_files_carry_no_comment_lines() {
    for (path, (_, content)) in render(&["base", "rust"]) {
        let name = path.rsplit('/').next().unwrap_or(&path);
        let configuration = [".yml", ".yaml", ".toml"]
            .iter()
            .any(|extension| name.ends_with(extension))
            || [".gitignore", ".gitattributes"].contains(&name);
        if configuration {
            for line in content.lines() {
                assert!(!line.trim_start().starts_with('#'), "{path}: {line}");
            }
        }
    }
}

#[test]
fn the_baseline_file_declares_the_release_and_the_rendered_layers() {
    let baseline_file = ".github/baseline.yml";
    assert_eq!(
        content(&render(&["base"]), baseline_file),
        "release: v1.0.0\nlayers: [base]\n"
    );
    assert_eq!(
        content(&render(&["base", "rust"]), baseline_file),
        "release: v1.0.0\nlayers: [base, rust]\n"
    );
}
