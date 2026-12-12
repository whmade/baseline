//! Repo baseline file: the `.github/baseline.yml` declaring a repo's layers.

use std::fmt;

use anyhow::Context;
use serde::Deserialize;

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
    pub layers: Vec<String>,
}

pub fn parse(text: &str) -> anyhow::Result<RepoBaselineFile> {
    serde_norway::from_str(text).with_context(|| format!("parsing {PATH}"))
}

/// The layers of a repo that has no baseline file yet.
pub fn detect_layers(has_rust_marker: bool) -> Vec<String> {
    let mut layers = vec!["base".to_string()];
    if has_rust_marker {
        layers.push("rust".to_string());
    }
    layers
}

impl fmt::Display for RepoStatus {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            RepoStatus::New => "New repo",
            RepoStatus::Adopted => "Adopted repo",
        })
    }
}
