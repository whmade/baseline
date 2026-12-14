//! Repo baseline file: the `.github/baseline.yml` declaring the release a
//! repo follows, its layers, Rust targets, cargo flags, archives, release notes,
//! additions and exceptions.

use std::collections::{BTreeMap, HashSet};
use std::fmt;

use serde::de::DeserializeOwned;
use serde::{Deserialize, Deserializer, de};

use crate::check_id::CheckId;
use crate::github::Repo;
use crate::release::{self, BASELINE_REPO};

pub const PATH: &str = ".github/baseline.yml";

/// The file whose presence at the root makes a new repo a Rust repo.
pub const RUST_MARKER: &str = "Cargo.toml";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RepoStatus {
    /// The default branch has no baseline file.
    New,
    /// The default branch has a baseline file.
    Adopted,
}

/// Unknown keys make the file invalid: a misspelled `expected` would turn
/// a compared item into an ignored one.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RepoBaselineFile {
    /// The baseline release the repo follows, the only place naming it: its
    /// callers are rendered from it.
    #[serde(default, deserialize_with = "release_tag")]
    pub release: Option<String>,
    #[serde(deserialize_with = "explicit_layers")]
    pub layers: Vec<String>,
    /// What the repo builds for; the reusable Rust workflows have the
    /// default for a repo without it.
    #[expect(
        dead_code,
        reason = "parsed only to validate it; the workflows read the file themselves"
    )]
    #[serde(default, deserialize_with = "some_targets")]
    pub targets: Option<Vec<Target>>,
    #[expect(
        dead_code,
        reason = "parsed only to validate it; the workflow reads the file itself"
    )]
    #[serde(default, rename = "cargo-flags")]
    pub cargo_flags: Option<CargoFlags>,
    #[expect(dead_code, reason = "like `targets`")]
    pub archive: Option<Archive>,
    /// The path of the template for the notes of a release.
    #[expect(dead_code, reason = "like `targets`")]
    #[serde(default, rename = "release-notes", deserialize_with = "release_notes")]
    pub release_notes: Option<String>,
    /// What the repo adds to synced files, by their paths.
    #[serde(default, deserialize_with = "one_text_per_path")]
    pub additions: BTreeMap<String, String>,
    #[serde(default)]
    pub exceptions: Vec<Exception>,
}

/// A Rust target the reusable workflows support;
/// `.github/actions/rust-targets` has the same list.
#[derive(Deserialize)]
pub enum Target {
    #[serde(rename = "x86_64-unknown-linux-musl")]
    LinuxX86_64,
    #[serde(rename = "aarch64-unknown-linux-musl")]
    LinuxAarch64,
    #[serde(rename = "x86_64-apple-darwin")]
    MacosX86_64,
    #[serde(rename = "aarch64-apple-darwin")]
    MacosAarch64,
    #[serde(rename = "x86_64-pc-windows-msvc")]
    WindowsX86_64,
    #[serde(rename = "aarch64-pc-windows-msvc")]
    WindowsAarch64,
}

/// The flags the reusable Rust checks add to each cargo command;
/// `.github/actions/cargo-flags` has the same commands.
#[expect(dead_code, reason = "parsed only to validate them")]
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CargoFlags {
    #[serde(default)]
    fmt: Vec<String>,
    #[serde(default)]
    clippy: Vec<String>,
    #[serde(default)]
    test: Vec<String>,
}

/// `archive:`; `reusable-rust-release.yml` has the same rules and the defaults.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
#[expect(dead_code, reason = "parsed only to validate it")]
pub struct Archive {
    #[serde(default, deserialize_with = "archive_name")]
    name: Option<String>,
    #[serde(default, deserialize_with = "archive_files")]
    files: Option<Vec<String>>,
}

/// An entry of `exceptions:`: the repo diverges from the baseline on the
/// item `check`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Exception {
    check: CheckId,
    /// The value to compare the item with instead of the baseline's;
    /// without one, the check ignores the item.
    #[serde(default, deserialize_with = "present")]
    expected: Option<serde_norway::Value>,
    /// Why the repo diverges; required.
    reason: Option<String>,
}

