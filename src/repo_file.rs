//! Repo baseline file: the `.github/baseline.yml` declaring a repo's layers.

use std::collections::HashSet;
use std::fmt;

use serde::{Deserialize, Deserializer, de};

use crate::check_id::CheckId;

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

#[derive(Deserialize)]
pub struct RepoBaselineFile {
    #[serde(deserialize_with = "explicit_layers")]
    pub layers: Vec<String>,
}

/// The layer every repo's layers start with.
const BASE_LAYER: &str = "base";

/// Reads a baseline file; `Err` says what makes it invalid.
pub fn parse(text: &str) -> Result<RepoBaselineFile, String> {
    serde_norway::from_str(text).map_err(|error| format!("unreadable: {error}"))
}

/// Rejects a blank `layers:`: serde_norway reads it as `[]`, the opt-out.
fn explicit_layers<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Vec<String>, D::Error> {
    Option::deserialize(deserializer)?
        .ok_or_else(|| de::Error::custom("`layers` has no value; write `layers: []` to opt out"))
}

impl RepoBaselineFile {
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
}

/// The layers of a repo that has no baseline file yet.
pub fn detect_layers(has_rust_marker: bool) -> Vec<String> {
    let mut layers = vec![BASE_LAYER.to_string()];
    if has_rust_marker {
        layers.push("rust".to_string());
    }
    layers
}

/// An `exceptions:` block, ready to paste, with an entry per check id;
/// each entry has a placeholder for the reason. An entry with an
/// `expected` value compares the item with it instead of ignoring it.
pub fn exceptions_snippet(entries: &[(CheckId, Option<String>)]) -> String {
    let mut snippet = String::from("exceptions:\n");
    for (check_id, expected) in entries {
        snippet.push_str(&format!("  - check: {check_id}\n"));
        if let Some(expected) = expected {
            snippet.push_str(&format!("    expected: {expected}\n"));
        }
        snippet.push_str("    reason: <why this repo differs>\n");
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
