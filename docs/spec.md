# whmade baseline: one standard for every repo, kept in place by a drift check

## Problem Statement

Every time I create a repo in the whmade org I redo the same setup by hand: squash only merges, a ruleset that is ready the moment the repo goes public, a license, CI workflows, agent configuration, labels, templates, Dependabot, security toggles. GitHub offers nothing on the Free plan that applies all of this to a new repo, and nothing at all that keeps it applied afterwards.

The result is visible in the four existing repos (cssh-rs, gerrit-pr, git-foo, claude-marketplace). The shared files have drifted apart: fixes to the Dependabot auto merge workflow in cssh-rs never reached gerrit-pr, only git-foo is squash only, the agent skills config differs between repos, and licenses and required checks vary for no documented reason. When I fix something once, I have to remember to fix it in every other repo, and I usually don't.

## Solution

A new public repo, `whmade/baseline`, defines the org standard (the baseline) and holds everything needed to apply it:

- The baseline itself: which files every repo must have, which settings and ruleset every repo must use, split into a language neutral `base` layer and a `rust` layer.
- Reusable workflows that repos call instead of carrying their own copies of shared CI logic.
- A Rust CLI, `baseline`, with two jobs:
  - `baseline check` compares every repo against the baseline and reports each drift as a GitHub PR (for files) or a GitHub issue (for settings). It never changes anything by itself. Every report offers two ways out: comply with the baseline, or diverge and document why in the repo's own baseline file.
  - `baseline automerge` merges green update PRs across all repos, Dependabot's and the check's for a `baseline` release, replacing today's per repo workflow and its personal access token.
- Scheduled workflows that run both weekly, the merger the day after Dependabot's weekly updates, both also on demand, and the check for the updates alone when a release of `baseline` is published.

A new repo needs nothing but a README. On the next run (or right away, if I trigger the check by hand) it gets one PR with every missing file and one issue listing every setting to change. After that PR merges, every later drift is reported one item at a time, and each repo records its intentional differences next to its own code.

## User Stories

### Starting a new repo

1. As the maintainer, I want to create a repo in the GitHub UI with only a README and have the full setup proposed to me, so that starting a repo needs no local tooling.
2. As the maintainer, I want to trigger the check by hand for one repo right after creating it, so that I don't wait for the weekly run.
3. As the maintainer, I want a new repo to get one bundled PR containing every missing starter file and synced file, so that the first setup is a single review.
4. As the maintainer, I want a new repo to get one bundled issue listing every setting that differs from the baseline, so that I can work through the settings in one sitting.
5. As the maintainer, I want an empty new repo to get only the `base` layer, so that a repo that won't be Rust doesn't receive Rust files I'd have to delete.
6. As the maintainer, I want a repo that already has a `Cargo.toml` to be detected as a Rust repo, so that its first PR includes the `rust` layer without me declaring it.
7. As the maintainer, I want the bundled PR to add the repo's baseline file with the detected layers, so that every later run knows which layers apply.
8. As the maintainer, I want to diverge inside the bundled PR by removing files and adding exceptions before I merge it, so that the repo starts out documented rather than drifted.
9. As the maintainer, I want starter files to come with the repo name already filled in, so that I don't edit placeholders by hand.

### Drift reporting

10. As the maintainer, I want each drifted file reported as its own PR once a repo has adopted the baseline, so that I can comply or diverge file by file.
11. As the maintainer, I want files that only work together to arrive as one PR each, linked into a GitHub stack in the order they depend on each other, so that each PR stays small and merging the stack in order never breaks CI.
12. As the maintainer, I want each drifted setting reported as its own issue, so that I can comply or diverge setting by setting.
13. As the maintainer, I want every drift PR and issue to describe both options, comply and diverge, so that closing it always leaves the repo either fixed or documented.
14. As the maintainer, I want the diverge option to include a ready to paste exception entry with a placeholder for the reason, so that documenting a divergence takes seconds.
15. As the maintainer, I want a settings issue to tell me where to click in the GitHub UI and also give me a `gh api` command that makes the same change, so that I can comply either way.
16. As the maintainer, I want the check to never change a repo, its settings, its branches or its issues by itself, so that nothing in my repos changes without me deciding it.
17. As the maintainer, I want a drift that already has an open issue or PR not to be reported again, so that I don't get duplicates every day.
18. As the maintainer, I want a drift to be reported again when its issue or PR was closed but the drift is still there, so that a sloppy close doesn't silently hide it.
19. As the maintainer, I want an open drift PR that I haven't touched to be refreshed when the baseline changes, so that I never merge an outdated version.
20. As the maintainer, I want the check to leave a drift PR alone once I've pushed to it, so that my own edits (for example a divergence) are never overwritten.
21. As the maintainer, I want every report to show the check id of each item, so that I can copy it straight into an exception.
22. As the maintainer, I want drift PRs and issues authored by a bot, so that I can tell them apart from my own work at a glance.

### Exceptions

23. As the maintainer, I want each repo to keep its exceptions in its own baseline file, so that divergences are reviewed in PRs and live next to the code they explain.
24. As the maintainer, I want every exception to require a reason, so that a divergence is never undocumented.
25. As the maintainer, I want an exception without an expected value to make the check ignore that item, so that a repo can opt out of a file or setting completely.
26. As the maintainer, I want an exception with an expected value to make the check compare against that value, so that a repo that diverged is still caught if it drifts away from its own declared choice.
27. As the maintainer, I want a repo to opt out of the baseline entirely by declaring no layers, so that repos like `.github` that hold only brand assets stay untouched.
28. As the maintainer, I want an invalid baseline file (unreadable, unknown check id, exception without reason) to be reported as its own issue, so that a typo doesn't silently disable the check for that repo.

### Retired files

29. As the maintainer, I want files the baseline no longer contains to be listed as retired, so that the check proposes deleting them from every repo instead of leaving them behind.
30. As the maintainer, I want a retired file that was renamed to be handled in one PR that adds the new file and deletes the old one, so that a rename is one review.
31. As the maintainer, I want the leftover branch cleanup workflow, the Dependabot auto merge workflow, `renovate.json` and `LICENSE.txt` retired from the start, so that the first runs already clean up known leftovers.

### Merge settings and ruleset