/// `Some` whenever the key is there, so a blank `expected:` ignores nothing.
fn present<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<serde_norway::Value>, D::Error> {
    serde_norway::Value::deserialize(deserializer).map(Some)
}

/// The layer every repo's layers start with.
const BASE_LAYER: &str = "base";

/// The reason in the exceptions snippets of reports, for the maintainer to
/// replace.
const REASON_PLACEHOLDER: &str = "<why this repo differs>";

/// The text in the additions snippets of reports, for the maintainer to
/// replace.
const ADDITION_PLACEHOLDER: &str = "<what this repo adds>";

/// Reads a baseline file; `Err` says what makes it invalid.
pub fn parse(text: &str) -> Result<RepoBaselineFile, String> {
    serde_norway::from_str(text).map_err(|error| format!("unreadable: {error}"))
}

/// The baseline file `text`, which names the release `from`, with `to`
/// instead and nothing else changed. `None` if it doesn't spell out `from`.
pub fn with_release(text: &str, from: &str, to: &str) -> Option<String> {
    let replaced = |(at, _): (usize, &str)| {
        let (before, after) = (&text[..at], &text[at + from.len()..]);
        format!("{before}{to}{after}")
    };
    let follows = |text: &String| parse(text).is_ok_and(|it| it.release.as_deref() == Some(to));
    text.match_indices(from).map(replaced).find(follows)
}

/// Rejects anything but a release tag, such as a branch.
fn release_tag<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<String>, D::Error> {
    let tag = String::deserialize(deserializer)?;
    if release::version(&tag).is_none() {
        return Err(de::Error::custom(format!(
            "`release: {tag}` names no release of baseline; write one like `release: v1.2.3`"
        )));
    }
    Ok(Some(tag))
}

/// Rejects a blank `layers:`: serde_norway reads it as `[]`, the opt-out.
fn explicit_layers<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Vec<String>, D::Error> {
    Option::deserialize(deserializer)?
        .ok_or_else(|| de::Error::custom("`layers` has no value; write `layers: []` to opt out"))
}

/// Rejects `targets: []`, which would leave a release nothing to build.
fn some_targets<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<Vec<Target>>, D::Error> {
    let targets: Option<Vec<Target>> = Option::deserialize(deserializer)?;
    if targets.as_ref().is_some_and(Vec::is_empty) {
        return Err(de::Error::custom(
            "`targets` is empty; list a target or remove the key for the default",
        ));
    }
    Ok(targets)
}

/// Rejects characters GitHub replaces on upload: the `.sha256` would keep the old name.
fn archive_name<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<String>, D::Error> {
    let name: Option<String> = Option::deserialize(deserializer)?;
    let Some(text) = &name else { return Ok(None) };
    if !text.contains("{{TARGET}}") {
        return Err(de::Error::custom(
            "`archive.name` lacks `{{TARGET}}`, so all archives would have the same name",
        ));
    }
    // "-" instead of nothing, which could join the rest to a placeholder.
    let filled = text.replace("{{VERSION}}", "-");
    let filled = filled.replace("{{TARGET}}", "-");
    if filled.contains(|c: char| !c.is_ascii_alphanumeric() && !"._-".contains(c)) {
        return Err(de::Error::custom(
            "`archive.name` may hold only letters, digits, `.`, `_` and `-` \
             besides `{{VERSION}}` and `{{TARGET}}`",
        ));
    }
    Ok(name)
}

/// Rejects control characters since the workflow separates paths with tabs.
fn archive_files<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<Vec<String>>, D::Error> {
    let files: Option<Vec<String>> = Option::deserialize(deserializer)?;
    let mut names = HashSet::new();
    for path in files.iter().flatten() {
        if unusable_path(path) {
            return Err(de::Error::custom(
                "`archive.files` has a path that is empty or has control characters",
            ));
        }
        let name = path.rsplit('/').next().unwrap_or(path);
        if !names.insert(name) {
            return Err(de::Error::custom(format!(
                "`archive.files` has two files named `{name}`"
            )));
        }
    }
    Ok(files)
}

