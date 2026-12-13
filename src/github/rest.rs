//! The GitHub port on GitHub's REST API, acting as whoever the token belongs to.

use std::collections::BTreeMap;
use std::env;
use std::process;
use std::time::Duration;

use anyhow::{Context, anyhow, bail};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use ureq::http::{self, Method};

use super::{
    BranchUpdate, CheckRun, Commit, CommitStatus, GitHub, HeadMoved, Issue, MOST_LISTED_FILES,
    MergeRefused, NewPullRequest, Opened, PullRequest, PullRequestCommit, RefusedByPlan, Repo,
    Ruleset, Setting, SettingValue, StackedPullRequest, Visibility, check_stack_size,
    marked_message, numbered, partway,
};

#[cfg(test)]
mod tests;

const API: &str = "https://api.github.com";
const JSON: &str = "application/vnd.github+json";
/// Asks the contents API for a file's bytes instead of JSON around them.
const RAW: &str = "application/vnd.github.raw+json";
/// The start of GitHub Free's 403 for a feature it lacks on a private repo
/// (probe of git-foo); it says "Pro" for an org too.
const PLAN_REFUSAL: &str = "Upgrade to GitHub Pro or make this repository public";
/// GitHub's 404 message when a repo's Dependabot alerts are off; a plain
/// "Not Found" means the token can't see them.
const ALERTS_DISABLED: &str = "Vulnerability alerts are disabled.";
/// The start of the contents API's 404 for a ref naming no commit; a missing
/// file's is "Not Found".
const NO_COMMIT: &str = "No commit found for the ref";
/// The git mode of a file that isn't executable, as every baseline file is.
const FILE_MODE: &str = "100644";

/// The org `owner` on github.com.
pub struct RestOrg {
    owner: String,
    transport: Box<dyn Transport>,
    /// Refuses every request but `GET`, so a dry run can't change GitHub
    /// whatever its caller does.
    dry_run: bool,
}

/// GitHub's answer to one request, whatever its status.
struct Response {
    status: u16,
    body: String,
    /// The path of a list's next page, from the `Link` header.
    next: Option<String>,
}

/// Carries requests to GitHub; tests replay recorded answers instead.
trait Transport {
    /// Sends `method path` (such as `GET /orgs/whmade`) with `body` as JSON.
    fn send(
        &self,
        method: &Method,
        path: &str,
        accept: &str,
        body: Option<&Value>,
    ) -> anyhow::Result<Response>;
}

/// The token of `GH_TOKEN` (the App's installation token in CI), else the
/// maintainer's `gh` login.
pub fn token() -> anyhow::Result<String> {
    if let Some(token) = env::var("GH_TOKEN").ok().filter(|token| !token.is_empty()) {
        return Ok(token);
    }
    let output = process::Command::new("gh")
        .args(["auth", "token"])
        .output()
        .context("running `gh auth token` (or set GH_TOKEN)")?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        bail!("`gh auth token` failed: {}", stderr.trim());
    }
    let token = String::from_utf8(output.stdout).context("reading `gh auth token`")?;
    Ok(token.trim().to_string())
}

impl RestOrg {
    /// The org `owner`, as the holder of `token` sees it; read only if
    /// `dry_run`.
    pub fn new(owner: &str, token: String, dry_run: bool) -> Self {
        Self::with_transport(owner, Box::new(Ureq::new(token)), dry_run)
    }

    fn with_transport(owner: &str, transport: Box<dyn Transport>, dry_run: bool) -> Self {
        Self {
            owner: owner.to_string(),
            transport,
            dry_run,
        }
    }

    /// GitHub's answer to `method path`, read with `read`; an error names the request.
    fn request<T>(
        &self,
        method: Method,
        path: &str,
        accept: &str,
        body: Option<&Value>,
        read: impl FnOnce(Response) -> anyhow::Result<T>,
    ) -> anyhow::Result<T> {
        let response = if self.dry_run && method != Method::GET {
            Err(anyhow!("refused: a dry run changes nothing on GitHub"))
        } else {
            self.transport.send(&method, path, accept, body)
        };
        response
            .and_then(read)
            .with_context(|| format!("{method} {path}"))
    }

    /// `GET path` as JSON.
    fn get<T: DeserializeOwned>(&self, path: &str) -> anyhow::Result<T> {
        self.request(Method::GET, path, JSON, None, |response| {
            json(&success(response)?)
        })
    }

