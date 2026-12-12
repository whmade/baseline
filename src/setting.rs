//! How to change each setting: where in the GitHub UI, and with which
//! `gh api` command.

use std::collections::BTreeMap;

use crate::github::{Repo, Setting, SettingValue};

impl Setting {
    pub fn ui_location(self) -> &'static str {
        match self {
            Setting::HasWiki => r#"Settings > General > Features > "Wikis""#,
            Setting::HasProjects => r#"Settings > General > Features > "Projects""#,
            Setting::AllowMergeCommit => {
                r#"Settings > General > Pull Requests > "Allow merge commits""#
            }
            Setting::AllowSquashMerge => {
                r#"Settings > General > Pull Requests > "Allow squash merging""#
            }
            Setting::SquashMergeCommitTitle | Setting::SquashMergeCommitMessage => {
                r#"Settings > General > Pull Requests > "Allow squash merging" > default commit message"#
            }
            Setting::AllowRebaseMerge => {
                r#"Settings > General > Pull Requests > "Allow rebase merging""#
            }
            Setting::AllowUpdateBranch => {
                r#"Settings > General > Pull Requests > "Always suggest updating pull request branches""#
            }
            Setting::AllowAutoMerge => r#"Settings > General > Pull Requests > "Allow auto-merge""#,
            Setting::DeleteBranchOnMerge => {
                r#"Settings > General > Pull Requests > "Automatically delete head branches""#
            }
            Setting::DefaultWorkflowPermissions => {
                r#"Settings > Actions > General > "Workflow permissions""#
            }
            Setting::PrivateVulnerabilityReporting => {
                r#"Settings > Advanced Security > "Private vulnerability reporting""#
            }
            Setting::DependabotAlerts => r#"Settings > Advanced Security > "Dependabot alerts""#,
            Setting::DependabotSecurityUpdates => {
                r#"Settings > Advanced Security > "Dependabot security updates""#
            }
            Setting::SecretScanning => r#"Settings > Advanced Security > "Secret Protection""#,
            Setting::SecretScanningPushProtection => {
                r#"Settings > Advanced Security > "Secret Protection" > "Push protection""#
            }
        }
    }

    /// The command that gives `repo` this setting's `value`. `expected` are
    /// all prescribed values, for settings GitHub only changes together.
    pub fn gh_api_command(
        self,
        repo: &Repo,
        value: &SettingValue,
        expected: &BTreeMap<Setting, SettingValue>,
    ) -> String {
        let path = format!("repos/{}/{}", repo.owner, repo.name);
        let field = self.field(value);
        match self {
            Setting::SquashMergeCommitMessage => {
                // GitHub requires the title whenever the message is set.
                let title = Setting::SquashMergeCommitTitle;
                let title = match expected.get(&title) {
                    Some(value) => title.field(value),
                    None => format!("-f {0}=$(gh api {path} --jq .{0})", title.name()),
                };
                format!("gh api -X PATCH {path} {title} {field}")
            }
            Setting::DefaultWorkflowPermissions => {
                format!("gh api -X PUT {path}/actions/permissions/workflow {field}")
            }
            Setting::PrivateVulnerabilityReporting => {
                toggle(&path, "private-vulnerability-reporting", value)
            }
            Setting::DependabotAlerts => toggle(&path, "vulnerability-alerts", value),
            Setting::DependabotSecurityUpdates => toggle(&path, "automated-security-fixes", value),
            Setting::SecretScanning | Setting::SecretScanningPushProtection => {
                let name = self.name();
                format!("gh api -X PATCH {path} -f 'security_and_analysis[{name}][status]={value}'")
            }
            _ => format!("gh api -X PATCH {path} {field}"),
        }
    }

    /// The setting as a `gh api` field: `-F` sends `true` and `false` as JSON
    /// booleans, `-f` sends a string.
    fn field(self, value: &SettingValue) -> String {
        let flag = match value {
            SettingValue::Bool(_) => "-F",
            SettingValue::Text(_) => "-f",
        };
        format!("{flag} {}={value}", self.name())
    }
}

/// The command that turns the feature at `endpoint` below `path` on with
/// `PUT` or off with `DELETE`.
fn toggle(path: &str, endpoint: &str, value: &SettingValue) -> String {
    let method = match value {
        SettingValue::Bool(true) => "PUT",
        _ => "DELETE",
    };
    format!("gh api -X {method} {path}/{endpoint}")
}
