//! Drift engine: compares the rendered baseline with a repo's actual state.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use crate::check_id::CheckId;
use crate::definition::{ExpectedFile, FileKind};
use crate::github::{Setting, SettingValue};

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
    /// A setting has another value than the baseline's, or none.
    ChangedSetting {
        setting: Setting,
        expected: SettingValue,
        actual: Option<SettingValue>,
    },
}

impl Drift {
    pub fn check_id(&self) -> CheckId {
        match self {
            Drift::MissingFile { path, .. } | Drift::ChangedFile { path, .. } => {
                CheckId::file(path)
            }
            Drift::ChangedSetting { setting, .. } => CheckId::setting(*setting),
        }
    }

    pub fn is_setting(&self) -> bool {
        matches!(self, Drift::ChangedSetting { .. })
    }
}

impl fmt::Display for Drift {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let what = match self {
            Drift::MissingFile { .. } => "missing".to_string(),
            Drift::ChangedFile { .. } => "differs".to_string(),
            Drift::ChangedSetting {
                expected, actual, ..
            } => match actual {
                Some(actual) => format!("expected {expected}, actual {actual}"),
                None => format!("expected {expected}, actual none"),
            },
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
                Some(content)
                    if file.kind == FileKind::Synced && !same_text(content, &file.content) =>
                {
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

/// Treats CRLF and LF line endings as equal.
fn same_text(actual: &str, expected: &str) -> bool {
    actual.replace("\r\n", "\n") == expected.replace("\r\n", "\n")
}