    /// Sends `method path` with `body`, GitHub's answer as JSON.
    fn send<T: DeserializeOwned>(
        &self,
        method: Method,
        path: &str,
        body: &Value,
    ) -> anyhow::Result<T> {
        self.request(method, path, JSON, Some(body), |response| {
            json(&success(response)?)
        })
    }

    /// `GET path` as JSON; `None` if GitHub answers 404.
    fn get_optional<T: DeserializeOwned>(&self, path: &str) -> anyhow::Result<Option<T>> {
        self.request(Method::GET, path, JSON, None, |response| {
            match response.status {
                404 => Ok(None),
                _ => json(&success(response)?).map(Some),
            }
        })
    }

    /// The file the contents API answers `GET path` with, as text; `None` if
    /// GitHub answers 404, as it does for every file of an empty repo, unless
    /// the ref names no commit.
    fn read_contents(&self, path: &str) -> anyhow::Result<Option<String>> {
        self.request(Method::GET, path, RAW, None, |response| {
            match response.status {
                404 if !message(&response).starts_with(NO_COMMIT) => Ok(None),
                _ => Ok(Some(success(response)?.body)),
            }
        })
    }

    /// Every item of the list at `path`, page by page.
    fn get_list<T: DeserializeOwned>(&self, path: &str) -> anyhow::Result<Vec<T>> {
        self.get_pages(path, |page: Vec<T>| page)
    }

    /// Every item of the list at `path`, page by page, with `items_of`
    /// taking them out of each page.
    fn get_pages<P: DeserializeOwned, T>(
        &self,
        path: &str,
        items_of: impl Fn(P) -> Vec<T>,
    ) -> anyhow::Result<Vec<T>> {
        let mut items = Vec::new();
        let mut page = Some(path.to_string());
        while let Some(path) = page {
            let response = self.request(Method::GET, &path, JSON, None, success)?;
            items.extend(items_of(json(&response)?));
            page = response.next;
        }
        Ok(items)
    }

    fn repo_path(&self, repo: &str) -> String {
        format!("/repos/{}/{repo}", self.owner)
    }

    /// Writes `commit`, which also deletes `deleted`, on `head` in the repo at
    /// `path`, with `merged` as its second parent if given, marked as the
    /// check's ([`marked_message`]); returns its sha and moves no branch.
    fn write_commit(
        &self,
        path: &str,
        head: &str,
        merged: Option<&str>,
        commit: &Commit,
        deleted: &[String],
    ) -> anyhow::Result<String> {
        let base: CommitJson = self.get(&format!("{path}/git/commits/{head}"))?;
        let written = commit.files.iter().map(|(file, content)| {
            json!({"path": file, "mode": FILE_MODE, "type": "blob", "content": content})
        });
        let removed = deleted
            .iter()
            .map(|file| json!({"path": file, "mode": FILE_MODE, "type": "blob", "sha": null}));
        let entries: Vec<Value> = written.chain(removed).collect();
        let tree = if entries.is_empty() {
            base.tree // GitHub answers 422 to an empty list of entries.
        } else {
            let tree = json!({"base_tree": base.tree.sha, "tree": entries});
            self.send(Method::POST, &format!("{path}/git/trees"), &tree)?
        };
        let message = marked_message(&commit.message, &tree.sha);
        // Without author and committer, an App's commit is signed by GitHub.
        let parents: Vec<&str> = std::iter::once(head).chain(merged).collect();
        let new_commit = json!({"message": message, "tree": tree.sha, "parents": parents});
        let new_commit: Sha =
            self.send(Method::POST, &format!("{path}/git/commits"), &new_commit)?;
        Ok(new_commit.sha)
    }

    /// The sha of the commit at the head of `branch` in the repo at `path`.
    fn branch_head(&self, path: &str, branch: &str) -> anyhow::Result<String> {
        let found: RefJson = self.get(&format!("{path}/git/ref/heads/{branch}"))?;
        Ok(found.object.sha)
    }

    /// Creates the branch `name` in the repo at `path`: `commit` on top of
    /// commit `head`, also deleting the files at `deleted`. Returns the new
    /// commit's sha. GitHub refuses the ref if the branch exists.
    fn create_branch_on(
        &self,
        path: &str,
        head: &str,
        name: &str,
        commit: &Commit,
        deleted: &[String],
    ) -> anyhow::Result<String> {
        let new_commit = self.write_commit(path, head, None, commit, deleted)?;
        let branch = json!({"ref": format!("refs/heads/{name}"), "sha": new_commit});
        let _: Value = self.send(Method::POST, &format!("{path}/git/refs"), &branch)?;
        Ok(new_commit)
    }

