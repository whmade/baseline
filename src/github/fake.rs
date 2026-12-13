//! A stateful in memory org implementing the GitHub port, for tests.

use std::collections::{BTreeMap, BTreeSet};
use std::hash::{DefaultHasher, Hash, Hasher};

use anyhow::{Context, bail};

use super::{
    BranchUpdate, CheckRun, Commit, CommitStatus, GitHub, HeadMoved, Issue, MOST_LISTED_COMMITS,
    MergeRefused, NewPullRequest, Opened, PullRequest, PullRequestCommit, RefusedByPlan, Repo,
    Ruleset, Setting, SettingValue, StackedPullRequest, Visibility, check_stack_size,
    marked_message, partway,
};

/// The default branch of every fake repo.
pub const DEFAULT_BRANCH: &str = "main";

/// The login the fake opens PRs and makes commits as, the check's
/// included: run locally, the check commits as the maintainer.
const MAINTAINER: &str = "whme";

/// The id of the GitHub Actions app, which reports the check runs of
/// workflow jobs.
pub const GITHUB_ACTIONS: u64 = 15368;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FakeOrg {
    owner: String,
    repos: BTreeMap<String, FakeRepo>,
    /// The tag of each repo's latest release, by repo name.
    latest_releases: BTreeMap<String, String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FakeRepo {
    name: String,
    visibility: Visibility,
    archived: bool,
    /// Files on the default branch, by path.
    files: BTreeMap<String, String>,
    settings: BTreeMap<Setting, SettingValue>,
    /// Settings whose read fails with `RefusedByPlan`.
    refused: BTreeSet<Setting>,
    /// Whether ruleset reads fail with `RefusedByPlan` even when public.
    refuses_rulesets: bool,
    rulesets: Vec<Ruleset>,
    /// Every other branch: its name to its commits that the default branch
    /// lacks, oldest first, so the last is its head. It has at least one.
    branches: BTreeMap<String, Vec<FakeCommit>>,
    /// How many commits the fake made in the repo, which names the next one.
    commit_count: u64,
    pull_requests: Vec<FakePullRequest>,
    /// Each stack's PR numbers, bottom first.
    stacks: Vec<Vec<u64>>,
    issues: Vec<Issue>,
    /// The latest issue or PR number: GitHub numbers both in one sequence.
    last_number: u64,
    /// The check runs on each commit, by its SHA.
    check_runs: BTreeMap<String, Vec<CheckRun>>,
    /// The statuses of each commit, by its SHA, oldest first.
    statuses: BTreeMap<String, Vec<CommitStatus>>,
    /// The error reading its check runs fails with, if any.
    failing_check_runs: Option<String>,
    /// The error adding labels fails with, if any.
    failing_labels: Option<String>,
    /// How many PRs the repo opens before opening another fails, and with
    /// which error, if it ever does.
    failing_pull_requests: Option<(usize, String)>,
    has_stacked_prs: bool,
}

/// A PR as Dependabot or the check opens one, for `FakeRepo::with_dependabot_pull_request`.
/// Each method changes one thing the merger checks.
#[derive(Clone, Debug)]
pub struct DependabotPr {
    title: String,
    body: String,
    author: String,
    base: String,
    labels: Vec<String>,
    draft: bool,
    from_fork: bool,
    /// Oldest first; the last is the head.
    commits: Vec<PullRequestCommit>,
    push_before_merge: Option<PullRequestCommit>,
    failed_merge: Option<FailedMerge>,
}

/// A commit on a branch.
#[derive(Clone, Debug, PartialEq, Eq)]
struct FakeCommit {
    /// The commit as `GET pulls/{number}/commits` lists it.
    listed: PullRequestCommit,
    /// Every file of the commit, by path.
    files: BTreeMap<String, String>,
}

/// How GitHub answers each merge of a PR instead of merging it.
#[derive(Clone, Debug, PartialEq, Eq)]
enum FailedMerge {
    /// It refuses, giving this reason.
    Refused(String),
    /// The request fails with this error, as on a 5xx.
    Failed(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct FakePullRequest {
    pull_request: PullRequest,
    open: bool,
    /// The comments on it, oldest first.
    comments: Vec<String>,
    /// The head it was squash merged at, if it was merged.
    merged_head: Option<String>,
    /// The commit someone pushes when the merger asks for the merge.
    push_before_merge: Option<PullRequestCommit>,
    failed_merge: Option<FailedMerge>,
}

impl FakeOrg {
    pub fn new(owner: &str) -> Self {
        Self {
            owner: owner.to_string(),
            repos: BTreeMap::new(),
            latest_releases: BTreeMap::new(),
        }
    }

    pub fn with_repo(mut self, repo: FakeRepo) -> Self {
        self.repos.insert(repo.name.clone(), repo);
        self
    }

    /// Publishes release `tag` of the org's repo named `repo`, which becomes
    /// its latest. The repo needn't be added, so a test can keep the
    /// baseline repo out of the run.
    pub fn with_release(mut self, repo: &str, tag: &str) -> Self {
        self.latest_releases
            .insert(repo.to_string(), tag.to_string());
        self
    }

    /// Every PR of `repo`, open or not, oldest first.
    pub fn pull_requests(&self, repo: &str) -> Vec<&PullRequest> {
        self.named(repo)
            .pull_requests
            .iter()
            .map(|pr| &pr.pull_request)
            .collect()
    }

    /// The PRs of `repo` that were squash merged, oldest first: each PR's
    /// number and the commit it was merged at. The fake leaves the default
    /// branch as it was.
    pub fn merges(&self, repo: &str) -> Vec<(u64, &str)> {
        let prs = &self.named(repo).pull_requests;
        prs.iter()
            .filter_map(|pr| Some((pr.pull_request.number, pr.merged_head.as_deref()?)))
            .collect()
    }

    /// The files PR `number` of `repo` adds or changes on its base branch:
    /// path to content on its head branch.
    pub fn pull_request_files(&self, repo: &str, number: u64) -> BTreeMap<String, String> {
        let fake = self.named(repo);
        let pr = fake
            .pull_requests
            .iter()
            .find(|pr| pr.pull_request.number == number)
            .unwrap_or_else(|| panic!("{repo} has no PR #{number}"));
        let head = fake.branch(&pr.pull_request.head).expect("the head branch");
        let base = fake.branch(&pr.pull_request.base).expect("the base branch");
        // Like GitHub, from the last commit the head shares with the base.
        let below = fake.branches.get(&pr.pull_request.base);
        let mut commits = fake.branches[&pr.pull_request.head].iter().rev();
        let shared = commits.find(|commit| below.is_some_and(|below| below.contains(commit)));
        let base = shared.map_or(base, |commit| &commit.files);
        head.iter()
            .filter(|(path, content)| base.get(*path) != Some(*content))
            .map(|(path, content)| (path.clone(), content.clone()))
            .collect()
    }

    /// The files PR `number` of `repo` deletes: paths on its base branch
    /// that its head branch lacks.
    pub fn pull_request_deletions(&self, repo: &str, number: u64) -> Vec<String> {
        let fake = self.named(repo);
        let pr = fake
            .pull_requests
            .iter()
            .find(|pr| pr.pull_request.number == number)
            .unwrap_or_else(|| panic!("{repo} has no PR #{number}"));
        let head = fake.branch(&pr.pull_request.head).expect("the head branch");
        let base = fake.branch(&pr.pull_request.base).expect("the base branch");
        base.keys()
            .filter(|path| !head.contains_key(*path))
            .cloned()
            .collect()
    }

    /// The comments on PR `number` of `repo`, oldest first.
    pub fn comments(&self, repo: &str, number: u64) -> &[String] {
        let mut prs = self.named(repo).pull_requests.iter();
        let pr = prs.find(|pr| pr.pull_request.number == number);
        let pr = pr.unwrap_or_else(|| panic!("{repo} has no PR #{number}"));
        &pr.comments
    }

    /// The stacks of `repo`, each as its PRs' numbers, bottom first.
    pub fn stacks(&self, repo: &str) -> &[Vec<u64>] {
        &self.named(repo).stacks
    }

    /// The files on branch `name` of `repo`, the default branch included.
    pub fn branch(&self, repo: &str, name: &str) -> Option<&BTreeMap<String, String>> {
        self.named(repo).branch(name)
    }

    /// Pushes a commit to branch `name` of `repo` that writes `files`, as the
    /// maintainer would.
    pub fn push(&mut self, repo: &str, name: &str, files: &[(&str, &str)]) {
        let fake = self.repos.get_mut(repo).expect("a repo of the fake org");
        let files = with_files(&fake.head(name).files, files);
        let commit = fake.commit("Edit by hand".to_string(), files);
        let mut commits = fake.branches[name].clone();
        commits.push(commit);
        fake.set_branch(name, commits);
    }

    /// Commits to the default branch of `repo`, as the maintainer would: writes
    /// each file, or deletes it if its content is `None`.
    pub fn commit(&mut self, repo: &str, files: &[(&str, Option<&str>)]) {
        let fake = self.repos.get_mut(repo).expect("a repo of the fake org");
        for (path, content) in files {
            match content {
                Some(content) => fake.files.insert(path.to_string(), content.to_string()),
                None => fake.files.remove(*path),
            };
        }
    }

    /// Amends the head commit of branch `name` of `repo` to also write
    /// `files`, keeping its message, and force pushes it, as the maintainer
    /// would.
    pub fn amend(&mut self, repo: &str, name: &str, files: &[(&str, &str)]) {
        let fake = self.repos.get_mut(repo).expect("a repo of the fake org");
        let head = fake.head(name);
        let (message, files) = (head.listed.message.clone(), with_files(&head.files, files));
        let commit = fake.commit(message, files);
        let mut commits = fake.branches[name].clone();
        *commits.last_mut().expect("a branch has a commit") = commit;
        fake.set_branch(name, commits);
    }

    /// Closes PR `number` of `repo` without merging it, as the maintainer
    /// would.
    pub fn close_pull_request(&mut self, repo: &str, number: u64) {
        let pr = self
            .repos
            .get_mut(repo)
            .and_then(|fake| {
                fake.pull_requests
                    .iter_mut()
                    .find(|pr| pr.pull_request.number == number)
            })
            .unwrap_or_else(|| panic!("{repo} has no PR #{number}"));
        pr.open = false;
    }

    /// The issues of the repo named `repo`, open and closed, oldest first.
    pub fn issues(&self, repo: &str) -> &[Issue] {
        &self.named(repo).issues
    }

    pub fn settings(&self, repo: &str) -> &BTreeMap<Setting, SettingValue> {
        &self.named(repo).settings
    }

    /// Makes the repo named `repo` public, as the maintainer would.
    pub fn make_public(&mut self, repo: &str) {
        let repo = self.repos.get_mut(repo).expect("a repo of the fake org");
        repo.visibility = Visibility::Public;
    }

    /// Closes issue `number` of the repo named `repo`, as the maintainer
    /// would.
    pub fn close_issue(&mut self, repo: &str, number: u64) {
        let repo = self.repos.get_mut(repo).expect("a repo of the fake org");
        let issue = repo.issues.iter_mut().find(|issue| issue.number == number);
        issue.expect("an issue of the repo").open = false;
    }

    fn named(&self, repo: &str) -> &FakeRepo {
        self.repos
            .get(repo)
            .unwrap_or_else(|| panic!("no repo {repo} in the fake org"))
    }

    fn repo(&self, repo: &Repo) -> anyhow::Result<&FakeRepo> {
        self.repos
            .get(&repo.name)
            .with_context(|| format!("no repo {} in the fake org", repo.name))
    }

    fn repo_mut(&mut self, repo: &Repo) -> anyhow::Result<&mut FakeRepo> {
        self.repos
            .get_mut(&repo.name)
            .with_context(|| format!("no repo {} in the fake org", repo.name))
    }
}

impl FakeRepo {
    /// A public, not archived repo with no files and the settings GitHub
    /// gives a new repo.
    pub fn new(name: &str) -> Self {
        Self {
            name: name.to_string(),
            visibility: Visibility::Public,
            archived: false,
            files: BTreeMap::new(),
            settings: new_repo_settings(),
            refused: BTreeSet::new(),
            refuses_rulesets: false,
            rulesets: Vec::new(),
            branches: BTreeMap::new(),
            commit_count: 0,
            pull_requests: Vec::new(),
            stacks: Vec::new(),
            issues: Vec::new(),
            last_number: 0,
            check_runs: BTreeMap::new(),
            statuses: BTreeMap::new(),
            failing_check_runs: None,
            failing_labels: None,
            failing_pull_requests: None,
            has_stacked_prs: true,
        }
    }

    pub fn with_file(mut self, path: &str, content: &str) -> Self {
        self.files.insert(path.to_string(), content.to_string());
        self
    }

    /// Adds branch `name`: the default branch as it is so far, plus a commit
    /// of the maintainer's that writes `files`.
    pub fn with_branch(mut self, name: &str, files: &[(&str, &str)]) -> Self {
        let files = with_files(&self.files, files);
        let commit = self.commit("Edit by hand".to_string(), files);
        self.branches.insert(name.to_string(), vec![commit]);
        self
    }

    pub fn with_setting(mut self, setting: Setting, value: impl Into<SettingValue>) -> Self {
        self.settings.insert(setting, value.into());
        self
    }

    /// Makes GitHub refuse to read `setting` because of the plan, as Free
    /// refuses rulesets on private repos.
    pub fn refusing(mut self, setting: Setting) -> Self {
        self.refused.insert(setting);
        self
    }

    /// Makes GitHub refuse to read the rulesets because of the plan, even
    /// on a public repo.
    pub fn refusing_rulesets(mut self) -> Self {
        self.refuses_rulesets = true;
        self
    }

    /// Makes reading the check runs of any commit fail with `error`.
    pub fn failing_check_runs(mut self, error: &str) -> Self {
        self.failing_check_runs = Some(error.to_string());
        self
    }

    /// Makes adding labels to any PR fail with `error`.
    pub fn failing_labels(mut self, error: &str) -> Self {
        self.failing_labels = Some(error.to_string());
        self
    }

    /// Makes opening a PR fail with `error` once the repo has `count` PRs.
    pub fn failing_pull_requests_after(mut self, count: usize, error: &str) -> Self {
        self.failing_pull_requests = Some((count, error.to_string()));
        self
    }

    /// Plays a repo GitHub answers 404 to linking a stack.
    pub fn without_stacked_prs(mut self) -> Self {
        self.has_stacked_prs = false;
        self
    }

    /// Adds a ruleset; `body` is what GitHub's REST API returns for it.
    pub fn with_ruleset(mut self, body: serde_json::Value) -> Self {
        let id = self.rulesets.len() as u64 + 1;
        self.rulesets.push(Ruleset { id, body });
        self
    }

    /// Adds an open issue, as if the maintainer had opened it.
    pub fn with_issue(mut self, title: &str, body: &str) -> Self {
        self.open_issue(title, body);
        self
    }

    /// Adds an open PR from the existing branch `head` into the default
    /// branch, as if the maintainer had opened it.
    pub fn with_pull_request(mut self, head: &str, title: &str, body: &str) -> Self {
        let pr = NewPullRequest {
            head: head.to_string(),
            title: title.to_string(),
            body: body.to_string(),
        };
        self.open_pull_request(&pr, DEFAULT_BRANCH)
            .expect("PR from an existing branch");
        self
    }

    /// Creates branch `name`: branch `from` plus `commit`, without `deleted`.
    fn create_branch(
        &mut self,
        name: &str,
        from: &str,
        commit: &Commit,
        deleted: &[String],
    ) -> anyhow::Result<()> {
        let Some(base) = self.branch(from) else {
            bail!("{} has no branch {from}", self.name);
        };
        let files = self.committed(base, commit, deleted)?;
        if self.branch(name).is_some() {
            bail!("branch {name} already exists in {}", self.name);
        }
        let mut commits = self.branches.get(from).cloned().unwrap_or_default();
        commits.push(self.checks_commit(&commit.message, files));
        self.branches.insert(name.to_string(), commits);
        Ok(())
    }

    /// `files` with `commit` written over them and without `deleted`, each of
    /// which must be among them.
    fn committed(
        &self,
        files: &BTreeMap<String, String>,
        commit: &Commit,
        deleted: &[String],
    ) -> anyhow::Result<BTreeMap<String, String>> {
        if let Some(path) = deleted.iter().find(|path| !files.contains_key(*path)) {
            bail!("{} has no file {path} to delete", self.name);
        }
        let mut files = files.clone();
        files.extend(commit.files.clone());
        for path in deleted {
            files.remove(path);
        }
        Ok(files)
    }

    /// Adds `update.commit` on top of `update.head`, which must still be the
    /// head of its branch: GitHub refuses a move that isn't a fast forward.
    /// `update.merged` must head a branch, whose commits are its history: the
    /// branch gains those it lacks, as GitHub then lists them on its PR.
    fn update_branch(&mut self, update: &BranchUpdate) -> anyhow::Result<String> {
        let branch = &update.branch;
        let Some(mut commits) = self.branches.get(branch).cloned() else {
            bail!("{} has no branch {branch}", self.name);
        };
        let head = commits.last().expect("a branch has a commit");
        if head.listed.sha != update.head {
            bail!(
                "{branch} of {} moved since {}: not a fast forward",
                self.name,
                update.head
            );
        }
        let files = self.committed(&head.files, &update.commit, &update.deleted)?;
        if let Some(merged) = &update.merged {
            let headed_by_merged = |history: &&Vec<FakeCommit>| {
                history
                    .last()
                    .is_some_and(|head| head.listed.sha == *merged)
            };
            let Some(history) = self.branches.values().find(headed_by_merged) else {
                bail!("{} has no branch at {merged}", self.name);
            };
            let missing = history.iter().filter(|commit| !commits.contains(commit));
            commits.extend(missing.cloned().collect::<Vec<_>>());
        }
        let commit = self.checks_commit(&update.commit.message, files);
        let sha = commit.listed.sha.clone();
        commits.push(commit);
        self.set_branch(branch, commits);
        Ok(sha)
    }

    /// A new commit the check writes: its message is marked as the check's.
    fn checks_commit(&mut self, message: &str, files: BTreeMap<String, String>) -> FakeCommit {
        let message = marked_message(message, &tree(&files));
        self.commit(message, files)
    }

    /// A new commit of the maintainer's of `files`, named after the repo's
    /// commit count.
    fn commit(&mut self, message: String, files: BTreeMap<String, String>) -> FakeCommit {
        self.commit_count += 1;
        let listed = PullRequestCommit {
            sha: format!("{:040x}", self.commit_count),
            author: Some(MAINTAINER.to_string()),
            committer: Some(MAINTAINER.to_string()),
            verified: false,
            message,
            tree: tree(&files),
        };
        FakeCommit { listed, files }
    }

    /// The commits up to `sha` that the default branch lacks, oldest first.
    /// A branch that merged `sha` also lists its own commits before it, so the
    /// shortest list is the one without others.
    fn history(&self, sha: &str) -> anyhow::Result<&[FakeCommit]> {
        let histories = self.branches.values().filter_map(|commits| {
            let index = commits.iter().position(|commit| commit.listed.sha == sha)?;
            Some(&commits[..=index])
        });
        let history = histories.min_by_key(|history| history.len());
        history.with_context(|| format!("{} has no commit {sha}", self.name))
    }

    /// The head commit of branch `name`, which isn't the default branch.
    fn head(&self, name: &str) -> &FakeCommit {
        let head = self.branches.get(name).and_then(|commits| commits.last());
        head.unwrap_or_else(|| panic!("{} has no branch {name}", self.name))
    }

    /// Points branch `name` at `commits`, head last, and so the PRs from it
    /// at that head, as a push does on GitHub.
    fn set_branch(&mut self, name: &str, commits: Vec<FakeCommit>) {
        let head = &commits.last().expect("a branch has a commit").listed.sha;
        let prs = self.pull_requests.iter_mut();
        for pr in prs.filter(|pr| pr.pull_request.head == name) {
            pr.pull_request.head_sha = head.clone();
        }
        self.branches.insert(name.to_string(), commits);
    }

    /// Adds `pr`, open, from a branch of its own into the default branch.
    /// The branch holds its commits, each with the default branch's files.
    pub fn with_dependabot_pull_request(mut self, pr: DependabotPr) -> Self {
        let head_sha = pr.commits.last().expect("a commit").sha.clone();
        let head = format!("dependabot/{head_sha}");
        let commits = pr.commits.into_iter().map(|listed| FakeCommit {
            listed,
            files: self.files.clone(),
        });
        self.branches.insert(head.clone(), commits.collect());
        let pull_request = PullRequest {
            number: 0,
            head,
            base: pr.base,
            title: pr.title,
            body: pr.body,
            author: pr.author,
            draft: pr.draft,
            labels: pr.labels,
            head_sha,
            from_fork: pr.from_fork,
        };
        let added = self.add_pull_request(pull_request);
        added.push_before_merge = pr.push_before_merge;
        added.failed_merge = pr.failed_merge;
        self
    }

    /// Adds a check run of a GitHub Actions job on commit `sha`, its
    /// `conclusion` `None` while it runs.
    pub fn with_check_run(self, sha: &str, name: &str, conclusion: Option<&str>) -> Self {
        self.with_app_check_run(GITHUB_ACTIONS, sha, name, conclusion)
    }

    /// Adds a check run of the app `app_id` on commit `sha`.
    pub fn with_app_check_run(
        mut self,
        app_id: u64,
        sha: &str,
        name: &str,
        conclusion: Option<&str>,
    ) -> Self {
        let runs = self.check_runs.entry(sha.to_string()).or_default();
        runs.push(CheckRun {
            name: name.to_string(),
            app_id,
            conclusion: conclusion.map(str::to_string),
        });
        self
    }

    /// Adds a status on commit `sha`, newer than those added before.
    pub fn with_status(mut self, sha: &str, context: &str, state: &str) -> Self {
        let status = CommitStatus {
            context: context.to_string(),
            state: state.to_string(),
        };
        self.statuses
            .entry(sha.to_string())
            .or_default()
            .push(status);
        self
    }

    /// Opens `pr` as the maintainer.
    fn open_pull_request(&mut self, pr: &NewPullRequest, base: &str) -> anyhow::Result<u64> {
        let head = self
            .branches
            .get(&pr.head)
            .and_then(|commits| commits.last());
        let head = head.with_context(|| format!("{} has no branch {}", self.name, pr.head))?;
        let head_sha = head.listed.sha.clone();
        if let Some((count, error)) = &self.failing_pull_requests
            && self.pull_requests.len() >= *count
        {
            bail!("{error}");
        }
        let pull_request = PullRequest {
            number: 0,
            head: pr.head.clone(),
            base: base.to_string(),
            title: pr.title.clone(),
            body: pr.body.clone(),
            author: MAINTAINER.to_string(),
            draft: false,
            labels: Vec::new(),
            head_sha,
            from_fork: false,
        };
        Ok(self.add_pull_request(pull_request).pull_request.number)
    }

    /// Adds `pr`, open, with the next number.
    fn add_pull_request(&mut self, mut pr: PullRequest) -> &mut FakePullRequest {
        self.last_number += 1;
        pr.number = self.last_number;
        self.pull_requests.push(FakePullRequest {
            pull_request: pr,
            open: true,
            comments: Vec::new(),
            merged_head: None,
            push_before_merge: None,
            failed_merge: None,
        });
        self.pull_requests.last_mut().expect("just added")
    }

    fn pull_request_mut(&mut self, number: u64) -> anyhow::Result<&mut FakePullRequest> {
        let mut prs = self.pull_requests.iter_mut();
        let pr = prs.find(|pr| pr.pull_request.number == number);
        pr.with_context(|| format!("{} has no PR #{number}", self.name))
    }

    fn open_issue(&mut self, title: &str, body: &str) -> u64 {
        self.last_number += 1;
        self.issues.push(Issue {
            number: self.last_number,
            title: title.to_string(),
            body: body.to_string(),
            open: true,
        });
        self.last_number
    }

    pub fn private(mut self) -> Self {
        self.visibility = Visibility::Private;
        self
    }

    pub fn archived(mut self) -> Self {
        self.archived = true;
        self
    }

    fn branch(&self, name: &str) -> Option<&BTreeMap<String, String>> {
        if name == DEFAULT_BRANCH {
            Some(&self.files)
        } else {
            let commits = self.branches.get(name)?;
            commits.last().map(|head| &head.files)
        }
    }
}

impl DependabotPr {
    /// Titled `title`, with Dependabot's commit `head_sha` as its only
    /// one. Like Dependabot's, it is labeled `dependencies` and based on
    /// the default branch.
    pub fn new(title: &str, head_sha: &str) -> Self {
        Self {
            title: title.to_string(),
            body: String::new(),
            author: "dependabot[bot]".to_string(),
            base: DEFAULT_BRANCH.to_string(),
            labels: vec![
                "dependencies".to_string(),
                "no-news-fragment-needed".to_string(),
            ],
            draft: false,
            from_fork: false,
            commits: vec![dependabot_commit(head_sha)],
            push_before_merge: None,
            failed_merge: None,
        }
    }

    /// As the check opens one in CI: by the baseline App, with its commit
    /// `head_sha`, its label and the report marker for `check_id`.
    pub fn of_the_check(title: &str, head_sha: &str, check_id: &str) -> Self {
        let app = "whmade-baseline[bot]";
        let commit = PullRequestCommit {
            author: Some(app.to_string()),
            ..dependabot_commit(head_sha)
        };
        Self {
            body: format!("<!-- baseline-report item\n{check_id}\n-->\n"),
            commits: vec![commit],
            ..Self::new(title, head_sha)
        }
        .by(app)
        .labeled(&["no-news-fragment-needed"])
    }

    /// Opened by `login` instead.
    pub fn by(mut self, login: &str) -> Self {
        self.author = login.to_string();
        self
    }

    /// Based on `branch` instead.
    pub fn based_on(mut self, branch: &str) -> Self {
        self.base = branch.to_string();
        self
    }

    /// Labeled `labels` instead.
    pub fn labeled(mut self, labels: &[&str]) -> Self {
        self.labels = labels.iter().map(ToString::to_string).collect();
        self
    }

    pub fn draft(mut self) -> Self {
        self.draft = true;
        self
    }

    /// From a branch in a fork instead.
    pub fn from_fork(mut self) -> Self {
        self.from_fork = true;
        self
    }

    /// Adds `commit` on top: it becomes the head.
    pub fn with_commit(mut self, commit: PullRequestCommit) -> Self {
        self.commits.push(commit);
        self
    }

    /// Has someone push `commit` to its branch when the merger asks for the
    /// merge.
    pub fn pushed_before_merge(mut self, commit: PullRequestCommit) -> Self {
        self.push_before_merge = Some(commit);
        self
    }

    /// Has GitHub refuse each merge of it with `reason`, as for a conflict.
    pub fn unmergeable(mut self, reason: &str) -> Self {
        self.failed_merge = Some(FailedMerge::Refused(reason.to_string()));
        self
    }

    /// Has each request to merge it fail with `error`, as on a 5xx or a
    /// network error.
    pub fn failing_merge(mut self, error: &str) -> Self {
        self.failed_merge = Some(FailedMerge::Failed(error.to_string()));
        self
    }
}

/// Commit `sha` as Dependabot makes one: authored by Dependabot, committed
/// and signed by GitHub.
pub fn dependabot_commit(sha: &str) -> PullRequestCommit {
    PullRequestCommit {
        sha: sha.to_string(),
        author: Some("dependabot[bot]".to_string()),
        committer: Some("web-flow".to_string()),
        verified: true,
        message: "Bump a dependency".to_string(),
        tree: format!("{sha}-tree"),
    }
}

/// `files` with `changes` written over them.
fn with_files(
    files: &BTreeMap<String, String>,
    changes: &[(&str, &str)],
) -> BTreeMap<String, String> {
    let mut files = files.clone();
    for (path, content) in changes {
        files.insert(path.to_string(), content.to_string());
    }
    files
}

/// A stand-in for the sha of the git tree holding `files`: the same for the
/// same files, another for others.
fn tree(files: &BTreeMap<String, String>) -> String {
    let mut hasher = DefaultHasher::new();
    files.hash(&mut hasher);
    format!("{:040x}", hasher.finish())
}

/// What GitHub set on the new `whmade/baseline` (probe of 2026-12-12).
fn new_repo_settings() -> BTreeMap<Setting, SettingValue> {
    BTreeMap::from([
        (Setting::HasWiki, true.into()),
        (Setting::HasProjects, true.into()),
        (Setting::AllowMergeCommit, true.into()),
        (Setting::AllowSquashMerge, true.into()),
        (Setting::SquashMergeCommitTitle, "COMMIT_OR_PR_TITLE".into()),
        (Setting::SquashMergeCommitMessage, "COMMIT_MESSAGES".into()),
        (Setting::AllowRebaseMerge, true.into()),
        (Setting::AllowUpdateBranch, false.into()),
        (Setting::AllowAutoMerge, false.into()),
        (Setting::DeleteBranchOnMerge, false.into()),
        (Setting::DefaultWorkflowPermissions, "read".into()),
        (Setting::PrivateVulnerabilityReporting, false.into()),
        (Setting::DependabotAlerts, true.into()),
        (Setting::DependabotSecurityUpdates, false.into()),
        (Setting::SecretScanning, "disabled".into()),
        (Setting::SecretScanningPushProtection, "disabled".into()),
    ])
}

impl GitHub for FakeOrg {
    fn list_repos(&self) -> anyhow::Result<Vec<Repo>> {
        Ok(self
            .repos
            .values()
            .map(|repo| Repo {
                owner: self.owner.clone(),
                name: repo.name.clone(),
                visibility: repo.visibility,
                archived: repo.archived,
                default_branch: DEFAULT_BRANCH.to_string(),
            })
            .collect())
    }

    fn read_file(&self, repo: &Repo, path: &str) -> anyhow::Result<Option<String>> {
        Ok(self.repo(repo)?.files.get(path).cloned())
    }

    fn read_file_at(
        &self,
        repo: &Repo,
        git_ref: &str,
        path: &str,
    ) -> anyhow::Result<Option<String>> {
        let fake = self.repo(repo)?;
        let mut commits = fake.branches.values().flatten();
        let files = match fake.branch(git_ref) {
            Some(files) => files,
            None => match commits.find(|commit| commit.listed.sha == git_ref) {
                Some(commit) => &commit.files,
                None => bail!("{} has no branch or commit {git_ref}", fake.name),
            },
        };
        Ok(files.get(path).cloned())
    }

    fn latest_release(&self, repo: &str) -> anyhow::Result<Option<String>> {
        Ok(self.latest_releases.get(repo).cloned())
    }

    fn read_setting(&self, repo: &Repo, setting: Setting) -> anyhow::Result<Option<SettingValue>> {
        let repo = self.repo(repo)?;
        if repo.refused.contains(&setting) {
            return Err(RefusedByPlan.into());
        }
        // GitHub Free on a private repo (probes of git-foo and gerrit-pr):
        // auto merge reads as off, `security_and_analysis` as null, and
        // private vulnerability reporting answers 404.
        if repo.visibility == Visibility::Private {
            match setting {
                Setting::AllowAutoMerge => return Ok(Some(false.into())),
                Setting::PrivateVulnerabilityReporting
                | Setting::SecretScanning
                | Setting::SecretScanningPushProtection => return Ok(None),
                _ => {}
            }
        }
        Ok(repo.settings.get(&setting).cloned())
    }

    fn read_rulesets(&self, repo: &Repo) -> anyhow::Result<Vec<Ruleset>> {
        let repo = self.repo(repo)?;
        // GitHub Free refuses rulesets on a private repo (probe of git-foo).
        if repo.refuses_rulesets || repo.visibility == Visibility::Private {
            return Err(RefusedByPlan.into());
        }
        Ok(repo.rulesets.clone())
    }

    fn list_open_pull_requests(&self, repo: &Repo) -> anyhow::Result<Vec<PullRequest>> {
        Ok(self
            .repo(repo)?
            .pull_requests
            .iter()
            .filter(|pr| pr.open)
            .map(|pr| pr.pull_request.clone())
            .collect())
    }

    fn list_open_issues(&self, repo: &Repo) -> anyhow::Result<Vec<Issue>> {
        let issues = &self.repo(repo)?.issues;
        Ok(issues.iter().filter(|issue| issue.open).cloned().collect())
    }

    fn branch_exists(&self, repo: &Repo, name: &str) -> anyhow::Result<bool> {
        Ok(self.repo(repo)?.branch(name).is_some())
    }

    fn create_branch_deleting(
        &mut self,
        repo: &Repo,
        name: &str,
        commit: &Commit,
        deleted: &[String],
    ) -> anyhow::Result<()> {
        self.repo_mut(repo)?
            .create_branch(name, DEFAULT_BRANCH, commit, deleted)
    }

    fn update_branch(&mut self, repo: &Repo, update: &BranchUpdate) -> anyhow::Result<String> {
        self.repo_mut(repo)?.update_branch(update)
    }

    fn open_pull_request(&mut self, repo: &Repo, pr: &NewPullRequest) -> anyhow::Result<u64> {
        self.repo_mut(repo)?.open_pull_request(pr, DEFAULT_BRANCH)
    }

    fn open_stack(&mut self, repo: &Repo, prs: &[StackedPullRequest]) -> anyhow::Result<Opened> {
        let fake = self.repo_mut(repo)?;
        check_stack_size(prs)?;
        let mut base = DEFAULT_BRANCH;
        let mut numbers = Vec::new();
        for (below, pr) in prs.iter().enumerate() {
            let head = &pr.pull_request.head;
            let created = fake.create_branch(head, base, &pr.commit, &pr.deleted);
            created.map_err(|error| partway(error, prs, &numbers, below))?;
            let opened = fake.open_pull_request(&pr.pull_request, base);
            numbers.push(opened.map_err(|error| partway(error, prs, &numbers, below + 1))?);
            base = head;
        }
        let chained = !fake.has_stacked_prs;
        if !chained {
            fake.stacks.push(numbers.clone());
        }
        Ok(Opened { numbers, chained })
    }

    fn add_labels(&mut self, repo: &Repo, number: u64, labels: &[&str]) -> anyhow::Result<()> {
        let fake_repo = self.repo_mut(repo)?;
        if let Some(error) = &fake_repo.failing_labels {
            bail!("{error}");
        }
        let pr_labels = &mut fake_repo.pull_request_mut(number)?.pull_request.labels;
        for &label in labels {
            if !pr_labels.iter().any(|name| name == label) {
                pr_labels.push(label.to_string());
            }
        }
        Ok(())
    }

    fn edit_pull_request(
        &mut self,
        repo: &Repo,
        number: u64,
        title: Option<&str>,
        body: Option<&str>,
    ) -> anyhow::Result<()> {
        let pr = &mut self.repo_mut(repo)?.pull_request_mut(number)?.pull_request;
        pr.title = title.unwrap_or(&pr.title).to_string();
        pr.body = body.unwrap_or(&pr.body).to_string();
        Ok(())
    }

    fn comment_on_pull_request(
        &mut self,
        repo: &Repo,
        number: u64,
        text: &str,
    ) -> anyhow::Result<()> {
        let pr = self.repo_mut(repo)?.pull_request_mut(number)?;
        pr.comments.push(text.to_string());
        Ok(())
    }

    fn close_pull_request(&mut self, repo: &Repo, number: u64) -> anyhow::Result<()> {
        self.repo_mut(repo)?.pull_request_mut(number)?.open = false;
        Ok(())
    }

    fn create_issue(&mut self, repo: &Repo, title: &str, body: &str) -> anyhow::Result<u64> {
        Ok(self.repo_mut(repo)?.open_issue(title, body))
    }

    fn list_pull_request_commits(
        &self,
        repo: &Repo,
        number: u64,
    ) -> anyhow::Result<Vec<PullRequestCommit>> {
        let fake = self.repo(repo)?;
        let prs = &fake.pull_requests;
        let pr = prs.iter().find(|pr| pr.pull_request.number == number);
        let pr = pr.with_context(|| format!("{} has no PR #{number}", repo.name))?;
        let base = fake.branches.get(&pr.pull_request.base);
        let base = base.map(Vec::as_slice).unwrap_or_default();
        let commits = fake.branches[&pr.pull_request.head].iter();
        let commits = commits.filter(|commit| !base.contains(commit));
        let listed = commits.map(|commit| commit.listed.clone());
        Ok(listed.take(MOST_LISTED_COMMITS).collect())
    }

    fn changes_lacked(
        &self,
        repo: &Repo,
        own: &str,
        other: &str,
    ) -> anyhow::Result<Option<Vec<String>>> {
        let fake = self.repo(repo)?;
        let (own, other) = (fake.history(own)?, fake.history(other)?);
        if other.iter().all(|commit| own.contains(commit)) {
            return Ok(None);
        }
        let shared = other.iter().rev().find(|commit| own.contains(commit));
        let before = shared.map_or(&fake.files, |commit| &commit.files);
        let after = &other.last().expect("a commit").files;
        let mut paths: Vec<String> = before.keys().chain(after.keys()).cloned().collect();
        paths.sort();
        paths.dedup();
        paths.retain(|path| before.get(path) != after.get(path));
        Ok(Some(paths))
    }

    fn list_check_runs(&self, repo: &Repo, sha: &str) -> anyhow::Result<Vec<CheckRun>> {
        let repo = self.repo(repo)?;
        if let Some(error) = &repo.failing_check_runs {
            bail!("{error}");
        }
        Ok(repo.check_runs.get(sha).cloned().unwrap_or_default())
    }

    fn list_statuses(&self, repo: &Repo, sha: &str) -> anyhow::Result<Vec<CommitStatus>> {
        let statuses = self.repo(repo)?.statuses.get(sha).into_iter().flatten();
        Ok(statuses.rev().cloned().collect())
    }

    fn squash_merge(&mut self, repo: &Repo, number: u64, sha: &str) -> anyhow::Result<()> {
        let fake = self.repo_mut(repo)?;
        let prs = &mut fake.pull_requests;
        let pr = prs.iter_mut().find(|pr| pr.pull_request.number == number);
        let Some(pr) = pr.filter(|pr| pr.open) else {
            bail!("{} has no open PR #{number}", repo.name);
        };
        if let Some(listed) = pr.push_before_merge.take() {
            pr.pull_request.head_sha = listed.sha.clone();
            let commits = fake.branches.get_mut(&pr.pull_request.head);
            let commits = commits.expect("the head branch");
            let files = commits.last().expect("a branch has a commit").files.clone();
            commits.push(FakeCommit { listed, files });
        }
        if pr.pull_request.head_sha != sha {
            return Err(HeadMoved.into());
        }
        match &pr.failed_merge {
            Some(FailedMerge::Refused(reason)) => {
                let reason = reason.clone();
                return Err(MergeRefused { reason }.into());
            }
            Some(FailedMerge::Failed(error)) => bail!("{error}"),
            None => {}
        }
        pr.open = false;
        pr.merged_head = Some(sha.to_string());
        Ok(())
    }
}
