//! Baseline definition: loads the layers and renders their files for a repo.
//!
//! The definition is a directory:
//! `layers/<layer>/{synced,starter,caller}/<path>`.
//! A file whose name ends in `.jinja` is a template, rendered for each repo
//! and placed at its path without the suffix; any other file is used as is.
//! `layers/<layer>/settings.yml` maps setting names to the values a repo
//! with that layer must have. `layers/<layer>/retired.yml` lists the files
//! a repo with that layer must not have. `layers/<layer>/ruleset.json` is
//! the ruleset a repo with that layer must have, as GitHub's REST API takes
//! it. `layers/<layer>/groups.yml` lists the layer's file groups.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, bail};
use minijinja::syntax::SyntaxConfig;
use minijinja::value::Value;
use minijinja::{AutoEscape, Environment, UndefinedBehavior, context};
use serde::Deserialize;

use crate::github::{Repo, Setting, SettingValue};

const TEMPLATE_SUFFIX: &str = ".jinja";

const SETTINGS_FILE: &str = "settings.yml";

const RETIRED_LIST: &str = "retired.yml";

const RULESET_FILE: &str = "ruleset.json";

const GROUPS_LIST: &str = "groups.yml";

pub struct Definition {
    layers: BTreeMap<String, Vec<DefinedFile>>,
    /// Each layer's `settings.yml`, by layer.
    settings: BTreeMap<String, BTreeMap<Setting, SettingValue>>,
    /// Each layer's `retired.yml`, by layer.
    retired: BTreeMap<String, Vec<RetiredFile>>,
    /// Each layer's `ruleset.json`, by layer.
    rulesets: BTreeMap<String, serde_json::Value>,
    /// Each layer's `groups.yml`, by layer.
    groups: BTreeMap<String, Vec<FileGroup>>,
    templates: Environment<'static>,
}

struct DefinedFile {
    /// Where the file goes in a repo.
    path: String,
    kind: FileKind,
    content: Content,
}

enum Content {
    Verbatim(String),
    /// The name of a template in `Definition::templates`.
    Template(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum FileKind {
    /// Must match the baseline's version, rendered for the repo.
    Synced,
    /// Must exist; its content is never compared.
    Starter,
    /// A synced workflow calling a reusable workflow of `baseline`: must
    /// match the baseline's version except for the release it pins.
    Caller,
}

/// The kind's directory in a layer.
impl fmt::Display for FileKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            FileKind::Synced => "synced",
            FileKind::Starter => "starter",
            FileKind::Caller => "caller",
        })
    }
}

/// A file a repo must have, rendered for that repo.
pub struct ExpectedFile {
    pub path: String,
    pub kind: FileKind,
    pub content: String,
    /// Whether the check keeps it in sync and its template has a place for
    /// the repo's additions.
    pub takes_additions: bool,
}

/// A file a repo must not have.
#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RetiredFile {
    pub path: String,
    /// The file that replaces it, if the baseline renamed it.
    pub replaced_by: Option<String>,
}

/// Synced files that only work together. An adopted repo gets their PRs
/// as one stack.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FileGroup {
    /// Their paths in the repo, in the order their PRs stack: each after
    /// the files it depends on.
    pub files: Vec<String>,
}

impl Definition {
    pub fn load(root: &Path) -> anyhow::Result<Self> {
        let mut definition = Self {
            layers: BTreeMap::new(),
            settings: BTreeMap::new(),
            retired: BTreeMap::new(),
            rulesets: BTreeMap::new(),
            groups: BTreeMap::new(),
            templates: template_environment()?,
        };
        for entry in read_dir(&root.join("layers"))? {
            let (name, path) = entry?;
            let files = definition.load_layer(&name, &path)?;
            definition.layers.insert(name, files);
        }
        Ok(definition)
    }

    /// Whether the baseline defines the layer `name`.
    pub fn has_layer(&self, name: &str) -> bool {
        self.layers.contains_key(name)
    }

    /// Whether any layer has a caller.
    pub fn has_callers(&self) -> bool {
        self.layers
            .values()
            .flatten()
            .any(|file| file.kind == FileKind::Caller)
    }