    /// Opens `pr` into `base` in the repo at `path` and returns its number.
    fn create_pull_request(
        &self,
        path: &str,
        pr: &NewPullRequest,
        base: &str,
    ) -> anyhow::Result<u64> {
        let body = json!({"title": pr.title, "head": pr.head, "base": base, "body": pr.body});
        let created: Created = self.send(Method::POST, &format!("{path}/pulls"), &body)?;
        Ok(created.number)
    }

    /// The JSON value of `setting` on `repo`, `null` if GitHub returns none.
    fn setting_json(&self, repo: &Repo, setting: Setting) -> anyhow::Result<Value> {
        let path = self.repo_path(&repo.name);
        let name = setting.name();
        Ok(match setting {
            Setting::DefaultWorkflowPermissions => {
                let permissions: Value =
                    self.get(&format!("{path}/actions/permissions/workflow"))?;
                permissions[name].clone()
            }
            Setting::PrivateVulnerabilityReporting => {
                let path = format!("{path}/private-vulnerability-reporting");
                // A private repo answers 404: it can't have the feature.
                let reporting: Option<Value> = match repo.visibility {
                    Visibility::Private => self.get_optional(&path)?,
                    Visibility::Public => Some(self.get(&path)?),
                };
                reporting.map_or(Value::Null, |reporting| reporting["enabled"].clone())
            }
            Setting::DependabotAlerts => {
                let path = format!("{path}/vulnerability-alerts");
                let enabled = self.request(Method::GET, &path, JSON, None, |response| {
                    match response.status {
                        204 => Ok(true),
                        404 if message(&response) == ALERTS_DISABLED => Ok(false),
                        _ => bail!(
                            "GitHub answered {}, not 204 or 404",
                            success(response)?.status
                        ),
                    }
                })?;
                Value::Bool(enabled)
            }
            Setting::DependabotSecurityUpdates => {
                let fixes: Value = self.get(&format!("{path}/automated-security-fixes"))?;
                fixes["enabled"].clone()
            }
            // `security_and_analysis` is null on a private repo on GitHub Free.
            Setting::SecretScanning | Setting::SecretScanningPushProtection => {
                let repo_json: Value = self.get(&path)?;
                repo_json["security_and_analysis"][name]["status"].clone()
            }
            Setting::HasWiki
            | Setting::HasProjects
            | Setting::AllowMergeCommit
            | Setting::AllowSquashMerge
            | Setting::SquashMergeCommitTitle
            | Setting::SquashMergeCommitMessage
            | Setting::AllowRebaseMerge
            | Setting::AllowUpdateBranch
            | Setting::AllowAutoMerge
            | Setting::DeleteBranchOnMerge => {
                let repo_json: Value = self.get(&path)?;
                repo_json[name].clone()
            }
        })
    }
}

/// `response` if GitHub answered with success, else the error:
/// [`RefusedByPlan`] if the org's plan is why.
fn success(response: Response) -> anyhow::Result<Response> {
    if (200..300).contains(&response.status) {
        return Ok(response);
    }
    let message = message(&response);
    if response.status == 403 && message.starts_with(PLAN_REFUSAL) {
        return Err(RefusedByPlan.into());
    }
    bail!("GitHub answered {}: {message}", response.status)
}

/// The `message` of GitHub's answer, else its whole body.
fn message(response: &Response) -> String {
    let body: Option<Value> = serde_json::from_str(&response.body).ok();
    let message = body.as_ref().and_then(|body| body["message"].as_str());
    message.unwrap_or(&response.body).to_string()
}

fn json<T: DeserializeOwned>(response: &Response) -> anyhow::Result<T> {
    serde_json::from_str(&response.body).context("reading GitHub's answer")
}

#[derive(Deserialize)]
struct ReleaseJson {
    tag_name: String,
}

/// A ruleset as GitHub lists it, without its rules.
#[derive(Deserialize)]
struct RulesetSummary {
    id: u64,
}

#[derive(Deserialize)]
struct PullRequestJson {
    number: u64,
    title: String,
    /// `null` for a PR without a description.
    body: Option<String>,
    user: UserJson,
    draft: bool,
    labels: Vec<LabelJson>,
    head: BranchJson,
    base: BranchJson,
}