fn release_notes<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<String>, D::Error> {
    let path: Option<String> = Option::deserialize(deserializer)?;
    if path.as_deref().is_some_and(unusable_path) {
        return Err(de::Error::custom(
            "`release-notes` is empty or has control characters",
        ));
    }
    Ok(path)
}

/// The release workflow rejects the same paths.
fn unusable_path(path: &str) -> bool {
    path.is_empty() || path.contains(char::is_control)
}

/// Rejects a path listed twice, whose last text would silently replace the
/// others, and one without a text.
fn one_text_per_path<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<BTreeMap<String, String>, D::Error> {
    let additions = serde_norway::Mapping::deserialize(deserializer)?;
    serde_norway::from_value(additions.into()).map_err(|error| {
        de::Error::custom(format!("`additions` needs a text for each path: {error}"))
    })
}

impl RepoBaselineFile {
    /// What is wrong with the release `repo` follows; `exists` tells whether
    /// a tag may be a release. Only a repo that opts out names none, and
    /// baseline: its own files change together with its workflows.
    pub fn release_problem(&self, repo: &Repo, exists: impl Fn(&str) -> bool) -> Option<String> {
        match &self.release {
            None if self.layers.is_empty() || repo.name == BASELINE_REPO => None,
            None => Some(
                "no `release`: name the release of baseline to follow, such as `release: v1.2.3`"
                    .to_string(),
            ),
            Some(release) if exists(release) => None,
            Some(release) => Some(format!("baseline has no release `{release}`")),
        }
    }

    /// What makes the declared layers invalid; `has_layer` tells whether the
    /// baseline defines a layer.
    pub fn layer_problems(&self, has_layer: impl Fn(&str) -> bool) -> Vec<String> {
        let mut seen = HashSet::new();
        let mut problems = Vec::new();
        for layer in &self.layers {
            if !seen.insert(layer) {
                problems.push(format!("duplicate layer `{layer}`"));
            } else if !has_layer(layer) {
                problems.push(format!("unknown layer `{layer}`"));
            }
        }
        if self.layers.first().is_some_and(|first| first != BASE_LAYER) {
            problems.push(format!("the first layer must be `{BASE_LAYER}`"));
        }
        problems
    }

    /// What makes the additions invalid; `takes` tells whether the file at a
    /// path takes any.
    pub fn addition_problems(&self, takes: impl Fn(&str) -> bool) -> Vec<String> {
        let refused = self.additions.keys().filter(|path| !takes(path));
        let problem = |path| {
            format!(
                "`{path}` takes no additions in the release and layers of this repo: fix the \
                 path, move to a release where it does, or remove it from `additions`"
            )
        };
        let mut problems: Vec<String> = refused.map(problem).collect();
        for (path, text) in &self.additions {
            if text.contains(ADDITION_PLACEHOLDER) {
                problems.push(format!(
                    "the additions to `{path}` still have the placeholder text"
                ));
            }
        }
        problems
    }