    /// The files `repo` must have under `layers`. When two layers define the
    /// same path, the later layer wins. Templates see `baseline_release`,
    /// the release callers pin; without one, a template using it fails.
    /// `additions` maps paths to the repo's texts; a template sees as
    /// `additions` only the text for its own file, without whitespace at its
    /// end, or an empty one.
    pub fn render(
        &self,
        repo: &Repo,
        layers: &[String],
        baseline_release: Option<&str>,
        additions: &BTreeMap<String, String>,
    ) -> anyhow::Result<Vec<ExpectedFile>> {
        let context = context! {
            owner => &repo.owner,
            repo => &repo.name,
            layers => Value::from_iter(layers.iter().cloned()),
            baseline_release => baseline_release.map_or(Value::UNDEFINED, Value::from),
        };
        let mut expected = BTreeMap::new();
        for layer in layers {
            let files = self
                .layers
                .get(layer)
                .with_context(|| format!("the baseline definition has no layer {layer}"))?;
            for file in files {
                let (content, takes_additions) = match &file.content {
                    Content::Verbatim(content) => (content.clone(), false),
                    Content::Template(name) => {
                        let template = self.templates.get_template(name)?;
                        let added = additions.get(&file.path).map_or("", String::as_str);
                        let content = template
                            .render(context! {
                                additions => added.trim_end(),
                                ..context.clone()
                            })
                            .with_context(|| format!("rendering {name} for {}", repo.name))?;
                        let variables = template.undeclared_variables(false);
                        // Nobody would notice later changes to those of a starter file.
                        let synced = file.kind != FileKind::Starter;
                        (content, synced && variables.contains("additions"))
                    }
                };
                let rendered = ExpectedFile {
                    path: file.path.clone(),
                    kind: file.kind,
                    content,
                    takes_additions,
                };
                expected.insert(file.path.clone(), rendered);
            }
        }
        Ok(expected.into_values().collect())
    }

    /// The settings a repo with `layers` must have. When two layers set the
    /// same setting, the later layer wins.
    pub fn settings(&self, layers: &[String]) -> BTreeMap<Setting, SettingValue> {
        layers
            .iter()
            .filter_map(|layer| self.settings.get(layer))
            .flatten()
            .map(|(setting, value)| (*setting, value.clone()))
            .collect()
    }

    /// The files a repo with `layers` must not have, by path.
    pub fn retired(&self, layers: &[String]) -> Vec<RetiredFile> {
        let retired: BTreeMap<&str, &RetiredFile> = layers
            .iter()
            .filter_map(|layer| self.retired.get(layer))
            .flatten()
            .map(|file| (file.path.as_str(), file))
            .collect();
        retired.into_values().cloned().collect()
    }

    /// The ruleset a repo with `layers` must have, if any: the last layer's
    /// that has one.
    pub fn ruleset(&self, layers: &[String]) -> Option<&serde_json::Value> {
        layers
            .iter()
            .rev()
            .find_map(|layer| self.rulesets.get(layer))
    }

    /// The file groups of a repo with `layers`, layer by layer. A later layer
    /// making a group's file a starter fails, like a starter in a group.
    pub fn groups(&self, layers: &[String]) -> anyhow::Result<Vec<&FileGroup>> {
        let mut groups = Vec::new();
        for (index, layer) in layers.iter().enumerate() {
            for group in self.groups.get(layer).into_iter().flatten() {
                for later in &layers[index + 1..] {
                    let mut files = self.layers.get(later).into_iter().flatten();
                    let starter = |file: &&DefinedFile| {
                        file.kind == FileKind::Starter && group.files.contains(&file.path)
                    };
                    if let Some(file) = files.find(starter) {
                        bail!(
                            "layer {layer} groups {}, which layer {later} makes a starter",
                            file.path
                        );
                    }
                }
                groups.push(group);
            }
        }
        Ok(groups)
    }