#[derive(Deserialize)]
struct BranchJson {
    #[serde(rename = "ref")]
    name: String,
    sha: String,
    /// The repo the branch lives in; `null` once a fork is deleted.
    repo: Option<RepoName>,
}

#[derive(Deserialize)]
struct UserJson {
    login: String,
}

#[derive(Deserialize)]
struct LabelJson {
    name: String,
}

#[derive(Deserialize, PartialEq)]
struct RepoName {
    full_name: String,
}

/// A commit as `GET pulls/{number}/commits` lists it.
#[derive(Deserialize)]
struct PullRequestCommitJson {
    sha: String,
    commit: GitCommitJson,
    author: Option<AccountJson>,
    committer: Option<AccountJson>,
}

/// The account GitHub matched a git author or committer to; `null` or `{}`
/// for none.
#[derive(Deserialize)]
struct AccountJson {
    login: Option<String>,
}

#[derive(Deserialize)]
struct GitCommitJson {
    message: String,
    tree: Sha,
    verification: VerificationJson,
}

#[derive(Deserialize)]
struct VerificationJson {
    verified: bool,
}

/// How the head of `GET compare/{base}...{head}` differs from the base.
#[derive(Deserialize)]
struct ComparisonJson {
    /// How many commits of the head the base lacks.
    ahead_by: u64,
    files: Vec<ChangedFileJson>,
}

#[derive(Deserialize)]
struct ChangedFileJson {
    filename: String,
    /// The path it had, if it was renamed.
    previous_filename: Option<String>,
}

/// A page of `GET commits/{sha}/check-runs`, which wraps the runs.
#[derive(Deserialize)]
struct CheckRunsJson {
    check_runs: Vec<CheckRunJson>,
}

/// A check run as `GET commits/{sha}/check-runs` lists it.
#[derive(Deserialize)]
struct CheckRunJson {
    name: String,
    /// GitHub's schema allows null, but only a GitHub App can create a run.
    app: AppJson,
    conclusion: Option<String>,
}

/// The GitHub App that reported a check run, by its id.
#[derive(Deserialize)]
struct AppJson {
    id: u64,
}

/// A commit status as `GET commits/{sha}/statuses` lists it.
#[derive(Deserialize)]
struct StatusJson {
    context: String,
    state: String,
}

#[derive(Deserialize)]
struct IssueJson {
    number: u64,
    title: String,
    body: Option<String>,
    state: String,
    /// Set on a PR: GitHub lists PRs among the issues.
    pull_request: Option<Value>,
}

#[derive(Deserialize)]
struct RepoJson {
    name: String,
    private: bool,
    archived: bool,
    default_branch: String,
}

/// A git object, by its id.
#[derive(Deserialize)]
struct Sha {
    sha: String,
}

/// A branch's ref, pointing at its head commit.
#[derive(Deserialize)]
struct RefJson {
    object: Sha,
}

#[derive(Deserialize)]
struct CommitJson {
    tree: Sha,
}

/// A PR or issue GitHub created.
#[derive(Deserialize)]
struct Created {
    number: u64,
}

impl GitHub for RestOrg {
    fn list_repos(&self) -> anyhow::Result<Vec<Repo>> {
        let path = format!("/orgs/{}/repos?per_page=100", self.owner);
        let repos: Vec<RepoJson> = self.get_list(&path)?;
        let repos = repos.into_iter().map(|repo| Repo {
            owner: self.owner.clone(),
            name: repo.name,
            visibility: match repo.private {
                true => Visibility::Private,
                false => Visibility::Public,
            },
            archived: repo.archived,
            default_branch: repo.default_branch,
        });
        Ok(repos.collect())
    }

    fn read_file(&self, repo: &Repo, path: &str) -> anyhow::Result<Option<String>> {
        self.read_contents(&format!("{}/contents/{path}", self.repo_path(&repo.name)))
    }

    fn read_file_at(
        &self,
        repo: &Repo,
        git_ref: &str,
        path: &str,
    ) -> anyhow::Result<Option<String>> {
        let repo_path = self.repo_path(&repo.name);
        self.read_contents(&format!("{repo_path}/contents/{path}?ref={git_ref}"))
    }