32. As the maintainer, I want every repo to allow squash merges only, with the PR title as commit title and the PR body as commit message, so that the history has one clean commit per PR.
33. As the maintainer, I want delete branch on merge, auto merge allowed and the update branch button on in every repo, so that PR housekeeping works the same everywhere.
34. As the maintainer, I want wiki and projects off in every repo, so that unused features don't collect content.
35. As the maintainer, I want one standard ruleset on the default branch and on every `*-maintenance` branch, so that every repo is protected the same way the moment it goes public.
36. As the maintainer, I want that ruleset to block deletion and force pushes, require a PR with zero approvals and resolved conversations, require the `ci-summary` and news fragment checks, and allow only squash merges, so that nothing lands on a protected branch without passing CI.
37. As the maintainer, I want to be able to bypass the ruleset, so that I can still fix things in an emergency.
38. As the maintainer, I want a repo with extra required checks to declare them as an exception with the expected list, so that the standard ruleset stays identical everywhere else.

### Security and Actions settings

39. As the maintainer, I want secret scanning, push protection, Dependabot alerts and Dependabot security updates on in every repo, so that every repo gets the free security features.
40. As the maintainer, I want the default `GITHUB_TOKEN` permissions to be read only in every repo, so that workflows only get write access where they ask for it.

### Files every repo gets

41. As the maintainer, I want an Apache 2.0 `LICENSE` in every repo by default, so that licensing is consistent unless a repo documents otherwise.
42. As the maintainer of claude-marketplace, I want to keep MIT by declaring an exception, so that the plugin ecosystem's license convention still holds there.
43. As an outside contributor, I want a SECURITY.md, bug and feature issue templates and a PR template in every repo, so that I know how to report problems and propose changes anywhere in the org.
44. As the maintainer, I want those community files to be real files in each repo, kept in sync by the check, so that they show up in clones and agents can read them.
45. As the maintainer, I want labels defined in a synced labels file and applied by a synced workflow, so that every repo has the same labels, including the ones issue templates use, plus any it names in a file of its own.
46. As the maintainer, I want the news fragment setup (fragment check, sticky PR comment, changelog config, fragments directory) in every repo, so that every change gets a changelog entry.
47. As the maintainer, I want the Dependabot config rendered from the repo's layers, so that every repo updates its Actions and a Rust repo also updates its crates, plus whatever the repo adds in its baseline file.
48. As the maintainer, I want each repo's baseline file to name the `baseline` release it follows, and one PR per repo that raises it together with the callers when a release is out, so that one line decides the release and no two callers can disagree.
49. As the maintainer, I want a `.gitattributes` in every repo, so that line endings behave the same across platforms.
50. As the maintainer, I want every repo to have a CI workflow ending in a `ci-summary` job, so that the ruleset can require the same check name everywhere.

### Agent configuration

51. As a coding agent working in a whmade repo, I want CLAUDE.md, the Claude settings and the agent skills config files to be present and identical in shape across repos, so that skills behave the same in every repo.
52. As a coding agent, I want the agent skills config (issue tracker, triage labels, domain docs) to name the repo I'm working in, so that I file issues in the right place.
53. As an outside contributor using an agent, I want the committed agent config to contain nothing about the maintainer's personal workflow, so that my agent isn't steered into a setup I don't have.
54. As the maintainer, I want AGENTS.md to be a starter file, so that each repo's own instructions and repo overrides are never overwritten by the check.
55. As the maintainer, I want an empty GLOSSARY.md in every new repo, so that domain modeling has a place to start.

### Rust layer

56. As the maintainer of a Rust repo, I want formatting, clippy with warnings as errors, and locked tests from one shared workflow, on the operating systems my repo builds for, so that every Rust repo is checked the same way without running on systems it doesn't support.
57. As the maintainer of a Rust repo, I want shared workflows that prepare a release when I label an issue in `baseline` and, once I merge the version's PR, draft the release with a binary for each target my repo lists, for me to publish, and then port the published version into `main`, so that releasing is the same in every Rust repo and needs no local tooling.
58. As the maintainer of a Rust repo, I want starter files for the toolchain, rustfmt, clippy and `.gitignore`, so that a new Rust repo builds from day one.
59. As the maintainer of cssh-rs, I want my own larger CI to call the shared Rust checks and keep its extra jobs, so that I share what is common without giving up coverage, e2e tests, demos or Windows packaging.

### Shared workflows and versions

60. As the maintainer, I want repos to call shared workflows from `baseline` through small synced caller files, so that shared CI logic lives in one place.
61. As the maintainer, I want every caller pinned to an exact `baseline` release, so that a workflow change never reaches a repo without a PR tested by that repo's own CI.
62. As the maintainer, I want the check to compare each repo with the release it follows, its callers' pins included, so that a repo is offered a release's changes only once it moved to it, and a pin changed by hand doesn't stay.
63. As the maintainer, I want the check's PR for a caller to pin the release the repo follows, so that a caller never ends up with new content on an old release.
64. As the maintainer, I want `baseline` to run its own shared workflows on its own PRs before a release, so that a broken workflow is caught before any repo is asked to adopt it.

### Private repos

65. As the maintainer, I want the check to try every item on every repo, including private ones, so that nothing is skipped by assumption.
66. As the maintainer, I want API calls that the Free plan refuses on private repos to show up as warnings in the run summary instead of failures or issues, so that private repos don't produce noise I can't act on.
67. As the maintainer, I want the next run after a repo goes public (or a manual run) to report the ruleset and security items that were only warnings before, so that a repo isn't public without protection for long.

### Dependabot merging

68. As the maintainer, I want Dependabot PRs merged automatically once their required checks pass, so that dependency updates don't pile up.
69. As the maintainer, I want that merging done centrally by the baseline App, so that no repo needs a personal access token or any secret for it.
70. As the maintainer, I want the merger to merge only updates: Dependabot's under today's guards (author is Dependabot, base is the default branch, the `dependencies` label is set, not a draft) and the check's to a `baseline` release under the same ones but the label, so that every other PR waits for a person.
71. As the maintainer, I want the merger to refuse an update that contains any commit not made by its author, so that a forged or tampered PR is never merged, just as today's `github.actor` guard prevents.
72. As the maintainer, I want the merger to work on private repos by checking the required checks itself, so that private repos get the same treatment even though Free doesn't enforce rulesets there.
73. As the maintainer, I want the merger to never merge a PR with failing or pending required checks, so that it can't land a broken update.

### Operation

74. As the maintainer, I want the check and the merger to run weekly, the merger the day after Dependabot's weekly updates, and the check also when a `baseline` release is published, then for the updates alone, in the public `baseline` repo, so that they don't consume the org's exhausted private Actions minutes.
75. As the maintainer, I want both to authenticate as a GitHub App owned by whmade whose key lives only in `baseline`, so that no credential expires and nothing personal is involved.
76. As the maintainer, I want to run the check locally as a dry run that prints all drift without opening anything, so that I can preview the effect of a baseline change.
77. As the maintainer, I want each run to end with a summary per repo (drift found, reported, already reported, warnings), so that I can see the state of the org at a glance.
78. As the maintainer, I want archived repos skipped, so that the check doesn't report drift nobody will fix.
79. As the maintainer, I want `baseline` itself to follow the baseline, so that it is held to the same standard as everything else.

