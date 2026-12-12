//! How to change each setting: where in the GitHub UI, and with which
//! `gh api` command.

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
        }
    }

    /// The command that gives `repo` this setting's `value`. `-F` sends
    /// `true` and `false` as JSON booleans.
    pub fn gh_api_command(self, repo: &Repo, value: &SettingValue) -> String {
        let (owner, name) = (&repo.owner, &repo.name);
        format!(
            "gh api -X PATCH repos/{owner}/{name} -F {}={value}",
            self.name()
        )
    }
}
