//! Baseline definition: loads the layers and renders their files for a repo.
//!
//! The definition is a directory: `layers/<layer>/{synced,starter}/<path>`.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, bail};

pub struct Definition {
    layers: BTreeMap<String, Vec<DefinedFile>>,
}

struct DefinedFile {
    /// Where the file goes in a repo.
    path: String,
    kind: FileKind,
    content: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileKind {
    /// Must match the baseline's version, rendered for the repo.
    Synced,
    /// Must exist; its content is never compared.
    Starter,
}

/// A file a repo must have, rendered for that repo.
pub struct ExpectedFile {
    pub path: String,
    pub kind: FileKind,
    pub content: String,
}

impl Definition {
    pub fn load(root: &Path) -> anyhow::Result<Self> {
        let mut definition = Self {
            layers: BTreeMap::new(),
        };
        for entry in read_dir(&root.join("layers"))? {
            let (name, path) = entry?;
            let files = Self::load_layer(&path)?;
            definition.layers.insert(name, files);
        }
        Ok(definition)
    }

    /// The files a repo must have under `layers`. When two layers define the
    /// same path, the later layer wins.
    pub fn render(&self, layers: &[String]) -> anyhow::Result<Vec<ExpectedFile>> {
        let mut expected = BTreeMap::new();
        for layer in layers {
            let files = self
                .layers
                .get(layer)
                .with_context(|| format!("the baseline definition has no layer {layer}"))?;
            for file in files {
                let rendered = ExpectedFile {
                    path: file.path.clone(),
                    kind: file.kind,
                    content: file.content.clone(),
                };
                expected.insert(file.path.clone(), rendered);
            }
        }
        Ok(expected.into_values().collect())
    }

    fn load_layer(dir: &Path) -> anyhow::Result<Vec<DefinedFile>> {
        let mut files = Vec::new();
        for entry in read_dir(dir)? {
            let (kind_dir, path) = entry?;
            let kind = match kind_dir.as_str() {
                "synced" => FileKind::Synced,
                "starter" => FileKind::Starter,
                _ => bail!("unexpected {} in the baseline definition", path.display()),
            };
            let mut tree = Vec::new();
            read_tree(&path, "", &mut tree)?;
            for (path, source) in tree {
                if files.iter().any(|file: &DefinedFile| file.path == path) {
                    bail!("{path} is both synced and starter in {}", dir.display());
                }
                files.push(DefinedFile {
                    path,
                    kind,
                    content: source,
                });
            }
        }
        Ok(files)
    }
}

/// Collects every file below `dir` as (`/` separated path, content).
fn read_tree(dir: &Path, prefix: &str, files: &mut Vec<(String, String)>) -> anyhow::Result<()> {
    for entry in read_dir(dir)? {
        let (name, path) = entry?;
        let relative = format!("{prefix}{name}");
        if path.is_dir() {
            read_tree(&path, &format!("{relative}/"), files)?;
        } else {
            let content =
                fs::read_to_string(&path).with_context(|| format!("reading {}", path.display()))?;
            files.push((relative, content));
        }
    }
    Ok(())
}

/// The entries of `dir` as (file name, path).
fn read_dir(dir: &Path) -> anyhow::Result<impl Iterator<Item = anyhow::Result<(String, PathBuf)>>> {
    let entries = fs::read_dir(dir).with_context(|| format!("reading {}", dir.display()))?;
    Ok(entries.map(|entry| {
        let entry = entry?;
        let name = entry
            .file_name()
            .into_string()
            .map_err(|name| anyhow::anyhow!("file name {name:?} is not UTF-8"))?;
        Ok((name, entry.path()))
    }))
}