    fn latest_release(&self, repo: &str) -> anyhow::Result<Option<String>> {
        let path = format!("{}/releases/latest", self.repo_path(repo));
        let release: Option<ReleaseJson> = self.get_optional(&path)?;
        Ok(release.map(|release| release.tag_name))
    }

    fn read_setting(&self, repo: &Repo, setting: Setting) -> anyhow::Result<Option<SettingValue>> {
        let value = self.setting_json(repo, setting)?;
        // A public repo has every setting, so none means the token can't see it.
        if value.is_null() && repo.visibility == Visibility::Public {
            bail!("GitHub returned no value");
        }
        serde_json::from_value(value).context("reading GitHub's answer")
    }

    fn read_rulesets(&self, repo: &Repo) -> anyhow::Result<Vec<Ruleset>> {
        let path = format!("{}/rulesets", self.repo_path(&repo.name));
        let summaries: Vec<RulesetSummary> = self.get_list(&format!("{path}?per_page=100"))?;
        let rulesets = summaries.into_iter().map(|summary| {
            let body = self.get(&format!("{path}/{}", summary.id))?;
            Ok(Ruleset {
                id: summary.id,
                body,
            })
        });
        rulesets.collect()
    }

    fn list_open_pull_requests(&self, repo: &Repo) -> anyhow::Result<Vec<PullRequest>> {
        let path = format!(
            "{}/pulls?state=open&per_page=100",
            self.repo_path(&repo.name)
        );
        let pulls: Vec<PullRequestJson> = self.get_list(&path)?;
        let pulls = pulls.into_iter().map(|pr| PullRequest {
            number: pr.number,
            from_fork: pr.head.repo != pr.base.repo,
            head: pr.head.name,
            base: pr.base.name,
            title: pr.title,
            body: pr.body.unwrap_or_default(),
            author: pr.user.login,
            draft: pr.draft,
            labels: pr.labels.into_iter().map(|label| label.name).collect(),
            head_sha: pr.head.sha,
        });
        Ok(pulls.collect())
    }

    fn list_open_issues(&self, repo: &Repo) -> anyhow::Result<Vec<Issue>> {
        let path = format!(
            "{}/issues?state=open&per_page=100",
            self.repo_path(&repo.name)
        );
        let issues: Vec<IssueJson> = self.get_list(&path)?;
        let issues = issues
            .into_iter()
            .filter(|issue| issue.pull_request.is_none());
        let issues = issues.map(|issue| Issue {
            number: issue.number,
            title: issue.title,
            body: issue.body.unwrap_or_default(),
            open: issue.state == "open",
        });
        Ok(issues.collect())
    }

    fn list_pull_request_commits(
        &self,
        repo: &Repo,
        number: u64,
    ) -> anyhow::Result<Vec<PullRequestCommit>> {
        let repo_path = self.repo_path(&repo.name);
        let path = format!("{repo_path}/pulls/{number}/commits?per_page=100");
        let commits: Vec<PullRequestCommitJson> = self.get_list(&path)?;
        let login = |account: Option<AccountJson>| account.and_then(|account| account.login);
        let commits = commits.into_iter().map(|commit| PullRequestCommit {
            sha: commit.sha,
            author: login(commit.author),
            committer: login(commit.committer),
            verified: commit.commit.verification.verified,
            message: commit.commit.message,
            tree: commit.commit.tree.sha,
        });
        Ok(commits.collect())
    }

    fn changes_lacked(
        &self,
        repo: &Repo,
        own: &str,
        other: &str,
    ) -> anyhow::Result<Option<Vec<String>>> {
        let repo_path = self.repo_path(&repo.name);
        // Pages hold commits, which aren't read; the first one has every file.
        let path = format!("{repo_path}/compare/{own}...{other}?per_page=1");
        let comparison: ComparisonJson = self.get(&path)?;
        if comparison.ahead_by == 0 {
            return Ok(None);
        }
        anyhow::ensure!(
            comparison.files.len() < MOST_LISTED_FILES,
            "GET {path}: GitHub may list only some of the changed files"
        );
        let files = comparison.files.into_iter();
        let paths = files.flat_map(|file| [Some(file.filename), file.previous_filename]);
        Ok(Some(paths.flatten().collect()))
    }