## Implementation Decisions

### Vocabulary

- **Baseline:** the org standard. Also the name of the repo that defines it.
- **Layer:** a named part of the baseline. `base` applies to every repo; `rust` adds Rust specifics. When two layers define a file at the same path, the later layer wins (the `rust` CI starter replaces the `base` one).
- **Synced file:** must match the baseline's version, rendered for the repo.
- **Starter file:** must exist; its content is never compared after that.
- **Addition:** text that a repo's baseline file adds to a synced file.
- **Retired file:** must not exist. It may name the file that replaces it.
- **File group:** synced files that only work together, with a declared order.
- **Setting:** one prescribed value among repo settings, ruleset rules, security toggles and Actions settings.
- **Check id:** stable identifier of one file or setting, such as `file:LICENSE`, `setting:allow_rebase_merge` or `ruleset:required_status_checks`.
- **Drift:** a difference between a repo and the baseline that no exception covers.
- **Exception:** an entry in a repo's baseline file that documents a divergence.
- **Comply / diverge:** the two ways to resolve a drift: match the baseline, or add an exception.
- **New repo:** a repo whose default branch has no baseline file. There is no age limit, so the existing repos are new on their first run.
- **Bundle:** the single PR and single issue a new repo gets.
- **Caller:** a synced workflow file that calls a reusable workflow in `baseline`, pinned to an exact release.
- **Update:** the PR that moves an adopted repo to the latest `baseline` release.
- **Merger:** the weekly job that merges green Dependabot PRs and updates.

### Repos and plan

- `whmade/baseline` is a new **public** repo. It holds the baseline definition, the reusable workflows, the CLI and the scheduled workflows. It must be public for two reasons: the org has used up its private Actions minutes, and public repos (cssh-rs, claude-marketplace) can only call reusable workflows that live in public repos.
- `whmade/.github` stays private and keeps only profile and brand assets. It opts out through a baseline file with no layers.
- No GitHub template repos, no org default community health files, no org workflow templates. The check is the only mechanism.
- The org stays on GitHub Free. Team is only reconsidered if something important proves impossible without it.

### Per repo baseline file

