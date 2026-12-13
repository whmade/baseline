//! Drift engine: compares the rendered baseline with a repo's actual state.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use serde_json::Value;

use crate::check_id::CheckId;
use crate::definition::{ExpectedFile, FileKind, RetiredFile};
use crate::github::{Ruleset, Setting, SettingValue};
use crate::ruleset;

/// What a repo actually has.
#[derive(Default)]
pub struct RepoState {
    /// Files on the default branch, by path.
    pub files: BTreeMap<String, String>,
    /// What GitHub returned for each setting the check read.
    pub settings: BTreeMap<Setting, Option<SettingValue>>,
    /// Settings GitHub refused to return because of the org's plan.
    pub refused: BTreeSet<Setting>,
    pub private: bool,
}

/// An item the check can't compare on this repo, so it reports nothing
/// for it.
pub struct Warning {
    pub check_id: CheckId,
}

impl fmt::Display for Warning {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "Warning: {} not checked: GitHub Free doesn't offer it on private repos",
            self.check_id
        )
    }
}

/// Whether GitHub Free hides the setting on private repos, whatever the
/// repo has.
fn hidden_by_free_plan(setting: Setting) -> bool {
    matches!(
        setting,
        Setting::AllowAutoMerge
            | Setting::PrivateVulnerabilityReporting
            | Setting::SecretScanning
            | Setting::SecretScanningPushProtection
    )
}

/// A difference between a repo and the baseline.
pub enum Drift {
    /// A synced or starter file doesn't exist; `expected` is its rendered
    /// content.
    MissingFile { path: String, expected: String },
    /// A synced file's content differs from `expected`, the rendered one.
    ChangedFile { path: String, expected: String },
    /// A retired file exists.
    RetiredFile {
        path: String,
        replaced_by: Option<String>,
    },
    /// A setting has another value than the baseline's, or none.
    ChangedSetting {
        setting: Setting,
        expected: SettingValue,
        actual: Option<SettingValue>,
    },
    /// An item of the standard ruleset has another value than the
    /// baseline's, or the repo lacks it.
    ChangedRulesetItem {
        /// The item's name, its check id without `ruleset:`.
        item: String,
        expected: Value,
        actual: Option<Value>,
        /// How to give the repo the whole standard ruleset.
        fix: ruleset::Fix,
    },
    /// A branch ruleset of the repo's own exists besides the standard one.
    ExtraRuleset { name: String, id: u64 },
}

impl Drift {
    pub fn check_id(&self) -> CheckId {
        match self {
            Drift::MissingFile { path, .. }
            | Drift::ChangedFile { path, .. }
            | Drift::RetiredFile { path, .. } => CheckId::file(path),
            Drift::ChangedSetting { setting, .. } => CheckId::setting(*setting),
            Drift::ChangedRulesetItem { item, .. } => CheckId::ruleset(item),
            Drift::ExtraRuleset { name, .. } => CheckId::extra_ruleset(name),
        }
    }

    /// The file that replaces a retired file, if any.
    pub fn replaced_by(&self) -> Option<&str> {
        match self {
            Drift::RetiredFile { replaced_by, .. } => replaced_by.as_deref(),
            _ => None,
        }
    }

    /// Whether the drift is a setting's; a ruleset item is a setting too.
    pub fn is_setting(&self) -> bool {
        matches!(
            self,
            Drift::ChangedSetting { .. }
                | Drift::ChangedRulesetItem { .. }
                | Drift::ExtraRuleset { .. }
        )
    }
}

impl fmt::Display for Drift {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let what = match self {
            Drift::MissingFile { .. } => "missing".to_string(),
            Drift::ChangedFile { .. } => "differs".to_string(),
            Drift::RetiredFile { .. } => "retired".to_string(),
            Drift::ChangedSetting {
                expected, actual, ..
            } => match actual {
                Some(actual) => format!("expected {expected}, actual {actual}"),
                None => format!("expected {expected}, actual none"),
            },
            Drift::ChangedRulesetItem { actual: None, .. } => "missing".to_string(),
            Drift::ChangedRulesetItem { .. } => "differs".to_string(),
            Drift::ExtraRuleset { .. } => "exists".to_string(),
        };
        write!(f, "{} ({what})", self.check_id())
    }
}

pub fn detect(
    expected: &[ExpectedFile],
    expected_settings: &BTreeMap<Setting, SettingValue>,
    actual: &RepoState,
) -> (Vec<Drift>, Vec<Warning>) {
    let mut drifts: Vec<Drift> = expected
        .iter()
        .filter_map(|file| {
            let path = file.path.clone();
            let expected = file.content.clone();
            match actual.files.get(&file.path) {
                None => Some(Drift::MissingFile { path, expected }),
                Some(content) if differs(file, content) => {
                    Some(Drift::ChangedFile { path, expected })
                }
                Some(_) => None,
            }
        })
        .collect();
    let mut warnings = Vec::new();
    for (&setting, expected) in expected_settings {
        let value = actual.settings.get(&setting).cloned().flatten();
        if value.as_ref() == Some(expected) {
            continue;
        }
        if actual.refused.contains(&setting) || (actual.private && hidden_by_free_plan(setting)) {
            let check_id = CheckId::setting(setting);
            warnings.push(Warning { check_id });
        } else {
            drifts.push(Drift::ChangedSetting {
                setting,
                expected: expected.clone(),
                actual: value,
            });
        }
    }
    (drifts, warnings)
}