    fn list_check_runs(&self, repo: &Repo, sha: &str) -> anyhow::Result<Vec<CheckRun>> {
        let repo_path = self.repo_path(&repo.name);
        let path = format!("{repo_path}/commits/{sha}/check-runs?per_page=100");
        let runs = self.get_pages(&path, |page: CheckRunsJson| page.check_runs)?;
        let runs = runs.into_iter().map(|run| CheckRun {
            name: run.name,
            app_id: run.app.id,
            conclusion: run.conclusion,
        });
        Ok(runs.collect())
    }

    fn list_statuses(&self, repo: &Repo, sha: &str) -> anyhow::Result<Vec<CommitStatus>> {
        let repo_path = self.repo_path(&repo.name);
        let path = format!("{repo_path}/commits/{sha}/statuses?per_page=100");
        let statuses: Vec<StatusJson> = self.get_list(&path)?;
        let statuses = statuses.into_iter().map(|status| CommitStatus {
            context: status.context,
            state: status.state,
        });
        Ok(statuses.collect())
    }

    fn branch_exists(&self, repo: &Repo, name: &str) -> anyhow::Result<bool> {
        // The singular `ref` matches the name exactly, never a prefix.
        let path = format!("{}/git/ref/heads/{name}", self.repo_path(&repo.name));
        let found: Option<Value> = self.get_optional(&path)?;
        Ok(found.is_some())
    }

    /// Git Data API: the default branch's head, a commit on it, and a ref
    /// for the new branch, which GitHub refuses if the branch exists.
    fn create_branch_deleting(
        &mut self,
        repo: &Repo,
        name: &str,
        commit: &Commit,
        deleted: &[String],
    ) -> anyhow::Result<()> {
        let path = self.repo_path(&repo.name);
        let head = self.branch_head(&path, &repo.default_branch)?;
        self.create_branch_on(&path, &head, name, commit, deleted)?;
        Ok(())
    }

    /// Git Data API: a commit on `update.head`, and the branch's ref moved
    /// to it without force.
    fn update_branch(&mut self, repo: &Repo, update: &BranchUpdate) -> anyhow::Result<String> {
        let path = self.repo_path(&repo.name);
        let merged = update.merged.as_deref();
        let new_commit =
            self.write_commit(&path, &update.head, merged, &update.commit, &update.deleted)?;
        let branch = format!("{path}/git/refs/heads/{}", update.branch);
        let moved = json!({"sha": new_commit, "force": false});
        let _: Value = self.send(Method::PATCH, &branch, &moved)?;
        Ok(new_commit)
    }

    fn open_pull_request(&mut self, repo: &Repo, pr: &NewPullRequest) -> anyhow::Result<u64> {
        self.create_pull_request(&self.repo_path(&repo.name), pr, &repo.default_branch)
    }

    /// Git Data API: each PR's branch on the commit of the branch below,
    /// then the PRs linked bottom first.
    fn open_stack(&mut self, repo: &Repo, prs: &[StackedPullRequest]) -> anyhow::Result<Opened> {
        check_stack_size(prs)?;
        let path = self.repo_path(&repo.name);
        let mut numbers = Vec::new();
        let mut base = &repo.default_branch;
        let mut base_sha = self.branch_head(&path, base)?;
        for (below, pr) in prs.iter().enumerate() {
            let branch = &pr.pull_request.head;
            let written = self.create_branch_on(&path, &base_sha, branch, &pr.commit, &pr.deleted);
            base_sha = written.map_err(|error| partway(error, prs, &numbers, below))?;
            let opened = self.create_pull_request(&path, &pr.pull_request, base);
            numbers.push(opened.map_err(|error| partway(error, prs, &numbers, below + 1))?);
            base = branch;
        }
        let body = json!({"pull_requests": numbers});
        // The PRs were just opened, so the repo exists: a 404 means it has no stacked PRs.
        let chained = self.request(
            Method::POST,
            &format!("{path}/stacks"),
            JSON,
            Some(&body),
            |response| match response.status {
                404 => Ok(true),
                _ => success(response).map(|_| false),
            },
        );
        let chained = chained.with_context(|| {
            let opened = numbered(&numbers);
            format!("opened {opened}, but linking them failed; finish the stack by hand")
        })?;
        Ok(Opened { numbers, chained })
    }

    fn add_labels(&mut self, repo: &Repo, number: u64, labels: &[&str]) -> anyhow::Result<()> {
        let path = format!("{}/issues/{number}/labels", self.repo_path(&repo.name));
        let _: Value = self.send(Method::POST, &path, &json!({"labels": labels}))?;
        Ok(())
    }