Each repo has one baseline file (in the repo's `.github` directory) declaring the `baseline` release it follows, its layers, the Rust targets it builds for, the flags it adds to the Rust checks, its archives, its release notes, its additions to synced files and its exceptions. The shape agreed during design:

```yaml
release: v0.1.0
layers: [base, rust]
targets: [x86_64-unknown-linux-musl, aarch64-apple-darwin]
cargo-flags:
  fmt: [--, --config, max_width=120]
  clippy: [--all-features]
  test: [--all-features]
archive:
  name: git-foo-v{{VERSION}}-{{TARGET}}
  files: [README.md, LICENSE]
release-notes: templates/release_notes.md
additions:
  .github/ISSUE_TEMPLATE/bug_report.md: |
    - Terminal Emulator: [e.g. CMD.exe]
exceptions:
  - check: file:LICENSE
    reason: MIT, matching the Claude plugin ecosystem
  - check: ruleset:required_status_checks
    expected: [ci-summary, news-fragment-check / check, e2e]
    reason: e2e must gate merges here
```

- `release` is the only place that names the release a repo follows: the check renders the callers' pins from it. The bundle PR writes the latest one. Only `baseline` itself names none, since its callers call its own workflows by local path.
- `targets` lists the Rust targets the repo builds for: x86_64 and aarch64, each for Linux (musl), macOS and Windows. Without it, a repo builds for `x86_64-unknown-linux-musl` only. The reusable Rust workflows read it from the commit they run on, so a change takes effect in the PR that makes it, and the callers stay the same in every repo. The check only validates it.
- `cargo-flags` lists the flags the repo adds to `cargo fmt`, `cargo clippy` and `cargo test` in the Rust checks, each optional. They go after the command's own flags, for clippy before `-- -D warnings`, and each item stays one argument. They are per repo because no flag fits all: `--all-features` breaks a repo whose features exclude each other. Like `targets`, the reusable workflow reads them from the commit it runs on, and the check only validates them.
- `archive` sets the name of a release's archives, without the extension, and the files next to the binary. Each key is optional; without both, an archive is `<binary>-<target>` and holds only the binary. The release workflow reads them like `targets`, and the check only validates them. The name must have `{{TARGET}}`, since the archives of all targets end up in one directory, and no character GitHub replaces in the name of a release asset, or the `.sha256` would name a file that doesn't exist. No two files may have the same name, since they lie next to each other. PR builds and manual runs use the name too, so every build needs a version in `Cargo.toml`.
- `release-notes` names a template for the notes of a release, in which `{{VERSION}}` and `{{CHANGELOG}}` stand for the version and its changelog section; without it, the notes are that section. Only a push to a maintenance branch drafts a release, so the job that reads the key also fails if the template doesn't exist: the PR that sets a wrong path fails.
- `additions` maps the path of a synced file to text the repo adds to it (maintainer's decision, 2026-12-14).
  - `.github/dependabot.yml` takes more `updates` entries, `.github/ISSUE_TEMPLATE/bug_report.md` more fields in its "Versions" list.
  - The file's template decides where the text goes, with the variable `additions`, so a file can take some without a change to the CLI. The text is inserted as is, never evaluated as a template; only whitespace at its end is dropped.
  - The check renders the file with the additions and compares it in full, so its PRs, refreshes and updates carry them over. An addition is therefore in the baseline file and in the synced file: a repo changes the two in one PR, or only the baseline file and lets the check's PR bring the synced file along. An ignore exception for the whole file stays the last resort, since the repo then misses every later change to it.
  - Additions for a path that takes none in the repo's release and layers make the baseline file invalid, and so does a text that still has the placeholder of the check's PRs. No file of v1.1.0 or older takes any.
- `reason` is mandatory.
- Without `expected`, the item is ignored.
- With `expected`, the item is compared against that value instead of the baseline's. `expected` applies to settings; files and updates (`release:vX.Y.Z`) take ignore exceptions only.
- For `ruleset:required_status_checks`, `expected` is the list of the checks' names. The rule's other parameters, such as the app a check of the baseline is pinned to, stay the baseline's, so a repo that differs in one of them complies or ignores the item.
- The baseline file is itself a starter file. When it is missing, the layers are detected: a `Cargo.toml` at the repo root means `[base, rust]`, anything else (including an empty repo) means `[base]`.
- An invalid baseline file is reported as an issue of its own, and the repo's other items are skipped until it is fixed.

### Base layer

- **Settings:** squash merge only; squash commit title from the PR title and message from the PR body; delete branch on merge on; auto merge allowed; update branch button on; wiki off; projects off; private vulnerability reporting on (SECURITY.md sends reporters there); secret scanning on; push protection on; Dependabot alerts on; Dependabot security updates on; default `GITHUB_TOKEN` permissions read only. Each is its own check id.
- **Ruleset**, one per repo, identical everywhere, each rule its own check id:
  - targets the default branch and `*-maintenance` branches;
  - blocks deletion and force pushes;
  - requires a PR with zero approvals and resolved conversations; allows only squash merges, which adds no merge commits. `required_linear_history` stays out: one old merge commit in `main` makes it block creating `X.Y-maintenance` (Further Notes);
  - requires the status checks `ci-summary` and the news fragment check under the name GitHub reports for it (a job in a called workflow reports as `<caller job> / <called job>`), but not on the push that creates a branch, since `main`'s head commit, which `X.Y-maintenance` starts from, has no `ci-summary`;
  - the maintainer (`whme`) can bypass.
- **Synced files:**
  - Apache 2.0 `LICENSE`;
  - SECURITY.md, bug and feature issue templates, PR template;
  - labels file, plus a caller for the label sync workflow. A repo names labels of its own in an optional `.github/repo-labels.yml`, which is neither synced nor drift;
  - callers for the news fragment check and the sticky PR comment, plus the news fragment config (one file group);
  - `.gitattributes`;
  - Dependabot config rendered from the layers (Actions for every repo except `whmade/baseline`'s, crates for `rust`);
  - CLAUDE.md that only points at AGENTS.md;
  - Claude settings enabling the whmade marketplace and mattpocock-skills;
  - agent skills config files for issue tracker, triage labels and domain docs, with the repo name filled in;
  - an agent doc on how to release the repo, in every repo, since `baseline` holds the logic for all releases (maintainer's decision, 2026-12-13). Only `baseline` has the release form; the doc links to it.
- **Starter files:** README; AGENTS.md with a short agent skills section pointing at the config files (repo overrides stay here); empty GLOSSARY.md; news fragments directory placeholder; a CI workflow whose `ci-summary` job passes; the baseline file.
- **Retired files:** the delete merged branches workflow, the Dependabot auto merge workflow, `renovate.json`, and `LICENSE.txt` (replaced by `LICENSE`).
- The maintainer's personal Paseo workflow is not part of the baseline. It belongs in the maintainer's user level agent config.

### Rust layer

- **Synced callers:** Rust checks (`cargo fmt --check`, clippy with `-D warnings`, `cargo test --locked`, clippy and tests on the runners of the repo's `targets`, each command with the repo's `cargo-flags`); release (the repo's `targets`; drafts a GitHub release when a new version lands on an `X.Y-maintenance` branch, see Releases of Rust repos); release port (opens the PR that ports a published release into `main`).
- **Starter files:** a CI workflow that calls the Rust checks and ends in `ci-summary` (replaces the `base` CI starter); toolchain, rustfmt and clippy config; `.gitignore`.
- No cargo-deny and no coverage in the shared layer.

### Releases of Rust repos

- **Prepare release** is a workflow of `baseline`, started by the label `start-release` on an issue of its release form, or from its Actions tab, with the repo, the branch and the release type: minor or major from `main`, patch from `X.Y-maintenance`. Any other combination fails. A repo without a `vX.Y.Z` tag or release (drafts included) releases the version in its `Cargo.toml` as is.
- It runs in `baseline` for every Rust repo, like the check and the merger, so that the App's key stays there. Were it a secret of every repo or of the org, a leak from any repo's workflows could mint tokens for all of them. Each run's token covers only the repo it releases, and no step runs code of that repo, which could read the key from the job. Private repos need nothing extra, since the App is installed on all repos.
- **The release issue** lives in `baseline`, not in the released repo (maintainer's decision, 2026-12-13). GitHub runs an issue's workflows only in the issue's repo, so one elsewhere would need a credential in that repo that can start releases of every repo, a webhook server, or polling.
  - Opening the issue starts nothing (maintainer's decision, 2026-12-13); adding the label `start-release` does, also while opening it (maintainer's decision, 2026-12-14). A comment on each new release issue of the maintainer says so, unless it has the label already (maintainer's decision, 2026-12-14). First the trigger was assigning the App, but GitHub refuses that and documents no setting that allows it ([#240](https://github.com/whmade/baseline/issues/240)). Only `baseline` has the label, in `.github/repo-labels.yml`.
  - Only open issues that the maintainer (`whme`) opened count (maintainer's decision, 2026-12-13). Anyone can open an issue in a public repo, so every job of the workflow is skipped for anyone else's, whatever its labels. The workflow compares the user id, the one the ruleset lets bypass, since a login can change hands.
  - The form's repos are a list kept by hand, for now only `baseline` (maintainer's decision, 2026-12-14). GitHub can't fill a form's options from the org's repos. The list limits only the form: the workflow takes any repo's name from the issue.
  - The triage role can label an issue, so whoever adds the label needs write access to `baseline`, which running Prepare release by hand needs too. Only after both checks does a job get the App's key.
  - The values are read from the issue as it is when the label is added. Until then the Moderate role, which is below write, can edit them too, so check them before adding it. A changed value can only prepare another release, which starts no sooner than its PR is merged. The form leaves no trace on an issue, so any issue whose text starts like the form's counts as one. That lets agents open it with `gh`.
  - The label also moves the issue to the status "In progress" (maintainer's decision, 2026-12-14). It stays there if preparing fails. [Issue statuses](https://docs.github.com/en/issues/tracking-your-work-with-issues/learning-about-issues/about-issue-statuses) are in public preview, so failing to set one doesn't stop the release.
  - The workflow links the PR on the issue or, if preparing fails, the run. Either way it removes the label, since only adding one starts a run; adding it again tries again.
  - Once the version's PR is merged, the issue gets a comment with a link to the release run, and once that run has drafted the release, one with a link to the draft, to verify and publish (maintainer's decision, 2026-12-14). Only `baseline`'s own releases get them: another repo's run starts no workflow in `baseline`, and its token can't comment there. The workflow that comments follows the release runs (`workflow_run`), so GitHub runs it as it is on `main`, also for a patch of an older maintenance branch, and the release caller needs no further permission.
  - The issue stays open until the release is available (maintainer's decision, 2026-12-14); merging the port into `main` closes it. Publishing can't: it starts workflows only in the released repo, whose token can't close an issue in `baseline`. But merging a PR into `main` with `Closes whmade/baseline#N` in its text closes the issue from any repo. The version's PR names the issue without such a keyword, and the port takes it from there, not from the commit, since some repos still squash without the PR's text. A release prepared from the Actions tab has no issue to close.
- In the released repo it creates `X.Y-maintenance` from `main` if it is missing and opens the PR "Version X.Y.Z" into it, which sets the version in `Cargo.toml` (`[package]` or `[workspace.package]`) and `Cargo.lock`, and turns the news fragments into the version's `CHANGELOG.md` section.
- A minor or major version always starts from `main`, also when its `X.Y-maintenance` exists: preparing it again after `main` moved on would otherwise release the old state.
- Preparing a version again replaces the branches of the earlier attempt, unless the last PR of that version names another issue that is still open (maintainer's decision, 2026-12-14). Otherwise the new PR would also show what `main` got since.
  - It replaces `X.Y-maintenance` only for a minor or major version, and only if the branch has no commit that `main` lacks. One with commits of its own stays, and the PR brings it up to `main`.
  - It deletes both branches in one atomic push, right before it creates them again, so a run that fails earlier leaves the old PR alone. The push is refused if `X.Y-maintenance` got a commit since the run looked at it.
  - The ruleset blocks deleting `X.Y-maintenance` for the App. The run then stops before deleting anything and shows the command with which the maintainer, who can bypass the ruleset, deletes it. On private repos, where Free enforces no ruleset, the App deletes it itself.
- Prepare release passes changelogging the version in a temporary copy of `changelogging.toml`, so the synced file keeps `version = "unreleased"` and a release leaves no drift.
- It pushes and opens the PR as the baseline App, because the CI of a PR opened with `GITHUB_TOKEN` waits for an approval.
- **Release** builds the repo's `targets` on every push to a `*-maintenance` branch, except the one that creates it: that commit is `main`'s, without the "Version X.Y.Z" PR. If the version in `Cargo.toml` has no release yet (drafts included), it then drafts the release `vX.Y.Z` with an archive and a `.sha256` per target, and the version's changelog section as notes, or the repo's `release-notes` template filled in with it. A missing section fails the release either way. PRs that change the caller or the baseline file, and manual runs, only build.
- Each archive gets a build provenance attestation, in public repos only (Free has none for private repos) and not in builds of PRs from forks or by Dependabot, which get no OIDC token.
- The maintainer publishes the draft. Only then does GitHub create the tag `vX.Y.Z`.
- **Port release** then opens a second PR "Version X.Y.Z", into `main`: it raises the version if it is lower, deletes the news fragments the release used up and adds the version's changelog section. Without it, the next release from `main` would start from the old version and list those fragments again. The port comes from the maintenance branch and only after publishing (maintainer's decision, 2026-12-13).
  - It takes all three from the released tag and commits them on a branch off `main`. `X.Y-maintenance` itself can't be the PR's head: the ruleset allows only squash merges, so for git `main` never has the earlier ports, and each patch would conflict in `CHANGELOG.md`.
  - It runs in the released repo, since publishing starts workflows only there. In `baseline` the App opens the PR, so its CI runs at once (maintainer's decision, 2026-12-14). The App could open it in any other repo too, but only from `baseline`, where its key stays and where publishing in another repo starts nothing. So there `GITHUB_TOKEN` opens it: GitHub holds back the [CI of such a PR](https://docs.github.com/en/actions/concepts/security/github_token) until the maintainer approves it on the PR, and the repo has to let Actions create PRs (Settings, Actions, General), as every repo of whmade does today.
  - GitHub runs the workflows as they are at the released tag. For a tag without the caller, the maintainer starts the port by hand with the tag as input.

### The check

- **Scope:** every repo in the org that isn't archived, or a single repo when given one.
- **Release:** each repo is compared with the definition of the release its baseline file names (maintainer's decision, 2026-12-13), so it is offered nothing that release doesn't have; a new repo with the latest one. `baseline` itself is compared with its checked out definition, since its own files and exceptions change together with it. The CLI is the one on `main` and has to read the definition of every release a repo still follows.
- **Per repo:** read the baseline file (or detect layers), render the expected files and settings, compare against the repo's default branch and settings, remove items covered by exceptions, then report.
- **New repos** get one bundle PR (every missing or differing file, plus the baseline file) and one bundle issue (every differing setting). Divergence at this stage happens by editing the bundle PR.
- **Adopted repos** get one PR per drifted file and one issue per drifted setting. Each file group becomes one PR per file, linked as a GitHub stack in the group's order; a group with only one drifted file gets a plain PR, since a stack needs at least two. A retired file with a replacement becomes one PR.
- **Updates:** an adopted repo that follows an older release than the latest gets one PR that raises `release` in its baseline file and moves its callers along (settled with the maintainer, 2026-12-13): a caller that is as the old release has it becomes the new release's; one the repo changed only gets the new pin, so no divergence is overwritten; one the new release lacks keeps its pin. The check never offers an older release. It isn't drift, so the run summary doesn't count it. Once the PR to the latest release is open, the check closes those to other releases with a comment, unless someone else committed to one: then that one holds back the next. If the repo changed under the PR to the latest release, so that it would conflict or miss a caller, the check replaces it the same way. Only PRs from the repo itself count, not issues or forks' PRs that look like one. A repo stays on its release by an ignore exception for the update, such as `release:v1.1.0`; the next release is offered again.
- **Deduplication:** every PR and issue carries a hidden marker with its check id. If an open PR or issue with that marker exists, the drift is not reported again. If none is open and the drift persists, it is reported again.
- **Refresh:** an open drift PR whose branch contains only the check's own commits is updated when the rendered content changes. If the baseline drops or retires a file the PR was opened for, the update restores that file to what the default branch has, unless the retired file is drift: then it deletes it. A file that is no drift anymore, since the baseline accepts what the default branch has, is restored the same way. A PR that this leaves without a change is closed with a comment saying why. While a PR that stays open is stacked on it, it stays open too, since that one merges into its branch, and gets the comment if the update emptied it. When the drift changes kind, for example from an update to a deletion, or the file starts or stops taking additions, the PR's title and body follow, each only if it is still what the check wrote. The bundle PR's body follows the same way, so it lists no file the PR no longer changes. An unedited body also gains, changes or loses its section on renamed required checks as the rulesets and the workflow change. The comparison leaves that section out, so an edit inside it is lost, as is a note right below it without a heading of its own, while a body edited elsewhere keeps its section as it is. A rename PR keeps its title and body while an exception ignores one of its files. Once any other commit is on the branch, the check never touches it again. In a stack, a PR is refreshed only together with every PR above it, each getting a commit that merges the refreshed branch below. If a run fails partway, the next one does the same for each PR whose branch lacks the head of the untouched one below. Another's commit on any PR of the stack freezes that PR and the ones below it, and so may GitHub's "Rebase stack" (Further Notes). The bundle PR isn't refreshed while drift it lacks waits for it.
- **Labels:** every PR the check opens carries the `no-news-fragment-needed` label, like Dependabot's, so the news fragment check passes without a fragment.
- **Content of reports:** what drifted (expected and actual), how to comply (merge the PR; for settings, the UI location plus a `gh api` command), how to diverge (an exception entry ready to paste, with a reason placeholder), and the check id. A drift or bundle PR that changes a file that takes additions says, before how to diverge, how to keep what the repo added to it, with an `additions` entry ready to paste, so that nobody takes the exception for that (maintainer's decision, 2026-12-14). A bundle or drift PR after which a check no longer reports under the name that an active ruleset requires on the default branch also names that check and the ruleset, since GitHub blocks its merge (issue #268). Only a workflow the PR updates counts, and only if no other workflow the baseline knows then reports the name. A rename that the workflow file alone doesn't show goes unnoticed: of a matrix job's checks, or of the jobs in a called workflow. It gives the name the baseline requires instead if that is certain: the job of the old name now calls a workflow and reports a single required check, or the workflow's only job, which called none, made way for a workflow that reports a single required check. It also gives the settings issue's commands that create or replace the baseline ruleset and then delete each extra one requiring the old name, to run right before merging: from then on the new name blocks every other PR. While an exception keeps such a ruleset, or the old name required, it says instead where to replace or remove the name by hand: first in the exception if that lists it, in the same PR, then in each ruleset. If the settings issue's command for the baseline ruleset would require the old name again, it says not to run it and to close the issue after the merge, so that the next check gives a new one.
- **The check never** pushes to a default branch, changes settings, closes or edits PRs and issues it didn't open, or deletes branches. So if opening a PR, alone or in a stack, fails after its branch was created, the run's error names every branch created, with the PRs opened so far.
- **Private repos:** every item is attempted. API refusals caused by the Free plan become warnings in the run summary and produce no issue.
- **Run summary:** per repo, the drifts found, newly reported, already reported, ignored by exception, and warnings. The run fails only on real errors (an unreadable baseline definition, API failures on public repos), never because drift exists.
- **Dry run:** prints the same summary and the PRs and issues it would open, without writing anything. The GitHub port itself refuses every write in a dry run, whatever its caller does.

### Callers and versions

- `baseline` releases like every Rust repo (Releases of Rust repos).
- Every caller in a repo is pinned to the release its baseline file names (Per repo baseline file). GitHub resolves `uses:` without any expression, so the pin has to stand in each caller; the check renders it there.
- Dependabot ignores `whmade/baseline`: it could move the callers' pins, but not the baseline file. The check opens the updates instead (The check), right after a release is published.
- A release reaches a repo in this order: the update, merged by the merger once its checks pass, then the check's PRs and issues for the rest, since it now compares the repo with that release. So a release's callers have to work with the synced files and settings of the releases before it.
- The check compares a caller in full, so a pin to any other release or ref is drift.
- GitHub refuses to run a called workflow that asks for more permissions than its caller grants. The update brings a caller the repo didn't change together with its pin; a repo with a changed one adds a new permission to the update by hand, or its CI stays red.
- `baseline` calls its own workflows by local path (declared as an exception in its own baseline file), so its PRs exercise workflow changes before they are released. Testing Decisions lists the exceptions.

### The merger

- Runs weekly, the day after Dependabot's weekly updates, and on demand, as the baseline App.
- Candidates: PRs authored by Dependabot and labeled `dependencies`, and the check's updates, told from its other PRs by their marker and authored by the baseline App. Both must be based on the repo's default branch and no drafts. An update must be to the latest release, so that one of a release withdrawn again isn't merged, and none an exception of the repo ignores.
- Tamper guard, replacing today's `github.actor` check (which needs a triggering event the central merger doesn't have). A candidate qualifies only if:
  - its head branch lives in the same repo, not a fork;
  - every commit on it is authored by the PR's author (Dependabot or the App), committed by GitHub (`web-flow`) and carries a signature GitHub marks as verified (an email can be forged locally, and GitHub also signs a person's web edits);
  - the merge is requested for the exact head commit the merger checked, so a push between check and merge makes GitHub reject the merge.
- Merges a candidate with squash once every required check has passed. The required checks are those of the ruleset of the release the repo follows, adjusted by the repo's `expected` exception if it has one.
- On public repos GitHub enforces the ruleset on the App like on anyone else; the App has no bypass. On private repos, where Free enforces no ruleset, the merger verifies the required checks itself.
- Never merges with failing or pending required checks. Up to a week of delay is accepted: a PR that isn't ready waits for the next run.
- Merges nothing in a repo whose required checks come out empty or unknown, for example: a repo that opts out, ignores `ruleset:required_status_checks` or has no ruleset requires none, and one with an invalid baseline file has unknown ones. It passes over unknown check ids in exceptions and over additions the check refuses, though the check reports the file as invalid: neither can loosen the required checks.
- A check the ruleset pins to an app passes only on that app's check runs. A commit status never passes it, because the REST API doesn't say which app set a status.
- A merge request that fails skips that PR with the error, and the run goes on with the other PRs and repos; the next run checks the PR from the start. That covers GitHub refusing the merge, for example for a conflict or a ruleset it enforces, with GitHub's reason, as well as a 5xx or a network error.
- An error reading a repo's PRs, their commits or their checks still fails the run.
- Run summary, after the per repo sections: one row per Dependabot PR and update with its repo, a link to it and its status: `merged` (`would merge` in a dry run), `skipped: not ready` (not a candidate, a failed guard, no or unknown required checks, or required checks failing or pending) or `skipped: error trying to merge`. Other PRs get no row; a run without any says so instead of a table. A run that fails in a repo prints it too, with what it did up to the failure.
- A dry run (`automerge --dry-run`) prints what it would merge and the run summary without writing anything.

### GitHub App

- Owned by whmade, installed on all repos.
- Permissions: Administration read, Contents write, Pull requests write, Issues write, Workflows write, Checks read, Commit statuses read, Metadata read.
- Its client ID is an Actions variable and its private key an Actions secret of `baseline` only. The check, the merger, prepare release and the port of `baseline`'s own releases use them there.

### CLI structure

- One Rust binary, `baseline`, with subcommands `check` (optional repo filter, dry run flag, a flag for the updates alone) and `automerge`, and for both a flag that hides private repos. Locally it uses the maintainer's `gh` login; in CI it uses an App installation token, given as `GH_TOKEN`, which wins whenever it is set and not empty.
- Modules:
  - **Baseline definition:** loads layers, file kinds, file groups, retired files, settings and the ruleset, and renders files for a given repo.
  - **Repo baseline file:** parses and validates the release, layers, targets, cargo flags, archives, release notes, additions and exceptions.
  - **Drift engine:** a pure function from the rendered baseline, the repo's actual state and its exceptions to a list of drift items with check ids.
  - **Reporter:** turns drift items plus the existing marked PRs and issues into actions (open PR, open stack, open issue, refresh PR, update its title and body, close PR, open bundle) and renders their text.
  - **Merger:** selects candidates and decides which to merge.
  - **GitHub port:** the only interface to GitHub. The production implementation uses the REST API, including its stacks endpoint (`POST /repos/{owner}/{repo}/stacks`) to link a stack. Tests use an in memory fake.

### Workflows in `baseline`

- Check: weekly schedule, plus a manual trigger with an optional repo input. Each published release of `baseline` starts it too, but only for the updates (maintainer's decision, 2026-12-13): drift and new repos wait for the weekly run or a manual one. That run also uses the CLI on `main`, not the released one.
- Merger: weekly schedule, the day after Dependabot's weekly updates, plus a manual trigger.
- Both give the CLI the definition of every release, exported from the tags. A run that writes fails without it. A dry run without it compares every repo with the checked out definition, which shows what releasing that would change.
- In both, the CLI reports to Sentry if the secret `SENTRY_DSN` is set: an error that ends it, a panic, and each PR the merger failed to merge, since the run stays green. Steps that fail before the CLI starts are not reported. Events group by kind of problem and repo. What the Free plan refuses on private repos is expected and not reported.
- In both, the CLI runs with `--hide-private`, since the log and the job summary of a public repo are public. Of a private repo they show only rows of the run summary, named "private repo": its counts in the check, the status of each update PR in the merger. An error on one says only that a private repo failed; Sentry gets it in full. The check's manual trigger keeps its repo input out of the log. Local runs show private repos unless given the flag.
- CI for `baseline` itself: the Rust layer's checks, its own shared workflows by local path, and actionlint.
- Prepare release: manual trigger with repo, branch and release type inputs, and a call by the workflow that comments on new issues of the release form, once one gets the label `start-release`. It opens the PR as the App, so its CI runs, and the App's key stays in `baseline` (Releases of Rust repos).
- Release of `baseline` and its port into `main`: the shared workflows by local path. The port gets the App's key.
- Release progress: follows the release runs of `baseline` and comments on the release issue (Releases of Rust repos).
- Reusable workflows: news fragment check, sticky PR comment, label sync, Rust checks, Rust release and release port.
- The label sync deletes every label that neither the synced labels file nor the repo's own names (maintainer's decision, 2026-12-14). That also takes the label off every issue and PR for good, which is why a repo such as cssh-rs, with 14 labels of its own, needs the second file. The sync takes that file as missing only if GitHub's listing of `.github` lacks it; if the listing fails or has the file under a similar name, such as `repo-labels.yaml`, the sync fails without deleting anything. It runs only on `main`, since another branch may lack labels.

## Testing Decisions

- **One seam, the GitHub port.** Tests run `check` and `automerge` end to end against a stateful in memory fake of the whmade org (repos, visibility, settings, rulesets, files on default branches, branches, PRs, stacks, issues, check results). The baseline definition and each repo's baseline file come from fixture data.
- **What a good test asserts:** externally visible behaviour only. That means the org state after the run (which PRs and issues exist, their comply and diverge content, check ids, stacks, merges, untouched branches) and the run summary (warnings, counts). Tests don't assert on the drift engine's internal data structures.
- **Behaviours to cover:**
  - new repo: one bundle PR and one bundle issue; layer detection for empty, Rust and non Rust repos;
  - adopted repo: one PR per file, one issue per setting; file groups as stacks in order, chained with a warning where the repo has no stacked PRs; rename as one PR;
  - exceptions: ignore, `expected` matching, `expected` mismatch reported, invalid baseline file reported;
  - additions: rendered where the template places them, kept by refreshes and updates, reported for a path that takes none, explained in the PRs that change a file that takes some;
  - deduplication: open report suppresses a new one; closed report with persisting drift is reported again;
  - refresh: untouched drift PR refreshed, or closed once nothing is left to change; touched drift PR left alone;
  - renamed required checks: a bundle or drift PR, in a stack only the one renaming, names them with their rulesets, any new name and the commands, or what to change by hand where no command does; an open PR gains and loses that section, and one edited elsewhere keeps its body;
  - releases: a repo is offered nothing newer than the release it follows, and the rest of a release once it follows that; a new repo gets the latest; one naming a release that doesn't exist is reported; `baseline` against its own definition;
  - updates: one PR raises the release and the callers, keeps what the repo changed, supersedes an older or outdated one, waits for one someone committed to, stops at an exception; a run for the updates alone opens nothing else;
  - callers: one pinned to any release or ref but the one the baseline file names is drift, as is changed content; the PR pins the release the file names;
  - private repos: refused calls become warnings and open nothing;
  - opt out with no layers; archived repos skipped; dry run writes nothing;
  - merger: guards respected; merges Dependabot's PRs and the check's updates, no other PR of the check; refuses PRs with any commit not made by their author or not verified, and PRs from forks; merges only the head commit it checked; merges only with all required checks of the release the repo follows passed; verifies checks itself on private repos; never merges failing or pending PRs.
- **Workflow YAML** has unit tests only for matching the files it relies on, such as the release form. It is otherwise covered by `baseline` running its own workflows in its CI, plus actionlint. No PR exercises a change to the sticky PR comment and label sync, which run only once it is on `main`, or to prepare release, the release issue, the release's draft step, the comments on its progress and the release port, which only a real release runs. `baseline` builds for x86_64 Linux only, so none exercises the Rust checks and the release's builds on ARM, macOS and Windows runners either, and it adds no `cargo-flags`, so none exercises the Rust checks with flags. Nor does one build archives with a name or files a repo sets in `archive`, or fill in a `release-notes` template, since `baseline` sets neither.
- **Prior art:** cssh-rs `xtask`, which keeps side effects behind traits and tests them against one mock "plus fakes that give it state". This spec leans fully on the stateful fake.

## Out of Scope

- GitHub Team or Enterprise features: org rulesets, required workflows, rulesets enforced on private repos.
- Org level settings (default branch name, org Actions policy, default code security configuration). These are set by hand once.
- Any change applied by the check itself.
- Layers for languages other than Rust. A TypeScript layer comes when a second TypeScript repo exists.
- cargo-deny and coverage in the shared Rust layer; cssh-rs's coverage, e2e, demo and Windows packaging stay in cssh-rs.
- CODEOWNERS.
- A workflow that deletes merged branches.
- A public org profile README (it would need a public `.github`).
- Template sync tools (Copier, cruft, repo file sync action), the Settings app, safe-settings and Terraform.
- Reacting to repo creation through webhooks (it needs a server).
- One time cleanups done by hand: removing the old `AUTOMERGE_TOKEN` secrets, deleting gerrit-pr's leftover branches, moving the Paseo section out of git-foo's AGENTS.md.

## Further Notes

- **Unverified, to settle early in implementation:** whether a ruleset added in the UI to a private Free repo is enforced once the repo goes public (the check can't see it either way); still open, since settling it means making a repo public.
- **The ruleset lets the App's push create `X.Y-maintenance`** (settled for #168 on 2026-12-13). GitHub refused the [push that creates `0.1-maintenance`](https://github.com/whmade/baseline/actions/runs/49143896744) only over `required_linear_history`, then still in the ruleset: it found the merge commit of #1, 142 commits back on `main`. GitHub's record of that push (`gh api repos/whmade/baseline/rulesets/rule-suites/5787561463`) lists every other rule as passed, the PR rule and the required checks included.
- **An App installed on "All repositories"** also covers repos created later (settled by the maintainer in the review of #16).
- **Stacks with an App token** (settled in #9): the [REST stacks endpoint](https://docs.github.com/en/rest/pulls/stacks) accepts App installation tokens with Pull requests write. Its docs name API version 2026-03-10, while the REST port sends 2022-11-28: `GET stacks` answers under both, and GitHub adds new endpoints to every supported version, but `POST stacks` wasn't tried, since it writes. Its docs don't give a size limit (earlier research says 2 to 100 PRs) or say what a 404 means. The REST port reads a 404 to the stacks call as a repo without stacked PRs and leaves the PRs chained without the native stack: it has just opened them in that repo, so the repo exists. The check then warns that the PRs were opened chained, without a native stack, and counts the warning in the repo's summary row. Every other failure is an error naming the opened PRs. The plan doesn't block stacks: git-foo, private on GitHub Free, has native stacks. Every repo read so far answered `GET stacks` with 200, so a 404 was never seen.
- **GitHub's rebase of a stack** (looked into for #15 from [GitHub's docs](https://docs.github.com/en/pull-requests/how-tos/merge-and-close-pull-requests/merging-stacked-pull-requests) and the code; nothing written to GitHub; open in #134): after a merge, GitHub moves the next unmerged PR onto the stack base. A stack merges only with "a linear history"; otherwise "you'll need to rebase the stack before you can merge", and the "Rebase stack" button generates signed commits. The docs don't define a linear history, and don't say whether the rebase rewrites the branches above or what it does with merge commits. Whatever GitHub does, the check never overwrites anyone's commits, because it decides what it may touch commit by commit, by tree:
  - A rewritten commit keeps the check's message and trailer, so it counts as the check's only if its tree is the one the check wrote. Any other rewrite freezes the PR, as another's commit does. A refresh moves the branch from the head it listed and never forces, so a rebase during a run makes that refresh fail instead of being overwritten.
  - Without merge commits, a PR GitHub rebased onto the default branch keeps its trees, and so stays refreshable, if the default branch holds exactly the merged PR's last tree.
  - A refresh gives each PR above the refreshed one a merge commit, after a first commit written on the old head of the branch below. Whether GitHub then counts the stack as linear is inferred, not seen. If it asks for "Rebase stack", each such first commit, replayed onto the new head of the branch below, gets a new tree whether the merge commit is kept or dropped. The PRs above the refreshed one freeze, and with them the whole stack (Refresh, above). A dropped merge commit also takes the PR's own refresh with it, until the next run after the stack is merged reports that drift again.
  - Retargeted without a rewrite, the PR also lists the merged PR's commits, since the ruleset allows only squash merges. They are all the check's, so the PR stays refreshable.
- **Local runs that open PRs** need the `workflow` scope on the maintainer's `gh` login (`gh auth refresh -s workflow`): GitHub docs say a token without it can't change `.github/workflows/`, which most bundle PRs do. The login has had it since 2026-12-13 (`gh auth status`); a run that writes wasn't tried.
- **The first release of `baseline`** (checked for #15 on 2026-12-13): `baseline check --dry-run` stops with "the org's repo baseline has no release for the callers to pin" until whmade/baseline has a release. Until then a dry run of the check needs a copy of the definition without the `caller/` directories and without the file group naming them (`baseline --definition <copy> check --dry-run`). With it, the check runs through every repo of whmade without an error, and so does `automerge --dry-run` with the real definition. No Dependabot PR was open, so the reads of check runs and statuses and the merge weren't reached against the real org. Their tests replay recorded answers, and for the merge, answers shaped after GitHub's docs.
- **Scheduled workflows in public repos are disabled after 60 days without activity.** Only commits count, not workflow runs. Merged Dependabot PRs in `baseline` help but aren't guaranteed. The mitigation (chosen for #16): the check's workflow opens one reminder issue in `baseline` once the default branch's last commit is 45 days old, unless one with its hidden marker is open already; it says when the check and the merger stop, that merging anything keeps them, and how to re-enable them. Not keepalive commits: the ruleset blocks direct pushes to the default branch and the App has no bypass, and a keepalive PR would need merging all the same. Not re-enabling the workflows through the API on every run: GitHub doesn't document that this resets the 60 days.
- **Private Actions minutes:** called workflows run and bill in the calling repo, so making `baseline` public doesn't restore CI on git-foo and gerrit-pr.
- **Auto merge on private repos:** Free doesn't offer it, so `setting:allow_auto_merge` on private repos ends up as a warning.
- **Rollout:** on the first run every existing repo is new and gets a bundle. Expected exceptions: claude-marketplace keeps MIT; cssh-rs keeps its own larger CI and release; gerrit-pr is `base` only and keeps its own release; `.github` opts out with no layers.
- **The tamper guard's fields** (settled in the review of #96): a real Dependabot commit, `ad64faa` of whmade/cssh-rs PR #449, carries `.author.login` `dependabot[bot]`, `.committer.login` `web-flow` and `.commit.verification` `{verified: true, reason: "valid"}`, and the PR's head and base repo are both whmade/cssh-rs.
- **Decision trail:** grilling session of 2026-12-12, questions Q1 to Q35, plus the spec review (the tamper guard stays; that Dependabot owns the callers' versions was replaced on 2026-12-13 by `release` in the baseline file).