/// The `retired` files that `actual` has.
pub fn detect_retired(retired: &[RetiredFile], actual: &RepoState) -> Vec<Drift> {
    retired
        .iter()
        .filter(|file| actual.files.contains_key(&file.path))
        .map(|file| Drift::RetiredFile {
            path: file.path.clone(),
            replaced_by: file.replaced_by.clone(),
        })
        .collect()
}

/// A warning for each item of the `standard` ruleset, when GitHub refused
/// to read the repo's rulesets because of the org's plan.
pub fn refused_ruleset(standard: &Value) -> Vec<Warning> {
    let items = ruleset::items(standard).into_iter();
    let check_ids = items.map(|(item, _)| CheckId::ruleset(&item));
    check_ids.map(|check_id| Warning { check_id }).collect()
}

/// The repo's own branch rulesets among `rulesets`, besides the `standard` one.
pub fn detect_extra_rulesets(standard: &Value, rulesets: &[Ruleset]) -> Vec<Drift> {
    rulesets
        .iter()
        .filter(|Ruleset { body, .. }| {
            body["target"] == "branch"
                && body["source_type"] == "Repository"
                && body["name"] != standard["name"]
        })
        .map(|Ruleset { id, body }| Drift::ExtraRuleset {
            name: body["name"].as_str().unwrap_or_default().to_string(),
            id: *id,
        })
        .collect()
}

/// Compares each item of the `standard` ruleset with the repo's ruleset of
/// the same name among `rulesets`; without one, every item is missing. The
/// fix keeps the `ignored` items as the repo has them.
pub fn detect_ruleset(
    standard: &Value,
    rulesets: &[Ruleset],
    ignored: impl Fn(&CheckId) -> bool,
) -> Vec<Drift> {
    let existing = ruleset::find(standard, rulesets);
    let mut sent = standard.clone();
    for (item, _) in ruleset::items(standard) {
        if ignored(&CheckId::ruleset(&item)) {
            ruleset::keep_item(&mut sent, &item, existing.map(|existing| &existing.body));
        }
    }
    let fix = ruleset::Fix {
        standard: sent,
        existing: existing.map(|existing| existing.id),
    };
    ruleset::items(standard)
        .into_iter()
        .filter_map(|(item, expected)| {
            let actual = existing.and_then(|existing| ruleset::item(&existing.body, &item));
            let drifted = !actual
                .as_ref()
                .is_some_and(|actual| ruleset::matches(&expected, actual));
            drifted.then(|| Drift::ChangedRulesetItem {
                item,
                expected,
                actual,
                fix: fix.clone(),
            })
        })
        .collect()
}

/// Whether `actual`, the content of an existing file, differs from the
/// rendered `file`. A caller pinned to another release doesn't: Dependabot
/// owns the pin.
fn differs(file: &ExpectedFile, actual: &str) -> bool {
    match file.kind {
        FileKind::Starter => false,
        FileKind::Synced => !same_text(actual, &file.content),
        FileKind::Caller => !same_text(&without_pins(actual), &without_pins(&file.content)),
    }
}

/// Treats CRLF and LF line endings as equal.
pub fn same_text(actual: &str, expected: &str) -> bool {
    actual.replace("\r\n", "\n") == expected.replace("\r\n", "\n")
}

/// `workflow` without the release of each call of a `baseline` workflow
/// (`uses: whmade/baseline/.github/workflows/<file>@<release>`): the line
/// ends at the `@`, so a version comment next to the pin goes too. A call
/// pinned to anything but a release, like `@main`, keeps its ref.
fn without_pins(workflow: &str) -> String {
    let lines: Vec<&str> = workflow.split('\n').map(without_pin).collect();
    lines.join("\n")
}

fn without_pin(line: &str) -> &str {
    const CALL: &str = "/baseline/.github/workflows/";
    let pin = line
        .find(CALL)
        .and_then(|call| line[call..].find('@').map(|at| call + at + 1))
        .filter(|&pin| {
            line[pin..]
                .split_whitespace()
                .next()
                .is_some_and(is_release)
        });
    pin.map_or(line, |pin| &line[..pin])
}

/// Whether `reference` is a release tag like `v1.2.3`.
fn is_release(reference: &str) -> bool {
    let Some(version) = reference.strip_prefix('v') else {
        return false;
    };
    let numbers: Vec<&str> = version.split('.').collect();
    numbers.len() == 3
        && numbers
            .iter()
            .all(|number| !number.is_empty() && number.bytes().all(|byte| byte.is_ascii_digit()))
}