    /// What makes the exceptions invalid; `known` tells whether a check id is
    /// that of an item the repo's layers define or of a release.
    pub fn exception_problems(&self, known: impl Fn(&CheckId) -> bool) -> Vec<String> {
        let mut problems = Vec::new();
        for (index, exception) in self.exceptions.iter().enumerate() {
            let check = &exception.check;
            let earlier = &self.exceptions[..index];
            if earlier.iter().any(|other| other.check == *check) {
                problems.push(format!("more than one exception for `{check}`"));
            }
            if !known(check) {
                problems.push(format!(
                    "unknown check id `{check}`: no item of this repo's layers has it"
                ));
            } else if check.is_file() && exception.expected.is_some() {
                problems.push(format!(
                    "the exception for `{check}` has an `expected` value, but a file can \
                     only be ignored"
                ));
            } else if check.is_extra_ruleset() && exception.expected.is_some() {
                problems.push(format!(
                    "the exception for `{check}` has an `expected` value, but a ruleset \
                     besides the standard one can only be ignored"
                ));
            } else if check.is_release() && exception.expected.is_some() {
                problems.push(format!(
                    "the exception for `{check}` has an `expected` value, but a release \
                     can only be ignored"
                ));
            }
            match exception.reason.as_deref().map(str::trim) {
                None | Some("") => {
                    problems.push(format!("the exception for `{check}` has no reason"));
                }
                Some(REASON_PLACEHOLDER) => problems.push(format!(
                    "the exception for `{check}` still has the placeholder reason"
                )),
                Some(_) => {}
            }
        }
        problems
    }

    /// Whether an exception makes the check ignore the item `check_id`.
    pub fn ignores(&self, check_id: &CheckId) -> bool {
        self.exceptions
            .iter()
            .any(|exception| exception.check == *check_id && exception.expected.is_none())
    }

    /// Whether an exception declares the value to compare the item `check_id` with.
    pub fn expects(&self, check_id: &CheckId) -> bool {
        self.exceptions
            .iter()
            .any(|exception| exception.check == *check_id && exception.expected.is_some())
    }

    /// Replaces the baseline's value of each of `items`, all of one kind of
    /// item, with the `expected` value an exception declares for it. Returns
    /// what makes a declared value invalid.
    pub fn apply_expected<'a, V: DeserializeOwned + 'a>(
        &self,
        items: impl IntoIterator<Item = (CheckId, &'a mut V)>,
    ) -> Vec<String> {
        let mut problems = Vec::new();
        for (check_id, value) in items {
            let Some(declared) = self
                .exceptions
                .iter()
                .filter(|exception| exception.check == check_id)
                .find_map(|exception| exception.expected.clone())
            else {
                continue;
            };
            match serde_norway::from_value(declared) {
                Ok(declared) => *value = declared,
                Err(error) => problems.push(format!(
                    "the exception for `{check_id}` expects a value this item can't have: {error}"
                )),
            }
        }
        problems
    }
}

/// The layers of a repo that has no baseline file yet.
pub fn detect_layers(has_rust_marker: bool) -> Vec<String> {
    let mut layers = vec![BASE_LAYER.to_string()];
    if has_rust_marker {
        layers.push("rust".to_string());
    }
    layers
}

/// An `additions:` block, ready to paste, with an entry per path.
pub fn additions_snippet(paths: &[&str]) -> String {
    let entries = paths.iter().copied().map(additions_entry);
    format!("additions:\n{}", entries.collect::<String>())
}

/// The entry of [`additions_snippet`] for `path`, with a placeholder for the
/// text.
pub fn additions_entry(path: &str) -> String {
    format!("  {path}: |\n    {ADDITION_PLACEHOLDER}\n")
}

/// An `exceptions:` block, ready to paste, with an entry per check id;
/// each entry has a placeholder for the reason. An entry with an
/// `expected` value compares the item with it instead of ignoring it.
pub fn exceptions_snippet(entries: &[(CheckId, Option<String>)]) -> String {
    let mut snippet = String::from("exceptions:\n");
    for (check_id, expected) in entries {
        // Quoted where needed: a ruleset's name may hold `: ` or ` #`.
        let check = serde_norway::to_string(&check_id.to_string()).expect("strings serialize");
        snippet.push_str(&format!("  - check: {}\n", check.trim_end()));
        if let Some(expected) = expected {
            snippet.push_str(&format!("    expected: {expected}\n"));
        }
        snippet.push_str(&format!("    reason: {REASON_PLACEHOLDER}\n"));
    }
    snippet
}

impl fmt::Display for RepoStatus {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            RepoStatus::New => "New repo",
            RepoStatus::Adopted => "Adopted repo",
        })
    }
}