    fn edit_pull_request(
        &mut self,
        repo: &Repo,
        number: u64,
        title: Option<&str>,
        body: Option<&str>,
    ) -> anyhow::Result<()> {
        let path = format!("{}/pulls/{number}", self.repo_path(&repo.name));
        let edited = [("title", title), ("body", body)].into_iter();
        let edited: BTreeMap<_, _> = edited
            .filter_map(|(field, text)| Some((field, text?)))
            .collect();
        let _: Value = self.send(Method::PATCH, &path, &json!(edited))?;
        Ok(())
    }

    fn comment_on_pull_request(
        &mut self,
        repo: &Repo,
        number: u64,
        text: &str,
    ) -> anyhow::Result<()> {
        let path = format!("{}/issues/{number}/comments", self.repo_path(&repo.name));
        let _: Value = self.send(Method::POST, &path, &json!({"body": text}))?;
        Ok(())
    }

    fn close_pull_request(&mut self, repo: &Repo, number: u64) -> anyhow::Result<()> {
        let path = format!("{}/pulls/{number}", self.repo_path(&repo.name));
        let _: Value = self.send(Method::PATCH, &path, &json!({"state": "closed"}))?;
        Ok(())
    }

    fn create_issue(&mut self, repo: &Repo, title: &str, body: &str) -> anyhow::Result<u64> {
        let path = format!("{}/issues", self.repo_path(&repo.name));
        let created: Created =
            self.send(Method::POST, &path, &json!({"title": title, "body": body}))?;
        Ok(created.number)
    }

    /// Tells the answers apart by status alone: GitHub's REST docs give 409
    /// only for a head that isn't `sha`.
    fn squash_merge(&mut self, repo: &Repo, number: u64, sha: &str) -> anyhow::Result<()> {
        let path = format!("{}/pulls/{number}/merge", self.repo_path(&repo.name));
        let body = json!({"merge_method": "squash", "sha": sha});
        self.request(
            Method::PUT,
            &path,
            JSON,
            Some(&body),
            |response| match response.status {
                409 => Err(HeadMoved.into()),
                405 => Err(MergeRefused {
                    reason: message(&response),
                }
                .into()),
                _ => success(response).map(drop),
            },
        )
    }
}

/// The transport to github.com.
struct Ureq {
    agent: ureq::Agent,
    token: String,
}

impl Ureq {
    fn new(token: String) -> Self {
        let config = ureq::Agent::config_builder()
            .http_status_as_error(false)
            .timeout_global(Some(Duration::from_secs(60)));
        Self {
            agent: config.build().into(),
            token,
        }
    }
}

impl Transport for Ureq {
    fn send(
        &self,
        method: &Method,
        path: &str,
        accept: &str,
        body: Option<&Value>,
    ) -> anyhow::Result<Response> {
        let request = http::Request::builder()
            .method(method)
            .uri(format!("{API}{path}"))
            .header("Accept", accept)
            .header("Authorization", format!("Bearer {}", self.token))
            .header(
                "User-Agent",
                concat!("baseline/", env!("CARGO_PKG_VERSION")),
            )
            .header("X-GitHub-Api-Version", "2022-11-28");
        let mut response = match body {
            None => self.agent.run(request.body(())?)?,
            Some(body) => {
                let request = request.header("Content-Type", "application/json");
                self.agent.run(request.body(body.to_string())?)?
            }
        };
        let next = match response.headers().get("link") {
            Some(link) => next_page(link.to_str()?)?,
            None => None,
        };
        Ok(Response {
            status: response.status().as_u16(),
            body: response.body_mut().read_to_string()?,
            next,
        })
    }
}

/// The path of the next page in a `Link` header such as
/// `<https://api.github.com/...&page=2>; rel="next", <...>; rel="last"`.
/// A next page off the API fails, so the token never leaves it.
fn next_page(link: &str) -> anyhow::Result<Option<String>> {
    let next = link.split(',').find_map(|entry| {
        let (url, rel) = entry.split_once(';')?;
        let url = url.trim().strip_prefix('<')?.strip_suffix('>')?;
        (rel.trim() == r#"rel="next""#).then_some(url)
    });
    let Some(url) = next else { return Ok(None) };
    let path = url.strip_prefix(API).filter(|path| path.starts_with('/'));
    let path = path.with_context(|| format!("GitHub's next page {url} is not on {API}"))?;
    Ok(Some(path.to_string()))
}