    fn load_layer(&mut self, layer: &str, dir: &Path) -> anyhow::Result<Vec<DefinedFile>> {
        let mut files = Vec::new();
        for entry in read_dir(dir)? {
            let (kind_dir, path) = entry?;
            let kind = match kind_dir.as_str() {
                "synced" => FileKind::Synced,
                "starter" => FileKind::Starter,
                "caller" => FileKind::Caller,
                SETTINGS_FILE => {
                    let text = fs::read_to_string(&path)
                        .with_context(|| format!("reading {}", path.display()))?;
                    let settings = serde_norway::from_str(&text)
                        .with_context(|| format!("parsing {}", path.display()))?;
                    self.settings.insert(layer.to_string(), settings);
                    continue;
                }
                RETIRED_LIST => {
                    let text = fs::read_to_string(&path)
                        .with_context(|| format!("reading {}", path.display()))?;
                    let retired = serde_norway::from_str(&text)
                        .with_context(|| format!("parsing {}", path.display()))?;
                    self.retired.insert(layer.to_string(), retired);
                    continue;
                }
                RULESET_FILE => {
                    let text = fs::read_to_string(&path)
                        .with_context(|| format!("reading {}", path.display()))?;
                    let ruleset = serde_json::from_str(&text)
                        .with_context(|| format!("parsing {}", path.display()))?;
                    self.rulesets.insert(layer.to_string(), ruleset);
                    continue;
                }
                GROUPS_LIST => {
                    let text = fs::read_to_string(&path)
                        .with_context(|| format!("reading {}", path.display()))?;
                    let groups = serde_norway::from_str(&text)
                        .with_context(|| format!("parsing {}", path.display()))?;
                    self.groups.insert(layer.to_string(), groups);
                    continue;
                }
                _ => bail!("unexpected {} in the baseline definition", path.display()),
            };
            let mut tree = Vec::new();
            read_tree(&path, "", &mut tree)?;
            for (path, source) in tree {
                let file = match path.strip_suffix(TEMPLATE_SUFFIX) {
                    Some(target) => {
                        let name = format!("layers/{layer}/{kind_dir}/{path}");
                        self.templates
                            .add_template_owned(name.clone(), source)
                            .with_context(|| format!("parsing {name}"))?;
                        DefinedFile {
                            path: target.to_string(),
                            kind,
                            content: Content::Template(name),
                        }
                    }
                    None => DefinedFile {
                        path,
                        kind,
                        content: Content::Verbatim(source),
                    },
                };
                if let Some(other) = files
                    .iter()
                    .find(|other: &&DefinedFile| other.path == file.path)
                {
                    let (first, second) = (other.kind.min(kind), other.kind.max(kind));
                    bail!(
                        "{} is both {first} and {second} in {}",
                        file.path,
                        dir.display()
                    );
                }
                files.push(file);
            }
        }
        let groups = self.groups.get(layer).into_iter().flatten();
        let mut grouped = BTreeSet::new();
        for path in groups.flat_map(|group| &group.files) {
            if !grouped.insert(path) {
                bail!("{} names {path} twice", dir.join(GROUPS_LIST).display());
            }
            let synced = |file: &DefinedFile| file.path == *path && file.kind != FileKind::Starter;
            if !files.iter().any(synced) {
                bail!(
                    "{} names {path}, which layer {layer} doesn't sync",
                    dir.join(GROUPS_LIST).display()
                );
            }
        }
        Ok(files)
    }
}

/// Templates fail on undefined variables, never escape, keep their final
/// newline, and drop the newline and indentation around block tags so YAML
/// stays readable.
fn template_environment() -> anyhow::Result<Environment<'static>> {
    let mut env = Environment::new();
    env.set_undefined_behavior(UndefinedBehavior::Strict);
    env.set_auto_escape_callback(|_| AutoEscape::None);
    env.set_syntax(
        SyntaxConfig::builder()
            .keep_trailing_newline(true)
            .trim_blocks(true)
            .lstrip_blocks(true)
            .build()?,
    );
    Ok(env)
}

/// Collects every file below `dir` as (`/` separated path, content with LF
/// line endings).
fn read_tree(dir: &Path, prefix: &str, files: &mut Vec<(String, String)>) -> anyhow::Result<()> {
    for entry in read_dir(dir)? {
        let (name, path) = entry?;
        let relative = format!("{prefix}{name}");
        if path.is_dir() {
            read_tree(&path, &format!("{relative}/"), files)?;
        } else {
            let content =
                fs::read_to_string(&path).with_context(|| format!("reading {}", path.display()))?;
            // A Windows checkout (core.autocrlf) has CRLF; repos get the LF git stores.
            files.push((relative, content.replace("\r\n", "\n")));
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

#[cfg(test)]
mod ci_files;
#[cfg(test)]
mod real_layers;
